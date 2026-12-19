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
use crate::ingest::{ensure_catalog_table, open_connection};
use crate::embeddings::OpenAIClient;
use http::{Method, StatusCode};
use moka::future::Cache;
use reqwest::Client;
use rusqlite::Connection;
use secrecy::ExposeSecret;
use std::io;
use std::{
    net::IpAddr,
    sync::{Arc, Mutex},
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
    add_favoritos, auth, delete_document, delete_favoritos, delete_historial, documents, favoritos,
    health_check, historial_detailed, historial_summary, ingest_document, search, serve_assets,
};
use crate::types::SearchStrategy;

#[derive(Debug, Clone)]
pub struct ServerState {
    pub embeddings_provider: OpenAIClient,
    pub db: Arc<Mutex<Connection>>,
    pub embeddings_cache: Cache<String, Arc<Vec<f32>>>,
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
    /// Runs a blocking SQLite operation on the shared connection inside `tokio::task::spawn_blocking`.
    pub async fn with_db<F, T>(&self, f: F) -> Result<T, HttpError>
    where
        F: FnOnce(&mut Connection) -> Result<T, HttpError> + Send + 'static,
        T: Send + 'static,
    {
        let db = Arc::clone(&self.db);
        tokio::task::spawn_blocking(move || {
            let mut conn = db.lock().map_err(|_| HttpError::Internal {
                err: "Database mutex poisoned".to_owned(),
            })?;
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
                if let Some(cached_embedding) = self.embeddings_cache.get(query).await {
                    span.record("source", "hit");
                    return Ok(CacheResult::Hit(cached_embedding));
                }

                let embedding_span = info_span!("embedding.request");
                let _guard = embedding_span.enter();

                let embedding = Arc::new(
                    self.embeddings_provider
                        // TODO: Add support for retries
                        .embed_single(query, client)
                        .await
                        .map_err(|e| CacheError::EmbeddingError(e.to_string()))?,
                );

                self.embeddings_cache.insert(query.to_string(), embedding.clone()).await;

                span.record("source", "miss");
                Ok(CacheResult::Miss(embedding))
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
    pub async fn build(configuration: &Settings) -> Result<Self> {
        let db_path = configuration.db_settings.path.clone();
        let conn = open_connection(&db_path)?;
        ensure_catalog_table(&conn)?;
        let db = Arc::new(Mutex::new(conn));

        // TODO: A more generic Client for embeddings
        let embeddings_provider = OpenAIClient::new(
            configuration.embedding_provider.auth_token.clone().expose_secret().to_string(),
            configuration.embedding_provider.endpoint_url.clone(),
        );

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

        let state = ServerState {
            embeddings_provider,
            db,
            embeddings_cache: Cache::builder()
                // TTL
                .time_to_live(Duration::from_secs(5 * 60))
                // TTI
                .time_to_idle(Duration::from_secs(60))
                .build(),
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
                        signal::ctrl_c().await.expect("failed to install handler for ctrl+c")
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
        .layer(DefaultBodyLimit::max(MAX_INGEST_BODY_BYTES));

    let frontend_routes =
        Router::new().route("/assets/*path", get(serve_assets)).fallback(serve_assets);

    let api_routes = Router::new()
        .nest("/api", search_routes)
        .nest("/api", historial_routes)
        .nest("/api", ingest_routes)
        .route("/api/auth", get(auth))
        .route("/api/health_check", get(health_check))
        .route("/api/:doc/favorites", get(favoritos).post(add_favoritos).delete(delete_favoritos))
        .route("/api/documents", get(documents))
        .route("/api/documents/:doc", delete(delete_document));

    let mut server = api_routes.merge(frontend_routes).with_state(state);

    if cfg!(debug_assertions) {
        let cors = CorsLayer::new()
            .allow_origin(Any)
            .allow_methods([Method::GET, Method::POST, Method::DELETE])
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
                                "request",
                                // id = %request_id,
                                // trace_id = tracing::field::Empty,
                                // span_id = tracing::field::Empty,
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
    start: Instant,
    open: bool,
    on_ready: F,
) -> Result<()>
where
    F: FnOnce(&str),
{
    match Application::build(&configuration).await {
        Ok(app) => {
            let url = format!("http://{}:{}", app.host(), app.port());
            eprintln!("{configuration:#?}");
            let name = configuration.app_settings.name;
            let version = env!("CARGO_PKG_VERSION");

            eprintln!(
                "\n\n  {} {} ready in {} ms\n",
                name.to_uppercase().bold().bright_green(),
                format!("v{version}").green(),
                start.elapsed().as_millis().bold().bright_white(),
            );

            eprintln!(
                "  {}  {}:  {}\n\n",
                "➜".bold().bright_green(),
                "Local".bold().bright_white(),
                url.bright_cyan().underline()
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

pub async fn run_server(configuration: Settings, start: Instant, open: bool) -> Result<()> {
    run_server_with_hook(configuration, start, open, |_| {}).await
}
