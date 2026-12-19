use axum::{Json, extract::State};
use gulfi_ingest::{Document, list_documents};

use crate::{into_http::HttpError, startup::ServerState};

pub async fn documents(State(app): State<ServerState>) -> Result<Json<Vec<Document>>, HttpError> {
    let conn = app.pool.acquire().await?;
    let docs = list_documents(&conn).map_err(HttpError::from_report)?;
    Ok(Json(docs))
}
