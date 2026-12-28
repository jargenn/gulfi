use utoipa::{
    Modify, OpenApi,
    openapi::security::{ApiKey, ApiKeyValue, HttpAuthScheme, HttpBuilder, SecurityScheme},
};

use crate::ingest::{
    ColumnProfile, ColumnType, Document, DocumentSummary, Field, Filetype, IngestReport,
    IngestStrategy, SchemaProfile, SyncStatistics,
};
use crate::server::{
    into_http::ApiErrorResponse,
    routes::{
        ApplicationConfigView, AuthConfigView, AuthStatusResponse, Busquedas, DatabaseConfigView,
        EmbeddingProviderConfigView, FavParams, FavoriteSavedResponse, FavoriteSearchDetail,
        FavoritesListResponse, FileSchemaPreview, IngestMultipartForm, IngestPreview,
        IngestStreamEvent, LoginRequest, Resultados, RuntimeConfig, RuntimeInfoView, TlsConfigView,
        UpdateApplicationConfig, UpdateConfigRequest, UpdateConfigResponse, UpdateDatabaseConfig,
        UpdateEmbeddingProviderConfig,
    },
    search::SearchResult,
    views::{HistorialFullView, HistorialParams, HistorialView},
};
use crate::types::SearchStrategy;

struct SecurityAddon;

impl Modify for SecurityAddon {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        let components = openapi.components.get_or_insert_with(Default::default);
        components.add_security_scheme(
            "cookie_auth",
            SecurityScheme::ApiKey(ApiKey::Cookie(ApiKeyValue::new("gulfi_session"))),
        );
        components.add_security_scheme(
            "bearer_auth",
            SecurityScheme::Http(
                HttpBuilder::new()
                    .scheme(HttpAuthScheme::Bearer)
                    .description(Some("Static API token configured in auth_settings.api_token"))
                    .build(),
            ),
        );
    }
}

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Gulfi API",
        description = "HTTP API for the Gulfi hybrid search engine (FTS5 + cosine vector RRF).",
        license(name = "GPL-3.0-only")
    ),
    modifiers(&SecurityAddon),
    tags(
        (name = "health", description = "Liveness and readiness probes"),
        (name = "auth", description = "Single-admin session and token authentication"),
        (name = "search", description = "Full-text and hybrid RRF search"),
        (name = "documents", description = "Dataset catalog inspection and deletion"),
        (name = "ingest", description = "CSV/JSON/JSONL schema preview and ingestion"),
        (name = "history", description = "Per-dataset search history"),
        (name = "favorites", description = "Saved favorite searches"),
        (name = "config", description = "Runtime configuration inspection and updates")
    ),
    paths(
        crate::server::routes::health_check::health_check,
        crate::server::routes::auth::auth_status,
        crate::server::routes::auth::auth_login,
        crate::server::routes::auth::auth_logout,
        crate::server::routes::branding::branding_logo,
        crate::server::routes::branding::branding_login_image,
        crate::server::routes::search::search,
        crate::server::routes::documents::documents,
        crate::server::routes::documents::delete_document,
        crate::server::routes::ingest::preview_ingest,
        crate::server::routes::ingest::ingest_document,
        crate::server::routes::ingest::ingest_document_stream,
        crate::server::routes::history::historial_summary,
        crate::server::routes::history::historial_detailed,
        crate::server::routes::history::delete_historial,
        crate::server::routes::favorites::favoritos,
        crate::server::routes::favorites::add_favoritos,
        crate::server::routes::favorites::delete_favoritos,
        crate::server::routes::config::runtime_config,
        crate::server::routes::config::update_runtime_config,
        crate::server::routes::config::reset_runtime_config,
    ),
    components(schemas(
        ApiErrorResponse,
        AuthStatusResponse,
        LoginRequest,
        SearchStrategy,
        SearchResult,
        Document,
        Field,
        DocumentSummary,
        Filetype,
        ColumnType,
        ColumnProfile,
        SchemaProfile,
        FileSchemaPreview,
        IngestPreview,
        IngestMultipartForm,
        IngestStrategy,
        IngestStreamEvent,
        SyncStatistics,
        IngestReport,
        HistorialView,
        HistorialParams,
        HistorialFullView,
        FavoriteSearchDetail,
        Resultados,
        FavoritesListResponse,
        FavoriteSavedResponse,
        FavParams,
        Busquedas,
        RuntimeInfoView,
        ApplicationConfigView,
        DatabaseConfigView,
        EmbeddingProviderConfigView,
        AuthConfigView,
        TlsConfigView,
        RuntimeConfig,
        UpdateApplicationConfig,
        UpdateDatabaseConfig,
        UpdateEmbeddingProviderConfig,
        UpdateConfigRequest,
        UpdateConfigResponse,
    ))
)]
pub struct ApiDoc;

/// Renders Gulfi's `OpenAPI` 3.1 document as deterministic, pretty-printed JSON with a trailing newline.
pub fn openapi_json() -> Result<String, serde_json::Error> {
    let mut json = ApiDoc::openapi().to_pretty_json()?;
    json.push('\n');
    Ok(json)
}
