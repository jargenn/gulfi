use crate::embeddings::EmbeddingClient;
use crate::ingest::{open_connection, setup_base_tables};
use axum::{
    BoxError, Extension, Router,
    body::Body,
    error_handling::HandleErrorLayer,
    extract::DefaultBodyLimit,
    http::Request,
    routing::{delete, get, post},
    serve::Serve,
};
use color_eyre::owo_colors::OwoColorize;
use eyre::Result;
use http::{Method, StatusCode};
use moka::future::Cache;
use reqwest::Client;
use rusqlite::Connection;
use std::io;
use std::{
    net::IpAddr,
    path::PathBuf,
    sync::{Arc, Mutex, RwLock},
    time::{Duration, Instant},
};
use tower::buffer::BufferLayer;
use tower_http::{
    compression::CompressionLayer,
    cors::{Any, CorsLayer},
    trace::TraceLayer,
};

use tokio::{net::TcpListener, signal};
use tower::ServiceBuilder;
use tower_request_id::RequestIdLayer;
use tracing::{Instrument, Level, Span, error, info, info_span, instrument};

use crate::server::configuration::Settings;
use crate::server::formatter::ColoredOnResponse;
use crate::server::into_http::HttpError;
use crate::server::routes::{
    RuntimeConfig, add_favoritos, auth, delete_document, delete_favoritos, delete_historial,
    documents, favoritos, health_check, historial_detailed, historial_summary, ingest_document,
    ingest_document_stream, preview_ingest, reset_runtime_config, runtime_config, search,
    serve_assets, update_runtime_config,
};
use crate::types::SearchStrategy;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct EmbeddingCacheKey {
    pub endpoint_url: String,
    pub model: String,
    pub dimensions: Option<usize>,
    pub query: String,
}

#[derive(Debug, Clone)]
pub struct ServerState {
    pub embeddings_provider: Arc<RwLock<EmbeddingClient>>,
    pub db: Arc<Mutex<Connection>>,
    pub embeddings_cache: Cache<EmbeddingCacheKey, Arc<Vec<f32>>>,
    pub settings: Arc<RwLock<Settings>>,
    pub config: Arc<RwLock<RuntimeConfig>>,
    pub config_path: PathBuf,
}

#[derive(Debug)]
pub enum CacheResult<T> {
    Hit(T),
    Miss(T),
    Skip,
}

impl<T> CacheResult<T> {
    pub fn into_inner(self) -> Option<T> {
        match self {
            CacheResult::Hit(value) | CacheResult::Miss(value) => Some(value),
            CacheResult::Skip => None,
        }
    }

    pub fn is_hit(&self) -> bool {
        matches!(self, CacheResult::Hit(_))
    }
}

#[derive(Debug, thiserror::Error)]
pub enum CacheError {
    #[error("Embedding generation failed: {0}")]
    EmbeddingError(String),
}

impl ServerState {
    /// Returns a cloned snapshot of the active [`EmbeddingClient`].
    pub fn embedding_client(&self) -> EmbeddingClient {
        self.embeddings_provider.read().expect("embeddings_provider RwLock poisoned").clone()
    }

    /// Runs a blocking SQLite operation on the shared connection inside `tokio::task::spawn_blocking`.
    pub async fn with_db<F, T>(&self, f: F) -> Result<T, HttpError>
    where
        F: FnOnce(&mut Connection) -> Result<T, HttpError> + Send + 'static,
        T: Send + 'static,
    {
        let db = Arc::clone(&self.db);
        tokio::task::spawn_blocking(move || {
            let mut conn = db
                .lock()
                .map_err(|_| HttpError::Internal { err: "Database mutex poisoned".to_owned() })?;
            f(&mut conn)
        })
        .await
        .map_err(|e| HttpError::Internal { err: format!("Database task failed: {e}") })?
    }

    #[instrument(name = "gen_embeddings", skip(self, client, span))]
    pub async fn get_embeddings(
        &self,
        query: &str,
        client: &Client,
        strategy: SearchStrategy,
        span: &Span,
    ) -> Result<CacheResult<Arc<Vec<f32>>>, CacheError> {
        match strategy {
            SearchStrategy::ReciprocalRankFusion => {
                let provider = self.embedding_client();
                let key = EmbeddingCacheKey {
                    endpoint_url: provider.endpoint_url.clone(),
                    model: provider.model.clone(),
                    dimensions: provider.dimensions,
                    query: query.to_owned(),
                };

                let entry = self
                    .embeddings_cache
                    .entry(key)
                    .or_try_insert_with(async {
                        provider
                            // TODO: Add support for retries
                            .embed_single(query, client)
                            .instrument(info_span!("embedding.request"))
                            .await
                            .map(Arc::new)
                            .map_err(|e| e.to_string())
                    })
                    .await
                    .map_err(|err| CacheError::EmbeddingError(err.to_string()))?;

                if entry.is_fresh() {
                    span.record("source", "miss");
                    Ok(CacheResult::Miss(entry.into_value()))
                } else {
                    span.record("source", "hit");
                    Ok(CacheResult::Hit(entry.into_value()))
                }
            }
            SearchStrategy::Fts => {
                span.record("source", "dynamic");
                Ok(CacheResult::Skip)
            }
        }
    }
}

#[derive(Debug)]
pub struct Application {
    pub port: u16,
    pub host: IpAddr,
    pub server: Serve<Router, Router>,
}

impl Application {
    /// # Errors
    /// Fails if it's not capable of acquiring a port for`tokio::net::TcpListener`.
    ///
    /// # Panics
    /// It panics if it's not able to get a port for the given address.
    ///
    pub async fn build(configuration: &Settings, config_path: PathBuf) -> Result<Self> {
        let db_path = configuration.db_settings.path.clone();
        let conn = open_connection(&db_path)?;
        setup_base_tables(&conn)?;
        let db = Arc::new(Mutex::new(conn));

        let embeddings_provider = EmbeddingClient::from_settings(&configuration.embedding_provider);

        let address =
            format!("{}:{}", configuration.app_settings.host, configuration.app_settings.port);

        let host = configuration.app_settings.host;
        let listener = match TcpListener::bind(&address).await {
            Ok(listener) => listener,
            Err(err) => {
                error!("{err}. Trying with another port...");
                match TcpListener::bind(format!("{host}:0")).await {
                    Ok(listener) => listener,
                    Err(err) => {
                        error!("There aren't available ports, closing application...");
                        return Err(err.into());
                    }
                }
            }
        };

        let port =
            listener.local_addr().expect("It should be able to find the locall address").port();

        let runtime_cfg = RuntimeConfig::from_settings(configuration, port, &config_path);
        let state = ServerState {
            embeddings_provider: Arc::new(RwLock::new(embeddings_provider)),
            db,
            embeddings_cache: Cache::builder()
                .max_capacity(1_000)
                // TTL
                .time_to_live(Duration::from_mins(60))
                // TTI
                .time_to_idle(Duration::from_mins(15))
                .build(),
            settings: Arc::new(RwLock::new(configuration.clone())),
            config: Arc::new(RwLock::new(runtime_cfg)),
            config_path,
        };

        Ok(Self { port, host, server: build_server(listener, state)? })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn host(&self) -> String {
        self.host.to_string()
    }

    /// # Errors
    /// Fails if there is an inconvenient while programming the async task.
    ///
    /// # Panics
    /// Panics if it is unable to install the handler.
    pub async fn run_until_stopped(self) -> io::Result<()> {
        self.server
            .with_graceful_shutdown(
                async move {
                    let ctrl_c = async {
                        signal::ctrl_c().await.expect("failed to install handler for ctrl+c");
                    };

                    #[cfg(unix)]
                    let terminate = async {
                        signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
                            .expect("failed to install handler for ctrl+c")
                            .recv()
                            .await;
                    };

                    #[cfg(not(unix))]
                    let terminate = std::future::pending::<()>();

                    tokio::select! {
                        () = ctrl_c => {
                            info!("Received SIGINT");
                            info!("Exiting immediately");
                        },
                        () = terminate => {
                            info!("Received SIGINT");
                            info!("Exiting immediately");
                        },
                    }
                }
                .instrument(info_span!("graceful-shutdown")),
            )
            .await
    }
}

const MAX_INGEST_BODY_BYTES: usize = 100 * 1024 * 1024;

pub fn build_router(state: ServerState) -> Result<Router> {
    let historial_routes = Router::new()
        .route("/:doc/history", get(historial_summary).delete(delete_historial))
        .route("/:doc/history-full", get(historial_detailed));

    let search_routes = Router::new().route("/search", get(search)).layer(
        ServiceBuilder::new()
            .layer(HandleErrorLayer::new(|err: BoxError| async move {
                (StatusCode::TOO_MANY_REQUESTS, format!("Unhandled error {err}"))
            }))
            .layer(BufferLayer::new(1024)), // .layer(RateLimitLayer::new(1000, Duration::from_secs(1))),
    );

    let ingest_routes = Router::new()
        .route("/ingest", post(ingest_document))
        .route("/ingest/stream", post(ingest_document_stream))
        .route("/ingest/preview", post(preview_ingest))
        .layer(DefaultBodyLimit::max(MAX_INGEST_BODY_BYTES));

    let frontend_routes =
        Router::new().route("/assets/*path", get(serve_assets)).fallback(serve_assets);

    let api_routes = Router::new()
        .nest("/api", search_routes)
        .nest("/api", historial_routes)
        .nest("/api", ingest_routes)
        .route("/api/auth", get(auth))
        .route("/api/config", get(runtime_config).put(update_runtime_config))
        .route("/api/config/reset", post(reset_runtime_config))
        .route("/api/health_check", get(health_check))
        .route("/api/:doc/favorites", get(favoritos).post(add_favoritos).delete(delete_favoritos))
        .route("/api/documents", get(documents))
        .route("/api/documents/:doc", delete(delete_document));

    let mut server = api_routes.merge(frontend_routes).with_state(state);

    if cfg!(debug_assertions) {
        let cors = CorsLayer::new()
            .allow_origin(Any)
            .allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE])
            .allow_headers(Any);

        server = server.layer(cors);
    }

    let server = server
        .layer(Extension(reqwest::ClientBuilder::new().timeout(Duration::from_secs(5)).build()?))
        .layer(
            ServiceBuilder::new()
                .layer(
                    TraceLayer::new_for_http()
                        .make_span_with(|request: &Request<Body>| {
                            info_span!(
                                "web_client",
                                method = %request.method().blue().bold(),
                                uri = %request.uri().path(),
                            )
                        })
                        .on_response(
                            ColoredOnResponse::new().include_headers(true).level(Level::INFO),
                        ),
                )
                .layer(RequestIdLayer),
        )
        .layer(CompressionLayer::new());

    Ok(server)
}

pub fn build_server(listener: TcpListener, state: ServerState) -> Result<Serve<Router, Router>> {
    let router = build_router(state)?;
    Ok(axum::serve(listener, router))
}

pub async fn run_server_with_hook<F>(
    configuration: Settings,
    config_path: PathBuf,
    start: Instant,
    open: bool,
    on_ready: F,
) -> Result<()>
where
    F: FnOnce(&str),
{
    match Application::build(&configuration, config_path).await {
        Ok(app) => {
            let url = format!("http://{}:{}", app.host(), app.port());
            tracing::debug!(?configuration, "Loaded runtime configuration");
            let name = configuration.app_settings.name;
            let version = env!("CARGO_PKG_VERSION");

            info!(
                app = %name,
                version = %version,
                ready_ms = start.elapsed().as_millis(),
                url = %url,
                log_file = %configuration.app_settings.log_file.display(),
                "Server ready"
            );

            on_ready(&url);

            if open && webbrowser::open_browser(webbrowser::Browser::Default, &url).is_ok() {
                info!("App will open on default browser if enabled");
            }

            if let Err(e) = app.run_until_stopped().await {
                error!("Error executing HTTP server: {:?}", e);
                return Err(e.into());
            }
        }
        Err(e) => {
            error!("Fail at starting server: {:?}", e);
            return Err(e);
        }
    }
    Ok(())
}

pub async fn run_server(
    configuration: Settings,
    config_path: PathBuf,
    start: Instant,
    open: bool,
) -> Result<()> {
    run_server_with_hook(configuration, config_path, start, open, |_| {}).await
}
