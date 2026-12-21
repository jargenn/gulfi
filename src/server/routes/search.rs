use axum::{Extension, Json, extract::State};
use tracing::debug;

use crate::server::{
    extractors::SearchExtractor,
    into_http::HttpError,
    search::{SearchParams, SearchResult, run_search},
    startup::ServerState,
};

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
