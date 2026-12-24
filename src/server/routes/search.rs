use axum::{Extension, Json, extract::State};
use tracing::debug;

use crate::server::{
    extractors::SearchExtractor,
    into_http::HttpError,
    search::{SearchParams, SearchResult, run_search},
    startup::ServerState,
};

#[utoipa::path(
    get,
    path = "/api/search",
    tag = "search",
    params(SearchParams),
    security(("cookie_auth" = []), ("bearer_auth" = [])),
    responses(
        (status = 200, description = "Search results", body = SearchResult),
        (status = 400, description = "Invalid query or filters", body = crate::server::into_http::ApiErrorResponse),
        (status = 401, description = "Authentication required", body = crate::server::into_http::ApiErrorResponse),
        (status = 429, description = "Rate limit exceeded", body = crate::server::into_http::ApiErrorResponse)
    )
)]
#[axum::debug_handler]
// gulfi[impl api.search.sse-stream]
pub async fn search(
    SearchExtractor(params): SearchExtractor<SearchParams>,
    State(app): State<ServerState>,
    Extension(client): Extension<reqwest::Client>,
) -> Result<Json<SearchResult>, HttpError> {
    debug!(?params);
    run_search(app, client, params).await.map(Json)
}
