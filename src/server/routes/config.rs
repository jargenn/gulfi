use std::net::IpAddr;
use std::path::{Path, PathBuf};

use axum::{Json, extract::State};
use secrecy::SecretString;
use serde::{Deserialize, Serialize};
use tracing::info;

use crate::embeddings::EmbeddingClient;
use crate::server::{
    configuration::{
        ApplicationSettings, DatabaseSettings, EmbeddingProviderSettings, Settings,
        default_config_path, write_config_file,
    },
    extractors::AppJson,
    into_http::HttpError,
    startup::ServerState,
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, utoipa::ToSchema)]
pub struct RuntimeInfoView {
    pub version: String,
    pub sqlite_version: String,
    pub vector_engine: String,
    pub config_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, utoipa::ToSchema)]
pub struct ApplicationConfigView {
    pub name: String,
    pub host: String,
    pub port: u16,
    pub log_level: String,
    pub log_file: String,
    pub open_browser: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, utoipa::ToSchema)]
pub struct DatabaseConfigView {
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, utoipa::ToSchema)]
pub struct EmbeddingProviderConfigView {
    pub endpoint_url: String,
    pub model: String,
    pub auth_configured: bool,
    pub dimensions: usize,
    pub encoding_format: String,
    pub chunk_size: usize,
    pub concurrency: usize,
    pub base_delay_secs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, utoipa::ToSchema)]
pub struct AuthConfigView {
    pub enabled: bool,
    pub password_configured: bool,
    pub api_token_configured: bool,
    pub session_ttl_hours: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default, utoipa::ToSchema)]
pub struct TlsConfigView {
    pub enabled: bool,
    pub redirect_http_port: Option<u16>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, utoipa::ToSchema)]
pub struct RuntimeConfig {
    pub runtime: RuntimeInfoView,
    pub application: ApplicationConfigView,
    pub database: DatabaseConfigView,
    pub embedding_provider: EmbeddingProviderConfigView,
    #[serde(default)]
    pub auth: AuthConfigView,
    #[serde(default)]
    pub tls: TlsConfigView,
}

impl Default for AuthConfigView {
    fn default() -> Self {
        Self {
            enabled: false,
            password_configured: false,
            api_token_configured: false,
            session_ttl_hours: 168,
        }
    }
}

impl RuntimeConfig {
    #[must_use]
    // gulfi[impl api.config.redact-secrets]
    pub fn from_settings(settings: &Settings, bound_port: u16, config_path: &Path) -> Self {
        Self {
            runtime: RuntimeInfoView {
                version: env!("CARGO_PKG_VERSION").to_owned(),
                sqlite_version: rusqlite::version().to_owned(),
                vector_engine: "pure-rust cosine".to_owned(),
                config_path: config_path.display().to_string(),
            },
            application: ApplicationConfigView {
                name: settings.app_settings.name.clone(),
                host: settings.app_settings.host.to_string(),
                port: bound_port,
                log_level: settings.app_settings.log_level.clone(),
                log_file: settings
                    .app_settings
                    .log_file
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default(),
                open_browser: settings.app_settings.open_browser,
            },
            database: DatabaseConfigView { path: settings.db_settings.path.display().to_string() },
            embedding_provider: EmbeddingProviderConfigView {
                endpoint_url: settings.embedding_provider.endpoint_url.clone(),
                model: settings.embedding_provider.model.clone(),
                auth_configured: settings.embedding_provider.auth_token.is_some(),
                dimensions: settings
                    .embedding_provider
                    .dimensions
                    .unwrap_or(crate::ingest::DIMENSION),
                encoding_format: settings
                    .embedding_provider
                    .encoding_format
                    .clone()
                    .unwrap_or_else(|| "float".to_owned()),
                chunk_size: settings.embedding_provider.chunk_size,
                concurrency: settings.embedding_provider.concurrency,
                base_delay_secs: settings.embedding_provider.base_delay_secs,
            },
            auth: AuthConfigView {
                enabled: settings.auth_settings.is_enabled(),
                password_configured: settings.auth_settings.has_password(),
                api_token_configured: settings.auth_settings.has_api_token(),
                session_ttl_hours: settings.auth_settings.session_ttl_hours,
            },
            tls: TlsConfigView {
                enabled: settings.tls_settings.is_enabled(),
                redirect_http_port: settings.tls_settings.redirect_http_port,
            },
        }
    }
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        let defaults = Settings::default();
        let port = defaults.app_settings.port;
        Self::from_settings(&defaults, port, &default_config_path())
    }
}

#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct UpdateApplicationConfig {
    pub name: String,
    pub host: String,
    pub port: u16,
    pub log_level: String,
    pub log_file: Option<String>,
    pub open_browser: bool,
}

#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct UpdateDatabaseConfig {
    pub path: String,
}

#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct UpdateEmbeddingProviderConfig {
    pub endpoint_url: String,
    pub model: String,
    pub auth_token: Option<String>,
    #[serde(default)]
    pub clear_auth_token: bool,
    pub dimensions: Option<usize>,
    pub encoding_format: Option<String>,
    pub chunk_size: usize,
    pub concurrency: usize,
    pub base_delay_secs: u64,
}

#[derive(Debug, Clone, Deserialize, utoipa::ToSchema)]
pub struct UpdateConfigRequest {
    pub application: UpdateApplicationConfig,
    pub database: UpdateDatabaseConfig,
    pub embedding_provider: UpdateEmbeddingProviderConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, utoipa::ToSchema)]
pub struct UpdateConfigResponse {
    pub config: RuntimeConfig,
    pub restart_required: bool,
}

fn validate_and_build_settings(
    req: &UpdateConfigRequest,
    current: &Settings,
) -> Result<Settings, HttpError> {
    let name = req.application.name.trim().to_owned();
    if name.is_empty() {
        return Err(HttpError::invalid_input("Application name cannot be empty"));
    }

    let host: IpAddr = req.application.host.trim().parse().map_err(|_| {
        HttpError::invalid_input(format!(
            "Invalid host IP address: '{}'",
            req.application.host.trim()
        ))
    })?;

    if req.application.port == 0 {
        return Err(HttpError::invalid_input("Port must be greater than 0"));
    }

    let log_level = req.application.log_level.trim().to_owned();
    if log_level.is_empty() {
        return Err(HttpError::invalid_input("Log level cannot be empty"));
    }

    let log_file = req
        .application
        .log_file
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from);

    let db_path = req.database.path.trim();
    if db_path.is_empty() {
        return Err(HttpError::invalid_input("Database path cannot be empty"));
    }

    let endpoint_url = req.embedding_provider.endpoint_url.trim().to_owned();
    if !(endpoint_url.starts_with("http://") || endpoint_url.starts_with("https://")) {
        return Err(HttpError::invalid_input(
            "Embedding endpoint_url must start with http:// or https://",
        ));
    }

    let model = req.embedding_provider.model.trim().to_owned();
    if model.is_empty() {
        return Err(HttpError::invalid_input("Embedding model cannot be empty"));
    }

    if let Some(dim) = req.embedding_provider.dimensions
        && dim == 0
    {
        return Err(HttpError::invalid_input("Embedding dimensions must be greater than 0"));
    }

    if req.embedding_provider.chunk_size == 0 {
        return Err(HttpError::invalid_input("chunk_size must be greater than 0"));
    }

    if req.embedding_provider.concurrency == 0 {
        return Err(HttpError::invalid_input("concurrency must be greater than 0"));
    }

    let auth_token = if req.embedding_provider.clear_auth_token {
        None
    } else if let Some(token) =
        req.embedding_provider.auth_token.as_deref().map(str::trim).filter(|s| !s.is_empty())
    {
        Some(SecretString::from(token.to_owned()))
    } else {
        current.embedding_provider.auth_token.clone()
    };

    let encoding_format = req
        .embedding_provider
        .encoding_format
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    Ok(Settings {
        app_settings: ApplicationSettings {
            name,
            port: req.application.port,
            host,
            log_level,
            log_file,
            log_format: current.app_settings.log_format,
            open_browser: req.application.open_browser,
        },
        embedding_provider: EmbeddingProviderSettings {
            endpoint_url,
            auth_token,
            model,
            dimensions: req.embedding_provider.dimensions,
            encoding_format,
            chunk_size: req.embedding_provider.chunk_size,
            concurrency: req.embedding_provider.concurrency,
            base_delay_secs: req.embedding_provider.base_delay_secs,
        },
        db_settings: DatabaseSettings { path: PathBuf::from(db_path) },
        auth_settings: current.auth_settings.clone(),
        tls_settings: current.tls_settings.clone(),
        branding_settings: current.branding_settings.clone(),
    })
}

fn needs_restart(prev: &Settings, next: &Settings) -> bool {
    prev.app_settings.host != next.app_settings.host
        || prev.app_settings.port != next.app_settings.port
        || prev.app_settings.log_level != next.app_settings.log_level
        || prev.app_settings.log_file != next.app_settings.log_file
        || prev.app_settings.log_format != next.app_settings.log_format
        || prev.db_settings.path != next.db_settings.path
}

fn apply_settings_to_state(
    app: &ServerState,
    prev: &Settings,
    next: Settings,
) -> Result<UpdateConfigResponse, HttpError> {
    write_config_file(&app.config_path, &next).map_err(|err| HttpError::Internal {
        err: format!("Failed to write config file '{}': {err}", app.config_path.display()),
    })?;

    let restart_required = needs_restart(prev, &next);
    let new_client = EmbeddingClient::from_settings(&next.embedding_provider);
    let new_view = RuntimeConfig::from_settings(&next, next.app_settings.port, &app.config_path);

    {
        let mut provider_guard = app.embeddings_provider.write().map_err(|_| {
            HttpError::Internal { err: "Embeddings provider lock poisoned".to_owned() }
        })?;
        *provider_guard = new_client;
    }
    app.embeddings_cache.invalidate_all();

    {
        let mut settings_guard = app
            .settings
            .write()
            .map_err(|_| HttpError::Internal { err: "Settings lock poisoned".to_owned() })?;
        *settings_guard = next;
    }

    {
        let mut config_guard = app
            .config
            .write()
            .map_err(|_| HttpError::Internal { err: "Config lock poisoned".to_owned() })?;
        *config_guard = new_view.clone();
    }

    info!(
        path = %app.config_path.display(),
        restart_required,
        "Updated configuration file"
    );

    Ok(UpdateConfigResponse { config: new_view, restart_required })
}

/// `GET /api/config`
///
/// Returns the live configuration Gulfi is running with (secrets redacted).
#[utoipa::path(
    get,
    path = "/api/config",
    tag = "config",
    security(("cookie_auth" = []), ("bearer_auth" = [])),
    responses(
        (status = 200, description = "Live redacted runtime configuration", body = RuntimeConfig),
        (status = 401, description = "Authentication required", body = crate::server::into_http::ApiErrorResponse)
    )
)]
pub async fn runtime_config(
    State(app): State<ServerState>,
) -> Result<Json<RuntimeConfig>, HttpError> {
    let cfg = app
        .config
        .read()
        .map_err(|_| HttpError::Internal { err: "Config lock poisoned".to_owned() })?
        .clone();
    Ok(Json(cfg))
}

/// `PUT /api/config`
///
/// Validates, persists to the active YAML config file, and updates live runtime state.
#[utoipa::path(
    put,
    path = "/api/config",
    tag = "config",
    request_body = UpdateConfigRequest,
    security(("cookie_auth" = []), ("bearer_auth" = [])),
    responses(
        (status = 200, description = "Configuration updated", body = UpdateConfigResponse),
        (status = 400, description = "Invalid configuration payload", body = crate::server::into_http::ApiErrorResponse),
        (status = 401, description = "Authentication required", body = crate::server::into_http::ApiErrorResponse)
    )
)]
pub async fn update_runtime_config(
    State(app): State<ServerState>,
    AppJson(payload): AppJson<UpdateConfigRequest>,
) -> Result<Json<UpdateConfigResponse>, HttpError> {
    let prev = app
        .settings
        .read()
        .map_err(|_| HttpError::Internal { err: "Settings lock poisoned".to_owned() })?
        .clone();

    let next = validate_and_build_settings(&payload, &prev)?;
    let response = apply_settings_to_state(&app, &prev, next)?;
    Ok(Json(response))
}

/// `POST /api/config/reset`
///
/// Resets configuration to [`Settings::default()`], writes it to disk, and updates live state.
#[utoipa::path(
    post,
    path = "/api/config/reset",
    tag = "config",
    security(("cookie_auth" = []), ("bearer_auth" = [])),
    responses(
        (status = 200, description = "Configuration reset to defaults", body = UpdateConfigResponse),
        (status = 401, description = "Authentication required", body = crate::server::into_http::ApiErrorResponse)
    )
)]
pub async fn reset_runtime_config(
    State(app): State<ServerState>,
) -> Result<Json<UpdateConfigResponse>, HttpError> {
    let prev = app
        .settings
        .read()
        .map_err(|_| HttpError::Internal { err: "Settings lock poisoned".to_owned() })?
        .clone();

    let defaults = Settings {
        auth_settings: prev.auth_settings.clone(),
        tls_settings: prev.tls_settings.clone(),
        branding_settings: prev.branding_settings.clone(),
        ..Settings::default()
    };
    let response = apply_settings_to_state(&app, &prev, defaults)?;
    Ok(Json(response))
}
