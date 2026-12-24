use eyre::eyre;
use rusqlite::{Row, params};
use std::collections::HashMap;

use crate::server::into_http::HttpError;
use axum::{
    Json,
    extract::{Path, Query, State},
};
use http::StatusCode;
use rusqlite::Connection;
use tracing::debug;

use crate::server::{
    HistorialView,
    startup::ServerState,
    views::{HistorialFullView, HistorialParams, parse_sqlite_timestamp},
};
use crate::types::SearchStrategy;

#[utoipa::path(
    get,
    path = "/api/{doc}/history",
    tag = "history",
    params(("doc" = String, Path, description = "Document name")),
    security(("cookie_auth" = []), ("bearer_auth" = [])),
    responses(
        (status = 200, description = "Search history summary", body = [HistorialView]),
        (status = 400, description = "Document not found", body = crate::server::into_http::ApiErrorResponse),
        (status = 401, description = "Authentication required", body = crate::server::into_http::ApiErrorResponse)
    )
)]
#[axum::debug_handler]
#[tracing::instrument(name = "history.fetch_summary", skip(app))]
pub async fn historial_summary(
    Path(doc): Path<String>,
    State(app): State<ServerState>,
) -> eyre::Result<Json<Vec<HistorialView>>, HttpError> {
    let result = app
        .with_read_db(move |conn| {
            let doc_exists = crate::ingest::document_exists(conn, &doc)
                .map_err(|e| HttpError::from_report(&e))?;

            if !doc_exists {
                return Err(HttpError::MissingDocument {
                    msg: format!("Document '{doc}' doesn't exists."),
                });
            }

            get_historial(
                conn,
                "select id, query from historial where doc = :doc order by timestamp desc",
                |row| {
                    let id =
                        u64::try_from(row.get::<_, i64>(0).unwrap_or_default()).unwrap_or_default();
                    let query: String = row.get(1).unwrap_or_default();

                    let data = HistorialView::new(id, query);

                    Ok(data)
                },
                doc,
            )
        })
        .await?;

    Ok(Json(result))
}

#[utoipa::path(
    get,
    path = "/api/{doc}/history-full",
    tag = "history",
    params(("doc" = String, Path, description = "Document name")),
    security(("cookie_auth" = []), ("bearer_auth" = [])),
    responses(
        (status = 200, description = "Detailed search history", body = [HistorialFullView]),
        (status = 400, description = "Document not found", body = crate::server::into_http::ApiErrorResponse),
        (status = 401, description = "Authentication required", body = crate::server::into_http::ApiErrorResponse)
    )
)]
#[axum::debug_handler]
#[tracing::instrument(name = "history.fetch_detailed", skip(app))]
pub async fn historial_detailed(
    Path(doc): Path<String>,
    State(app): State<ServerState>,
) -> eyre::Result<Json<Vec<HistorialFullView>>, HttpError> {
    let result = app
        .with_read_db(move |conn| {
            let doc_exists =
                crate::ingest::document_exists(conn, &doc).map_err(|e| HttpError::from_report(&e))?;

            if !doc_exists {
                return Err(HttpError::MissingDocument {
                    msg: format!("Document '{doc}' doesn't exists."),
                });
            }

            let doc_for_row = doc.clone();
            get_historial(
                conn,
                "select id, query, strategy, peso_fts, peso_semantic, neighbors, timestamp from historial where doc = :doc order by timestamp desc",
                move |row| {
                    let id = u64::try_from(row.get::<_, i64>(0).unwrap_or_default()).unwrap_or_default();
                    let raw_query: String = row.get(1).unwrap_or_default();
                    let strategy: SearchStrategy = row.get(2).unwrap_or_default();
                    let peso_fts: f32 = row.get(3).unwrap_or_default();
                    let peso_semantic: f32 = row.get(4).unwrap_or_default();
                    let neighbors = u64::try_from(row.get::<_, i64>(5).unwrap_or_default()).unwrap_or_default();
                    let timestamp_str: String = row.get(6).unwrap_or_default();

                    let timestamp = parse_sqlite_timestamp(&timestamp_str);

                    let proper_str = format!("query:{raw_query}");
                    let (search_str, filters) = match crate::query::Query::parse(&proper_str) {
                        Ok(parsed) => {
                            let filters = parsed.constraints.map(|map| {
                                map.into_iter()
                                    .flat_map(|(field, constraints)| {
                                        constraints
                                            .into_iter()
                                            .map(move |constraint| format!("{field} {constraint}"))
                                    })
                                    .collect::<Vec<_>>()
                                    .join(",")
                            });
                            (parsed.query, filters)
                        }
                        Err(_) => (raw_query, None),
                    };

                    let historial_params = HistorialParams::new(
                        filters,
                        strategy,
                        peso_fts,
                        peso_semantic,
                        neighbors,
                        timestamp,
                    );

                    let data =
                        HistorialFullView::new(id, search_str, doc_for_row.clone(), historial_params);

                    Ok(data)
                },
                doc,
            )
        })
        .await?;

    Ok(Json(result))
}

#[utoipa::path(
    delete,
    path = "/api/{doc}/history",
    tag = "history",
    params(
        ("doc" = String, Path, description = "Document name"),
        ("id" = Option<i64>, Query, description = "History entry ID to delete"),
        ("query" = Option<String>, Query, description = "Query string to delete (used when id is omitted)")
    ),
    security(("cookie_auth" = []), ("bearer_auth" = [])),
    responses(
        (status = 200, description = "History entry deleted"),
        (status = 400, description = "Document not found", body = crate::server::into_http::ApiErrorResponse),
        (status = 401, description = "Authentication required", body = crate::server::into_http::ApiErrorResponse)
    )
)]
#[tracing::instrument(skip(app), name = "history.deleting")]
pub async fn delete_historial(
    Path(doc): Path<String>,
    State(app): State<ServerState>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<StatusCode, HttpError> {
    let id = params
        .get("id")
        .map(|raw| {
            raw.parse::<i64>()
                .map_err(|_| HttpError::from_report(&eyre!("El parametro 'id' no es valido.")))
        })
        .transpose()?;
    let query = params.get("query").cloned();

    if id.is_none() && query.is_none() {
        return Err(HttpError::from_report(&eyre!("No se encuentra el parametro 'id' o 'query'.")));
    }
    debug!(?id, ?query);

    app.with_db(move |conn| {
        let doc_exists =
            crate::ingest::document_exists(conn, &doc).map_err(|e| HttpError::from_report(&e))?;

        if !doc_exists {
            return Err(HttpError::MissingDocument {
                msg: format!("Document '{doc}' doesn't exists."),
            });
        }

        if let Some(id) = id {
            let mut statement = conn.prepare("delete from historial where id = ? and doc = ?")?;
            statement.execute(params![id, doc])?;
        } else if let Some(query) = query {
            let mut statement =
                conn.prepare("delete from historial where query = ? and doc = ?")?;
            statement.execute(params![query, doc])?;
        }
        Ok(())
    })
    .await?;

    Ok(StatusCode::OK)
}

fn get_historial<T, U>(
    conn: &Connection,
    query: &str,
    f: U,
    doc: String,
) -> Result<Vec<T>, HttpError>
where
    U: Fn(&Row) -> Result<T, rusqlite::Error>,
{
    let mut statement = conn.prepare_cached(query)?;

    let rows = statement.query_map([doc], |row| f(row))?.collect::<Result<Vec<T>, _>>()?;

    Ok(rows)
}
