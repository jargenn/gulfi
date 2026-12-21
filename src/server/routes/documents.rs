use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use crate::ingest::{DocumentSummary, list_document_summaries};

use crate::server::{into_http::HttpError, startup::ServerState};

pub async fn documents(
    State(app): State<ServerState>,
) -> Result<Json<Vec<DocumentSummary>>, HttpError> {
    let docs = app
        .with_db(|conn| list_document_summaries(conn).map_err(HttpError::from_report))
        .await?;
    Ok(Json(docs))
}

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
        Err(HttpError::missing_document(format!(
            "Document '{doc}' doesn't exist."
        )))
    }
}
