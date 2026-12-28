use crate::embeddings::EmbeddingClient;
use crate::ingest::{
    MEMORY_DB_PATH, open_connection, open_read_only_connection, setup_base_tables,
};
use axum::{
    Extension, Json, Router,
    body::Body,
    extract::DefaultBodyLimit,
    http::{Request, Uri, header},
    middleware::{self, Next},
    response::{IntoResponse, Redirect, Response},
};
use axum_server::tls_rustls::RustlsConfig;
use color_eyre::owo_colors::OwoColorize;
use eyre::Result;
use http::{Method, StatusCode};
use hyper_util::rt::TokioTimer;
use moka::future::Cache;
use reqwest::Client;
use rusqlite::Connection;
use std::io;
use std::{
    net::{IpAddr, SocketAddr},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};
use tower::{ServiceBuilder, limit::ConcurrencyLimitLayer};
use tower_http::{
    compression::CompressionLayer,
    cors::{Any, CorsLayer},
    timeout::TimeoutLayer,
    trace::TraceLayer,
};

use tokio::{net::TcpListener, signal, sync::Semaphore};
use tracing::{Instrument, Level, Span, error, info, info_span, instrument};

use crate::server::configuration::{LogFormat, Settings};
use crate::server::formatter::ColoredOnResponse;
use crate::server::hardening::{
    DEFAULT_HTTP1_HEADER_READ_TIMEOUT, DEFAULT_MAX_CONCURRENT_INGESTS,
    DEFAULT_MAX_IN_FLIGHT_REQUESTS, DEFAULT_REQUEST_TIMEOUT, IpRateLimiter, rate_limit_middleware,
    security_headers_middleware,
};
use crate::server::into_http::HttpError;
use crate::server::routes::{
    AuthRuntime, BrandingRuntime, RuntimeConfig, add_favoritos, auth_login, auth_logout,
    auth_status, branding_login_image, branding_logo, delete_document, delete_favoritos,
    delete_historial, documents, favoritos, health_check, historial_detailed, historial_summary,
    ingest_document, ingest_document_stream, preview_ingest, require_auth, reset_runtime_config,
    runtime_config, search, serve_assets, update_runtime_config,
};
use crate::server::telemetry::stdout_supports_ansi;
use crate::types::SearchStrategy;
use axum::routing::{delete, get, post};
use serde_json::json;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct EmbeddingCacheKey {
    pub endpoint_url: String,
    pub model: String,
    pub dimensions: Option<usize>,
    pub query: String,
}

pub const DEFAULT_READ_POOL_SIZE: usize = 4;

/// Bounded round-robin pool of read-only SQLite connections for concurrent WAL reads.
#[derive(Debug, Clone)]
pub struct ReadPool {
    conns: Arc<Vec<Mutex<Connection>>>,
    next: Arc<AtomicUsize>,
}

impl ReadPool {
    /// Opens `size` read-only connections against `db_path`.
    /// Returns `Ok(None)` for in-memory databases (`:memory:`), where callers fall back to the
    /// primary connection.
    pub fn open(db_path: &Path, size: usize) -> Result<Option<Self>> {
        if db_path == Path::new(MEMORY_DB_PATH) || db_path.as_os_str().is_empty() {
            return Ok(None);
        }

        let count = size.max(1);
        let mut conns = Vec::with_capacity(count);
        for _ in 0..count {
            conns.push(Mutex::new(open_read_only_connection(db_path)?));
        }

        Ok(Some(Self { conns: Arc::new(conns), next: Arc::new(AtomicUsize::new(0)) }))
    }
}

#[derive(Debug, Clone)]
pub struct ServerState {
    pub embeddings_provider: Arc<RwLock<EmbeddingClient>>,
    pub db: Arc<Mutex<Connection>>,
    pub read_pool: Option<ReadPool>,
    pub embeddings_cache: Cache<EmbeddingCacheKey, Arc<Vec<f32>>>,
    pub settings: Arc<RwLock<Settings>>,
    pub config: Arc<RwLock<RuntimeConfig>>,
    pub config_path: PathBuf,
    pub auth: AuthRuntime,
    pub branding: BrandingRuntime,
    pub tls_enabled: bool,
    pub ingest_semaphore: Arc<Semaphore>,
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

    /// Runs a blocking SQLite read-only operation against the WAL read pool (falling back to the
    /// primary connection for in-memory databases or tests without a read pool).
    // gulfi[impl deploy.storage.read-pool-and-health]
    pub async fn with_read_db<F, T>(&self, f: F) -> Result<T, HttpError>
    where
        F: FnOnce(&Connection) -> Result<T, HttpError> + Send + 'static,
        T: Send + 'static,
    {
        if let Some(pool) = &self.read_pool {
            let idx = pool.next.fetch_add(1, Ordering::Relaxed) % pool.conns.len();
            let conns = Arc::clone(&pool.conns);
            return tokio::task::spawn_blocking(move || {
                let conn = conns[idx].lock().map_err(|_| HttpError::Internal {
                    err: "Read database mutex poisoned".to_owned(),
                })?;
                f(&conn)
            })
            .await
            .map_err(|e| HttpError::Internal { err: format!("Read database task failed: {e}") })?;
        }

        self.with_db(move |conn| f(conn)).await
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
        if !strategy.requires_embedding() {
            span.record("source", "dynamic");
            return Ok(CacheResult::Skip);
        }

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
}

enum ServerMode {
    Http {
        listener: std::net::TcpListener,
        router: Router,
    },
    Https {
        listener: std::net::TcpListener,
        tls_config: RustlsConfig,
        router: Router,
        redirect_listener: Option<TcpListener>,
    },
}

impl std::fmt::Debug for ServerMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ServerMode::Http { .. } => f.write_str("ServerMode::Http(..)"),
            ServerMode::Https { redirect_listener, .. } => f
                .debug_struct("ServerMode::Https")
                .field("has_redirect", &redirect_listener.is_some())
                .finish(),
        }
    }
}

#[derive(Debug)]
pub struct Application {
    pub port: u16,
    pub host: IpAddr,
    pub tls_enabled: bool,
    server: ServerMode,
}

// gulfi[impl deploy.tls.validation-and-redirect]
pub fn build_https_redirect_uri(host_header: &str, uri: &Uri, https_port: u16) -> String {
    let bare_host = if host_header.starts_with('[') {
        host_header.split(']').next().map_or(host_header, |h| &host_header[..=h.len()])
    } else {
        host_header.split(':').next().unwrap_or(host_header)
    };
    let authority =
        if https_port == 443 { bare_host.to_owned() } else { format!("{bare_host}:{https_port}") };
    let path_and_query = uri.path_and_query().map_or("/", http::uri::PathAndQuery::as_str);
    format!("https://{authority}{path_and_query}")
}

async fn shutdown_signal() {
    let ctrl_c = async {
        signal::ctrl_c().await.expect("failed to install handler for ctrl+c");
    };

    #[cfg(unix)]
    let terminate = async {
        signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("failed to install handler for SIGTERM")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {
            info!("Received SIGINT, shutting down gracefully");
        },
        () = terminate => {
            info!("Received SIGTERM, shutting down gracefully");
        },
    }
}

impl Application {
    /// # Errors
    /// Fails if configuration is invalid, TLS files cannot be loaded, or the configured address
    /// cannot be bound.
    // gulfi[impl deploy.auth.non-loopback-guard]
    // gulfi[impl deploy.tls.validation-and-redirect]
    // gulfi[impl deploy.net.fail-fast-bind]
    pub async fn build(configuration: &Settings, config_path: PathBuf) -> Result<Self> {
        let host = configuration.app_settings.host;
        if !host.is_loopback()
            && !configuration.auth_settings.is_enabled()
            && !configuration.auth_settings.allow_unauthenticated_remote
        {
            eyre::bail!(
                "Refusing to bind non-loopback address {host} without authentication configured. \
                 Set `auth_settings.password` or `auth_settings.api_token` in {}, \
                 or set `auth_settings.allow_unauthenticated_remote: true` to override.",
                config_path.display()
            );
        }

        configuration
            .tls_settings
            .validate()
            .map_err(|msg| eyre::eyre!("Invalid TLS configuration: {msg}"))?;

        let tls_enabled = configuration.tls_settings.is_enabled();
        let tls_config = if let (Some(cert_path), Some(key_path)) =
            (&configuration.tls_settings.cert_path, &configuration.tls_settings.key_path)
        {
            #[allow(deprecated)]
            let _ = rustls::crypto::ring::default_provider().install_default();
            Some(RustlsConfig::from_pem_file(cert_path, key_path).await.map_err(|err| {
                eyre::eyre!(
                    "Failed to load TLS certificate '{}' / key '{}': {err}",
                    cert_path.display(),
                    key_path.display()
                )
            })?)
        } else {
            None
        };

        let auth = AuthRuntime::from_settings(&configuration.auth_settings)?;
        let branding = BrandingRuntime::from_settings(&configuration.branding_settings);
        let db_path = configuration.db_settings.path.clone();
        let conn = open_connection(&db_path)?;
        setup_base_tables(&conn)?;
        let read_pool = ReadPool::open(&db_path, DEFAULT_READ_POOL_SIZE)?;
        let db = Arc::new(Mutex::new(conn));

        let embeddings_provider = EmbeddingClient::from_settings(&configuration.embedding_provider);

        let address =
            format!("{}:{}", configuration.app_settings.host, configuration.app_settings.port);

        let listener = TcpListener::bind(&address)
            .await
            .map_err(|err| eyre::eyre!("Failed to bind {address}: {err}"))?;

        let port =
            listener.local_addr().expect("It should be able to find the local address").port();

        let redirect_listener =
            if let Some(http_port) = configuration.tls_settings.redirect_http_port {
                let redirect_addr = format!("{host}:{http_port}");
                let redir = TcpListener::bind(&redirect_addr).await.map_err(|err| {
                    eyre::eyre!("Failed to bind HTTP redirect listener on {redirect_addr}: {err}")
                })?;
                Some(redir)
            } else {
                None
            };

        let runtime_cfg = RuntimeConfig::from_settings(configuration, port, &config_path);
        let state = ServerState {
            embeddings_provider: Arc::new(RwLock::new(embeddings_provider)),
            db,
            read_pool,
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
            auth,
            branding,
            tls_enabled,
            ingest_semaphore: Arc::new(Semaphore::new(DEFAULT_MAX_CONCURRENT_INGESTS)),
        };

        let router = build_router(state)?;
        let std_listener = listener.into_std()?;
        let server = if let Some(tls_config) = tls_config {
            ServerMode::Https { listener: std_listener, tls_config, router, redirect_listener }
        } else {
            ServerMode::Http { listener: std_listener, router }
        };

        Ok(Self { port, host, tls_enabled, server })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn host(&self) -> String {
        self.host.to_string()
    }

    pub fn scheme(&self) -> &'static str {
        if self.tls_enabled { "https" } else { "http" }
    }

    /// # Errors
    /// Fails if there is an inconvenient while programming the async task.
    ///
    /// # Panics
    /// Panics if it is unable to install the handler.
    pub async fn run_until_stopped(self) -> io::Result<()> {
        match self.server {
            ServerMode::Http { listener, router } => {
                let handle = axum_server::Handle::new();
                let shutdown_handle = handle.clone();

                tokio::spawn(
                    async move {
                        shutdown_signal().await;
                        shutdown_handle.graceful_shutdown(Some(Duration::from_secs(10)));
                    }
                    .instrument(info_span!("graceful-shutdown")),
                );

                let mut server = axum_server::from_tcp(listener).handle(handle);
                server
                    .http_builder()
                    .http1()
                    .timer(TokioTimer::new())
                    .header_read_timeout(DEFAULT_HTTP1_HEADER_READ_TIMEOUT);

                server.serve(router.into_make_service_with_connect_info::<SocketAddr>()).await
            }
            ServerMode::Https { listener, tls_config, router, redirect_listener } => {
                let handle = axum_server::Handle::new();
                let shutdown_handle = handle.clone();
                let (redir_tx, redir_rx) = tokio::sync::oneshot::channel::<()>();

                tokio::spawn(
                    async move {
                        shutdown_signal().await;
                        let _ = redir_tx.send(());
                        shutdown_handle.graceful_shutdown(Some(Duration::from_secs(10)));
                    }
                    .instrument(info_span!("graceful-shutdown")),
                );

                let https_port = self.port;
                let fallback_host = self.host.to_string();
                let redirect_task = redirect_listener.map(|redir_listener| {
                    let redir_router = Router::new().fallback(move |req: Request<Body>| {
                        let fallback_host = fallback_host.clone();
                        async move {
                            let host_header = req
                                .headers()
                                .get(header::HOST)
                                .and_then(|v| v.to_str().ok())
                                .unwrap_or(&fallback_host);
                            let target =
                                build_https_redirect_uri(host_header, req.uri(), https_port);
                            Redirect::permanent(&target)
                        }
                    });
                    tokio::spawn(async move {
                        let _ = axum::serve(redir_listener, redir_router)
                            .with_graceful_shutdown(async {
                                let _ = redir_rx.await;
                            })
                            .await;
                    })
                });

                let mut server = axum_server::from_tcp_rustls(listener, tls_config).handle(handle);
                server
                    .http_builder()
                    .http1()
                    .timer(TokioTimer::new())
                    .header_read_timeout(DEFAULT_HTTP1_HEADER_READ_TIMEOUT);

                let result =
                    server.serve(router.into_make_service_with_connect_info::<SocketAddr>()).await;

                if let Some(task) = redirect_task {
                    let _ = task.await;
                }

                result
            }
        }
    }
}

const MAX_INGEST_BODY_BYTES: usize = 100 * 1024 * 1024;

/// Ensures every non-2xx `/api/*` response (including middleware rejections like `408 Request Timeout`
/// from `TimeoutLayer` or `413 Payload Too Large` from `DefaultBodyLimit`) returns a structured JSON
/// `ApiErrorResponse` payload instead of an empty or plain-text body.
async fn normalize_api_error_responses(request: Request<Body>, next: Next) -> Response {
    let response = next.run(request).await;
    let status = response.status();
    if status.is_success() || status.is_informational() || status.is_redirection() {
        return response;
    }

    let is_json = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|ct| ct.to_ascii_lowercase().contains("application/json"));

    if is_json {
        return response;
    }

    let (code, err) = match status {
        StatusCode::REQUEST_TIMEOUT => (
            "request_timeout",
            "The request timed out before the server could finish processing it.",
        ),
        StatusCode::PAYLOAD_TOO_LARGE => {
            ("payload_too_large", "The uploaded payload exceeds the maximum allowed size.")
        }
        StatusCode::UNSUPPORTED_MEDIA_TYPE => {
            ("invalid_json", "Unsupported media type. Expected application/json.")
        }
        StatusCode::UNPROCESSABLE_ENTITY => ("invalid_input", "The request payload is invalid."),
        StatusCode::TOO_MANY_REQUESTS => {
            ("rate_limited", "Too many requests. Please try again later.")
        }
        StatusCode::SERVICE_UNAVAILABLE => {
            ("service_unavailable", "The service is temporarily unavailable.")
        }
        StatusCode::UNAUTHORIZED => ("auth_error", "Authentication required."),
        StatusCode::BAD_REQUEST => ("invalid_input", "Invalid request."),
        _ if status.is_server_error() => ("internal_error", "Internal server error"),
        _ => ("invalid_input", status.canonical_reason().unwrap_or("Request failed")),
    };

    let date = OffsetDateTime::now_utc().format(&Rfc3339).unwrap_or_default();
    let retry_after = response.headers().get(header::RETRY_AFTER).cloned();
    let mut normalized =
        (status, Json(json!({ "code": code, "err": err, "date": date }))).into_response();
    if let Some(val) = retry_after {
        normalized.headers_mut().insert(header::RETRY_AFTER, val);
    }
    normalized
}

pub fn build_router(state: ServerState) -> Result<Router> {
    let tls_enabled = state.tls_enabled;
    let ansi_logs = state
        .settings
        .read()
        .is_ok_and(|s| s.app_settings.log_format == LogFormat::Compact && stdout_supports_ansi());
    let api_limiter = IpRateLimiter::api();
    let request_timeout =
        TimeoutLayer::with_status_code(StatusCode::REQUEST_TIMEOUT, DEFAULT_REQUEST_TIMEOUT);

    let historial_routes = Router::new()
        .route("/:doc/history", get(historial_summary).delete(delete_historial))
        .route("/:doc/history-full", get(historial_detailed));

    let search_routes = Router::new().route("/search", get(search));

    // Ingest endpoints skip the 30s request timeout so large uploads & NDJSON streams can finish.
    let ingest_routes = Router::new()
        .route("/ingest", post(ingest_document))
        .route("/ingest/stream", post(ingest_document_stream))
        .route("/ingest/preview", post(preview_ingest))
        .layer(DefaultBodyLimit::max(MAX_INGEST_BODY_BYTES))
        .route_layer(middleware::from_fn_with_state(
            IpRateLimiter::ingest(),
            rate_limit_middleware,
        ));

    let frontend_routes =
        Router::new().route("/assets/*path", get(serve_assets)).fallback(serve_assets);

    let standard_protected_api_routes = Router::new()
        .nest("/api", search_routes)
        .nest("/api", historial_routes)
        .route("/api/config", get(runtime_config).put(update_runtime_config))
        .route("/api/config/reset", post(reset_runtime_config))
        .route("/api/:doc/favorites", get(favoritos).post(add_favoritos).delete(delete_favoritos))
        .route("/api/documents", get(documents))
        .route("/api/documents/:doc", delete(delete_document))
        .layer(request_timeout)
        .route_layer(middleware::from_fn_with_state(api_limiter.clone(), rate_limit_middleware));

    let protected_api_routes = standard_protected_api_routes
        .nest("/api", ingest_routes)
        .route_layer(middleware::from_fn_with_state(state.clone(), require_auth));

    let login_route = Router::new()
        .route("/api/auth/login", post(auth_login))
        .layer(request_timeout)
        .route_layer(middleware::from_fn_with_state(IpRateLimiter::login(), rate_limit_middleware));

    let auth_session_routes = Router::new()
        .route("/api/auth/status", get(auth_status))
        .route("/api/auth/logout", post(auth_logout))
        .route("/api/auth/branding/logo", get(branding_logo))
        .route("/api/auth/branding/login-image", get(branding_login_image))
        .layer(request_timeout)
        .route_layer(middleware::from_fn_with_state(api_limiter, rate_limit_middleware));

    let health_route =
        Router::new().route("/api/health_check", get(health_check)).layer(request_timeout);

    let public_api_routes = health_route.merge(login_route).merge(auth_session_routes);

    let api_routes = protected_api_routes
        .merge(public_api_routes)
        .layer(middleware::from_fn(normalize_api_error_responses));

    let mut server = api_routes.merge(frontend_routes).with_state(state);

    if cfg!(debug_assertions) {
        let cors = CorsLayer::new()
            .allow_origin(Any)
            .allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE])
            .allow_headers(Any);

        server = server.layer(cors);
    }

    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();

    let server = server
        .layer(Extension(reqwest::ClientBuilder::new().timeout(Duration::from_secs(5)).build()?))
        .layer(
            ServiceBuilder::new()
                .layer(ConcurrencyLimitLayer::new(DEFAULT_MAX_IN_FLIGHT_REQUESTS))
                .layer(middleware::from_fn_with_state(tls_enabled, security_headers_middleware))
                .layer(
                    TraceLayer::new_for_http()
                        .make_span_with(move |request: &Request<Body>| {
                            let method = if ansi_logs {
                                format!("{}", request.method().blue().bold())
                            } else {
                                request.method().to_string()
                            };
                            info_span!(
                                "web_client",
                                method = %method,
                                uri = %request.uri().path(),
                            )
                        })
                        .on_response(
                            ColoredOnResponse::new()
                                .include_headers(true)
                                .with_ansi(ansi_logs)
                                .level(Level::INFO),
                        ),
                ),
        )
        .layer(CompressionLayer::new());

    Ok(server)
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
            let url = format!("{}://{}:{}", app.scheme(), app.host(), app.port());
            tracing::debug!(?configuration, "Loaded runtime configuration");
            let name = configuration.app_settings.name;
            let version = env!("CARGO_PKG_VERSION");

            let log_file_display = configuration
                .app_settings
                .log_file
                .as_ref()
                .map_or_else(|| "disabled".to_owned(), |p| p.display().to_string());

            info!(
                app = %name,
                version = %version,
                ready_ms = start.elapsed().as_millis(),
                url = %url,
                log_file = %log_file_display,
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
