use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use crate::ingest::{Document, list_documents};

use crate::server::{into_http::HttpError, startup::ServerState};

pub async fn documents(State(app): State<ServerState>) -> Result<Json<Vec<Document>>, HttpError> {
    let conn = app.pool.acquire().await?;
    let docs = list_documents(&conn).map_err(HttpError::from_report)?;
    Ok(Json(docs))
}

pub async fn delete_document(
    Path(doc): Path<String>,
    State(app): State<ServerState>,
) -> Result<StatusCode, HttpError> {
    let conn = app.pool.acquire().await?;
    let deleted = crate::ingest::delete_document(&conn, &doc)
        .map_err(|e| HttpError::invalid_input(e.to_string()))?;

    if deleted {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(HttpError::missing_document(format!(
            "Document '{doc}' doesn't exist."
        )))
    }
}
