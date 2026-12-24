use axum::{extract::State, http::StatusCode};

use crate::server::{into_http::HttpError, startup::ServerState};

#[utoipa::path(
    get,
    path = "/api/health_check",
    tag = "health",
    responses(
        (status = 204, description = "Server and SQLite database are healthy"),
        (status = 503, description = "SQLite database health check failed")
    )
)]
// gulfi[impl deploy.storage.read-pool-and-health]
pub async fn health_check(State(app): State<ServerState>) -> StatusCode {
    let ok = app
        .with_read_db(|conn| {
            conn.query_row("SELECT 1", [], |row| row.get::<_, i64>(0)).map_err(|e| {
                HttpError::Internal { err: format!("Health check DB query failed: {e}") }
            })
        })
        .await
        .is_ok();

    if ok { StatusCode::NO_CONTENT } else { StatusCode::SERVICE_UNAVAILABLE }
}
