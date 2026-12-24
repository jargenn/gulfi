use crate::server::views::{format_display_timestamp, parse_sqlite_timestamp};
use axum::Json;
use axum::extract::Path;
use axum::extract::Query;
use eyre::{Result, eyre};
use serde::Serialize;
use serde_json::json;
use std::collections::HashMap;
use std::iter::zip;
use tracing::debug;
use tracing::info_span;

use crate::server::into_http::HttpError;
use axum::extract::State;
use http::StatusCode;
use rusqlite::params;
use serde::Deserialize;

use crate::server::startup::ServerState;

#[derive(Debug, Clone, Default, Serialize, Deserialize, utoipa::ToSchema)]
pub struct FavoriteSearchDetail {
    pub query: String,
    pub filters: Option<String>,
    pub strategy: String,
    #[serde(default)]
    pub peso_fts: f32,
    #[serde(default)]
    pub peso_semantic: f32,
    #[serde(default)]
    pub neighbors: u64,
}

#[derive(Debug, Clone, Default, Serialize, utoipa::ToSchema)]
pub struct Resultados {
    pub id: u64,
    pub nombre: String,
    pub data: String,
    pub busquedas: Vec<(String, String)>,
    pub detalles: Vec<FavoriteSearchDetail>,
    pub fecha: String,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
#[allow(dead_code)]
pub struct FavoritesListResponse {
    pub favoritos: Vec<Resultados>,
}

#[utoipa::path(
    get,
    path = "/api/{doc}/favorites",
    tag = "favorites",
    params(("doc" = String, Path, description = "Document name")),
    security(("cookie_auth" = []), ("bearer_auth" = [])),
    responses(
        (status = 200, description = "Saved favorites for dataset", body = FavoritesListResponse),
        (status = 400, description = "Document not found", body = crate::server::into_http::ApiErrorResponse),
        (status = 401, description = "Authentication required", body = crate::server::into_http::ApiErrorResponse)
    )
)]
#[tracing::instrument(name = "favorites.fetch", skip(app))]
pub async fn favoritos(
    Path(doc): Path<String>,
    State(app): State<ServerState>,
) -> Result<Json<serde_json::Value>, HttpError> {
    let favoritos = app
        .with_read_db(move |conn| {
            let doc_exists =
                crate::ingest::document_exists(conn, &doc).map_err(|e| HttpError::from_report(&e))?;

            if !doc_exists {
                return Err(HttpError::MissingDocument {
                    msg: format!("Document '{doc}' doesn't exists."),
                });
            }

            let query_span = info_span!("query.favorites");
            let _guard = query_span.enter();

            let mut statement = conn.prepare(
                "select id, nombre, data, timestamp, busquedas, tipos, detalles from favoritos where doc = :doc order by timestamp desc",
            )?;
            let rows = statement
                .query_map([doc], |row| {
                    let id = u64::try_from(row.get::<_, i64>(0).unwrap_or_default()).unwrap_or_default();
                    let nombre: String = row.get(1).unwrap_or_default();
                    let data: String = row.get(2).unwrap_or_default();
                    let timestamp_str: String = row.get(3).unwrap_or_default();

                    let busquedas: String = row.get(4).unwrap_or_default();
                    let tipos: String = row.get(5).unwrap_or_default();
                    let detalles_raw: Option<String> = row.get(6).ok();

                    let busquedas: Vec<String> = serde_json::from_str(&busquedas).map_err(|e| {
                        tracing::error!(
                            "Error al deserializar el string de busquedas a Vec<String>: {e}"
                        );

                        rusqlite::Error::ExecuteReturnedResults
                    })?;
                    let tipos: Vec<String> = serde_json::from_str(&tipos).map_err(|e| {
                        tracing::error!("Error al deserializar el string de tipos a Vec<String>: {e}");

                        rusqlite::Error::ExecuteReturnedResults
                    })?;

                    let timestamp = parse_sqlite_timestamp(&timestamp_str);

                    let busqueda_con_tipo: Vec<(String, String)> = zip(busquedas, tipos).collect();

                    let detalles: Vec<FavoriteSearchDetail> = detalles_raw
                        .as_deref()
                        .and_then(|raw| serde_json::from_str(raw).ok())
                        .unwrap_or_else(|| {
                            busqueda_con_tipo
                                .iter()
                                .map(|(query, strategy)| FavoriteSearchDetail {
                                    query: query.clone(),
                                    filters: None,
                                    strategy: strategy.clone(),
                                    peso_fts: 0.0,
                                    peso_semantic: 0.0,
                                    neighbors: 0,
                                })
                                .collect()
                        });

                    let data = Resultados {
                        id,
                        nombre,
                        data,
                        busquedas: busqueda_con_tipo,
                        detalles,
                        fecha: format_display_timestamp(timestamp),
                    };

                    Ok(data)
                })?
                .collect::<Result<Vec<Resultados>, _>>()?;
            Ok(rows)
        })
        .await?;

    Ok(Json(json! ({ "favoritos": favoritos})))
}

#[derive(Deserialize, Debug, utoipa::ToSchema)]
pub struct FavParams {
    pub nombre: String,
    pub data: Vec<String>,
    pub busquedas: Vec<Busquedas>,
}

#[derive(Serialize, Deserialize, Debug, utoipa::ToSchema)]
pub struct Busquedas {
    pub query: String,
    pub strategy: String,
    #[serde(default)]
    pub peso_fts: f32,
    #[serde(default)]
    pub peso_semantic: f32,
    #[serde(default)]
    pub neighbors: u64,
}

#[utoipa::path(
    post,
    path = "/api/{doc}/favorites",
    tag = "favorites",
    params(("doc" = String, Path, description = "Document name")),
    request_body = FavParams,
    security(("cookie_auth" = []), ("bearer_auth" = [])),
    responses(
        (status = 200, description = "Favorite saved", body = String),
        (status = 400, description = "Document not found or invalid query", body = crate::server::into_http::ApiErrorResponse),
        (status = 401, description = "Authentication required", body = crate::server::into_http::ApiErrorResponse)
    )
)]
#[tracing::instrument(skip(app), name = "favorites.add")]
pub async fn add_favoritos(
    Path(doc): Path<String>,
    State(app): State<ServerState>,
    Json(payload): Json<FavParams>,
) -> Result<(StatusCode, String), HttpError> {
    let nombre = payload.nombre.replace(|c: char| c.is_whitespace(), "_");
    let data = payload.data.join(", ");
    let busquedas = payload.busquedas;

    let mut queries = Vec::with_capacity(busquedas.len());
    let mut tipos = Vec::with_capacity(busquedas.len());
    let mut detalles = Vec::with_capacity(busquedas.len());

    for item in busquedas {
        let parsed = crate::query::Query::parse(&format!("query: {}", item.query))?;
        let filters = parsed.constraints.map(|map| {
            map.into_iter()
                .flat_map(|(field, constraints)| {
                    constraints.into_iter().map(move |constraint| format!("{field} {constraint}"))
                })
                .collect::<Vec<_>>()
                .join(", ")
        });
        queries.push(parsed.query.clone());
        tipos.push(item.strategy.clone());
        detalles.push(FavoriteSearchDetail {
            query: parsed.query,
            filters,
            strategy: item.strategy,
            peso_fts: item.peso_fts,
            peso_semantic: item.peso_semantic,
            neighbors: item.neighbors,
        });
    }

    let queries = serde_json::to_string(&queries)?;
    let tipos = serde_json::to_string(&tipos)?;
    let detalles = serde_json::to_string(&detalles)?;

    app.with_db(move |conn| {
        let doc_exists =
            crate::ingest::document_exists(conn, &doc).map_err(|e| HttpError::from_report(&e))?;

        if !doc_exists {
            return Err(HttpError::MissingDocument {
                msg: format!("Document '{doc}' doesn't exists."),
            });
        }

        let mut statement = conn.prepare(
            "insert into favoritos (nombre, data, doc, busquedas, tipos, detalles, timestamp) values (?,?,?,?,?,?,datetime('now', 'localtime'))",
        )?;

        statement.execute(params![nombre, data, doc, queries, tipos, detalles])?;
        Ok(())
    })
    .await?;

    Ok((StatusCode::OK, "Busqueda añadida a favoritos exitosamente!".to_string()))
}

#[utoipa::path(
    delete,
    path = "/api/{doc}/favorites",
    tag = "favorites",
    params(
        ("doc" = String, Path, description = "Document name"),
        ("nombre" = String, Query, description = "Favorite name to delete")
    ),
    security(("cookie_auth" = []), ("bearer_auth" = [])),
    responses(
        (status = 200, description = "Favorite deleted"),
        (status = 400, description = "Document not found", body = crate::server::into_http::ApiErrorResponse),
        (status = 401, description = "Authentication required", body = crate::server::into_http::ApiErrorResponse)
    )
)]
#[tracing::instrument(skip(app), name = "favorites.deleting")]
pub async fn delete_favoritos(
    Path(doc): Path<String>,
    State(app): State<ServerState>,
    Query(params): Query<HashMap<String, String>>,
) -> Result<StatusCode, HttpError> {
    let Some(nombre) = params.get("nombre").cloned() else {
        return Err(HttpError::from_report(&eyre!("No se encuentra el parametro 'nombre'.")));
    };
    debug!(?nombre);

    app.with_db(move |conn| {
        let doc_exists =
            crate::ingest::document_exists(conn, &doc).map_err(|e| HttpError::from_report(&e))?;

        if !doc_exists {
            return Err(HttpError::MissingDocument {
                msg: format!("Document '{doc}' doesn't exists."),
            });
        }

        let mut statement = conn.prepare("delete from favoritos where nombre = ? and doc = ?")?;
        statement.execute(params![nombre, doc])?;
        Ok(())
    })
    .await?;

    Ok(StatusCode::OK)
}
