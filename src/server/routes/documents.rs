use crate::ingest::{DocumentSummary, list_document_summaries};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};

use crate::server::{into_http::HttpError, startup::ServerState};

#[utoipa::path(
    get,
    path = "/api/documents",
    tag = "documents",
    security(("cookie_auth" = []), ("bearer_auth" = [])),
    responses(
        (status = 200, description = "List of ingested datasets", body = [DocumentSummary]),
        (status = 401, description = "Authentication required", body = crate::server::into_http::ApiErrorResponse)
    )
)]
pub async fn documents(
    State(app): State<ServerState>,
) -> Result<Json<Vec<DocumentSummary>>, HttpError> {
    let docs = app
        .with_read_db(|conn| list_document_summaries(conn).map_err(|e| HttpError::from_report(&e)))
        .await?;
    Ok(Json(docs))
}

#[utoipa::path(
    delete,
    path = "/api/documents/{doc}",
    tag = "documents",
    params(("doc" = String, Path, description = "Document name to delete")),
    security(("cookie_auth" = []), ("bearer_auth" = [])),
    responses(
        (status = 204, description = "Dataset deleted"),
        (status = 400, description = "Dataset not found or invalid name", body = crate::server::into_http::ApiErrorResponse),
        (status = 401, description = "Authentication required", body = crate::server::into_http::ApiErrorResponse)
    )
)]
pub async fn delete_document(
    Path(doc): Path<String>,
    State(app): State<ServerState>,
) -> Result<StatusCode, HttpError> {
    let doc_name = doc.clone();
    let deleted = app
        .with_db(move |conn| {
            crate::ingest::delete_document(conn, &doc_name)
                .map_err(|e| HttpError::invalid_input(e.to_string()))
        })
        .await?;

    if deleted {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(HttpError::missing_document(format!("Document '{doc}' doesn't exist.")))
    }
}
