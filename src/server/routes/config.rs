use axum::{Json, extract::State};
use serde::{Deserialize, Serialize};

use crate::server::{configuration::Settings, startup::ServerState};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RuntimeInfoView {
    pub version: String,
    pub sqlite_version: String,
    pub vector_engine: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ApplicationConfigView {
    pub name: String,
    pub host: String,
    pub port: u16,
    pub log_level: String,
    pub open_browser: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DatabaseConfigView {
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RuntimeConfig {
    pub runtime: RuntimeInfoView,
    pub application: ApplicationConfigView,
    pub database: DatabaseConfigView,
    pub embedding_provider: EmbeddingProviderConfigView,
}

impl RuntimeConfig {
    #[must_use]
    // gulfi[impl api.config.redact-secrets]
    pub fn from_settings(settings: &Settings, bound_port: u16) -> Self {
        Self {
            runtime: RuntimeInfoView {
                version: env!("CARGO_PKG_VERSION").to_owned(),
                sqlite_version: rusqlite::version().to_owned(),
                vector_engine: "pure-rust cosine".to_owned(),
            },
            application: ApplicationConfigView {
                name: settings.app_settings.name.clone(),
                host: settings.app_settings.host.to_string(),
                port: bound_port,
                log_level: settings.app_settings.log_level.clone(),
                open_browser: settings.app_settings.open_browser,
            },
            database: DatabaseConfigView {
                path: settings.db_settings.path.display().to_string(),
            },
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
        }
    }
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        let defaults = Settings::default();
        let port = defaults.app_settings.port;
        Self::from_settings(&defaults, port)
    }
}

/// `GET /api/config`
///
/// Returns the live configuration Gulfi is running with (secrets redacted).
pub async fn runtime_config(State(app): State<ServerState>) -> Json<RuntimeConfig> {
    Json((*app.config).clone())
}
