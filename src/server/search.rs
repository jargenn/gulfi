use std::{collections::BTreeMap, convert::Infallible, fmt::Write as _, sync::Arc};

use axum::response::{Sse, sse::Event};
use futures::Stream;
use crate::ingest::Document;
use crate::query::{Constraint, Filter, Query};
use crate::types::SearchStrategy;
use reqwest::Client;
use rusqlite::{ToSql, types::ValueRef};
use serde::{Deserialize, Serialize};
use tracing::{error, info_span, instrument};
use zerocopy::IntoBytes;

use crate::server::{into_http::HttpError, startup::ServerState};

const DEFAULT_FTS_LIMIT: i64 = 100;

#[derive(Deserialize, Debug, Clone)]
pub struct SearchParams {
    #[serde(rename = "query")]
    pub search_str: String,
    pub document: String,
    pub strategy: SearchStrategy,
    pub peso_fts: f32,
    pub peso_semantic: f32,
    #[serde(rename = "k")]
    pub k_neighbors: u64,
    pub batch_size: Option<usize>,
    /// Optional JSON-encoded `Vec<crate::query::Filter>` for structured UI filters.
    pub filters: Option<String>,
    /// Optional maximum number of rows for FTS searches (defaults to 100).
    pub limit: Option<u64>,
}

#[derive(Debug, Clone)]
pub enum SqlParam {
    Text(String),
    Int(i64),
    Float(f64),
    Blob(Vec<u8>),
}

impl ToSql for SqlParam {
    fn to_sql(&self) -> rusqlite::Result<rusqlite::types::ToSqlOutput<'_>> {
        match self {
            SqlParam::Text(s) => s.to_sql(),
            SqlParam::Int(i) => i.to_sql(),
            SqlParam::Float(f) => f.to_sql(),
            SqlParam::Blob(b) => b.to_sql(),
        }
    }
}

#[instrument(name = "searching", skip(state, client, params), fields(source = tracing::field::Empty))]
pub async fn search_stream(
    state: ServerState,
    client: Client,
    params: SearchParams,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let state = state.clone();
    let client = client.clone();

    let s = async_stream::stream! {
        let search_result = match prepare_search(&state, &params).await {
            Ok(res) => res,
            Err(e) => {
                let error_msg = StreamMessage::Error { msg: e.to_string() };
                yield Ok(Event::default().data(
                    serde_json::to_string(&error_msg).expect("Failed to serialize error msg"),
                ));
                return;
            }
        };

        let mut row_count = 0;
        match stream_results(
            search_result,
            client,
            state,
            params.batch_size.unwrap_or(10),
        )
        .await
        {
            Ok(mut result_stream) => {
                while let Some(result) = result_stream.recv().await {
                    match result {
                        Ok(msg) => {
                            if let StreamMessage::Rows { data } = &msg {
                                row_count += data.len();
                            }
                            yield Ok(Event::default().data(
                                serde_json::to_string(&msg).expect("Failed to serialize message"),
                            ));
                        }
                        Err(err) => {
                            let error_msg = StreamMessage::Error { msg: err.to_string() };
                            yield Ok(Event::default().data(
                                serde_json::to_string(&error_msg)
                                    .expect("Failed to serialize error msg"),
                            ));
                            break;
                        }
                    }
                }
            }
            Err(err) => {
                let error_msg = StreamMessage::Error { msg: err.to_string() };
                yield Ok(Event::default().data(
                    serde_json::to_string(&error_msg).expect("Failed to serialize error msg"),
                ));
            }
        }

        let complete = StreamMessage::Complete { total_sent: row_count };
        yield Ok(Event::default().data(
            serde_json::to_string(&complete).expect("Failed to serialize complete message"),
        ));
    };

    Sse::new(s)
}

async fn prepare_search(
    state: &ServerState,
    params: &SearchParams,
) -> Result<StreamSearch, HttpError> {
    let conn = state.pool.acquire().await?;
    let document = crate::ingest::get_document(&conn, &params.document)
        .map_err(HttpError::from_report)?
        .ok_or_else(|| {
            HttpError::missing_document(format!("Document {} not found", params.document))
        })?;

    let structured_filters: Vec<Filter> = match &params.filters {
        Some(raw) if !raw.trim().is_empty() => {
            let mut de = serde_json::Deserializer::from_str(raw);
            serde_path_to_error::deserialize(&mut de).map_err(|e| {
                HttpError::invalid_input(format!(
                    "Invalid 'filters' JSON at '{}': {}",
                    e.path(),
                    e.inner()
                ))
            })?
        }
        _ => Vec::new(),
    };

    let mut query = if !structured_filters.is_empty() && !params.search_str.trim().starts_with("query:") {
        Query::from_raw(&params.search_str, structured_filters).map_err(HttpError::from)?
    } else {
        let mut parsed =
            Query::parse(&format!("query: {}", params.search_str)).map_err(HttpError::from)?;
        parsed.merge_filters(structured_filters).map_err(HttpError::from)?;
        parsed
    };

    validate_and_canonicalize_constraints(&document, &mut query)?;

    Ok(StreamSearch {
        document,
        query,
        strategy: params.strategy,
        k_neighbors: params.k_neighbors,
        weight_fts: params.peso_fts,
        weight_vec: params.peso_semantic,
        limit: params.limit.map(|l| l as i64).unwrap_or(DEFAULT_FTS_LIMIT),
    })
}

async fn stream_results(
    search: StreamSearch,
    client: Client,
    state: ServerState,
    batch_size: usize,
) -> eyre::Result<tokio::sync::mpsc::Receiver<Result<StreamMessage, eyre::Error>>> {
    let pool = state.pool.clone();
    let conn_handle = {
        let span = info_span!("conn.acquire");
        let _guard = span.enter();
        pool.acquire().await?
    };

    let query_emb = {
        let span = info_span!("query.embedding");
        let _guard = span.enter();

        state
            .get_embeddings(&search.query.query, &client, search.strategy, &span)
            .await?
            .into_inner()
    };

    let (result_tx, result_rx) =
        tokio::sync::mpsc::channel::<Result<StreamMessage, eyre::Error>>(batch_size * 2);
    let (meta_tx, meta_rx) = tokio::sync::oneshot::channel::<Result<Vec<String>, eyre::Error>>();
    let (tx, mut rx) =
        tokio::sync::mpsc::channel::<Result<Vec<String>, rusqlite::Error>>(batch_size * 2);

    tokio::task::spawn_blocking(move || -> eyre::Result<()> {
        let (sql, named_params) = match build_query(&search, query_emb) {
            Ok(built) => built,
            Err(e) => {
                let _ = meta_tx.send(Err(eyre::eyre!("{e}")));
                return Ok(());
            }
        };

        let mut stmt = match conn_handle.prepare_cached(&sql) {
            Ok(s) => s,
            Err(e) => {
                let _ = meta_tx.send(Err(eyre::eyre!("Database error: {e}")));
                return Ok(());
            }
        };

        let columns: Vec<String> = stmt.column_names().into_iter().map(str::to_owned).collect();
        if meta_tx.send(Ok(columns)).is_err() {
            return Ok(());
        }

        let named_refs: Vec<(&str, &dyn ToSql)> =
            named_params.iter().map(|(k, v)| (k.as_str(), v as &dyn ToSql)).collect();

        let span = info_span!("search.query");
        let _guard = span.enter();

        let rows = stmt.query_map(named_refs.as_slice(), process_row_to_strings)?;

        for row_result in rows {
            if tx.blocking_send(row_result).is_err() {
                break;
            }
        }
        Ok(())
    });

    tokio::spawn(async move {
        match meta_rx.await {
            Ok(Ok(columns)) => {
                if result_tx.send(Ok(StreamMessage::Metadata { columns })).await.is_err() {
                    return;
                }
            }
            Ok(Err(err)) => {
                let _ = result_tx.send(Err(err)).await;
                return;
            }
            Err(_) => {
                let _ = result_tx.send(Err(eyre::eyre!("Search worker exited unexpectedly"))).await;
                return;
            }
        }

        let mut batch = Vec::with_capacity(batch_size);

        while let Some(row_result) = rx.recv().await {
            match row_result {
                Ok(row_data) => {
                    batch.push(row_data);

                    if batch.len() >= batch_size {
                        let batch_msg = StreamMessage::Rows { data: std::mem::take(&mut batch) };
                        if result_tx.send(Ok(batch_msg)).await.is_err() {
                            break;
                        }
                    }
                }
                Err(e) => {
                    error!("sqlite row error: {e:?}");
                    let _ = result_tx.send(Err(eyre::eyre!("Database error: {e}"))).await;
                    break;
                }
            }
        }
        if !batch.is_empty() {
            let batch_msg = StreamMessage::Rows { data: std::mem::take(&mut batch) };
            let _ = result_tx.send(Ok(batch_msg)).await;
        }
    });

    Ok(result_rx)
}

/// Builds a safe FTS5 MATCH expression from user input:
/// - Preserves explicit `"quoted phrases"` (escaping internal quotes cleanly).
/// - Tokenizes unquoted words into `"word"*` prefix terms joined by `AND` so multi-word
///   queries match non-adjacent terms without triggering FTS5 syntax errors.
pub fn build_fts_match_expr(raw: &str) -> String {
    let mut terms = Vec::new();
    let mut chars = raw.trim().chars().peekable();

    while let Some(&ch) = chars.peek() {
        if ch.is_whitespace() {
            chars.next();
            continue;
        }

        if ch == '"' {
            chars.next();
            let mut phrase = String::new();
            for c in chars.by_ref() {
                if c == '"' {
                    break;
                }
                phrase.push(c);
            }
            let trimmed = phrase.trim();
            if !trimmed.is_empty() {
                let escaped = trimmed.replace('"', "\"\"");
                terms.push(format!("\"{escaped}\""));
            }
        } else {
            let mut word = String::new();
            while let Some(&c) = chars.peek() {
                if c.is_whitespace() || c == '"' {
                    break;
                }
                word.push(c);
                chars.next();
            }
            let trimmed = word.trim();
            if !trimmed.is_empty() {
                let escaped = trimmed.replace('"', "\"\"");
                terms.push(format!("\"{escaped}\"*"));
            }
        }
    }

    if terms.is_empty() {
        let escaped = raw.trim().replace('"', "\"\"");
        format!("\"{escaped}\"")
    } else {
        terms.join(" AND ")
    }
}

pub fn build_query(
    search: &StreamSearch,
    query_emb: Option<Arc<Vec<f32>>>,
) -> Result<(String, Vec<(String, SqlParam)>), HttpError> {
    let result = match search.strategy {
        SearchStrategy::Fts => build_fts_query(search),
        SearchStrategy::ReciprocalRankFusion => build_rrf_query(search, query_emb)?,
    };
    Ok(result)
}

fn build_fts_query(search: &StreamSearch) -> (String, Vec<(String, SqlParam)>) {
    let doc_name = &search.document.name;
    let mut fields = String::new();
    for field in &search.document.fields {
        if !field.vec_input {
            let _ = write!(fields, "{doc_name}.\"{}\", ", field.name);
        }
    }

    let select_clause = format!(
        "select -fts_{doc_name}.rank as score, {fields}highlight(fts_{doc_name}, 0, '<b style=\"color: green;\">', '</b>') as input, 'fts' as match_type \
         from fts_{doc_name} \
         join {doc_name} on {doc_name}.id = fts_{doc_name}.rowid"
    );

    let (mut conditions, mut params) =
        build_conditions(doc_name, search.query.constraints.as_ref());

    conditions.push(format!("fts_{doc_name}.vec_input match :query"));
    params.push((":query".to_owned(), SqlParam::Text(build_fts_match_expr(&search.query.query))));
    params.push((":limit".to_owned(), SqlParam::Int(search.limit)));

    let where_clause = format!("where {}", conditions.join(" and "));
    let sql = format!("{select_clause} {where_clause} order by fts_{doc_name}.rank asc limit :limit");

    (sql, params)
}

fn build_rrf_query(
    search: &StreamSearch,
    query_emb: Option<Arc<Vec<f32>>>,
) -> Result<(String, Vec<(String, SqlParam)>), HttpError> {
    let embedding = query_emb
        .ok_or_else(|| HttpError::Internal { err: "failed to create embedding".to_owned() })?;
    let embedding = embedding.as_bytes().to_vec();

    let doc_name = &search.document.name;
    let mut fields = String::new();
    for field in &search.document.fields {
        if !field.vec_input {
            let _ = write!(fields, "{doc_name}.\"{}\", ", field.name);
        }
    }

    let (conditions, filter_params) = build_conditions(doc_name, search.query.constraints.as_ref());
    let has_filters = !conditions.is_empty();

    let mut params: Vec<(String, SqlParam)> = vec![
        (":embedding".to_owned(), SqlParam::Blob(embedding)),
        (":k".to_owned(), SqlParam::Int(search.k_neighbors as i64)),
        (":query".to_owned(), SqlParam::Text(build_fts_match_expr(&search.query.query))),
        (":rrf_k".to_owned(), SqlParam::Int(60)),
        (":weight_fts".to_owned(), SqlParam::Float(f64::from(search.weight_fts))),
        (":weight_vec".to_owned(), SqlParam::Float(f64::from(search.weight_vec))),
    ];
    params.extend(filter_params);

    let filtered_cte = if has_filters {
        format!(
            "filtered_ids as (\n    select id from {doc_name} where {}\n),\n",
            conditions.join(" and ")
        )
    } else {
        String::new()
    };

    let vec_filter = if has_filters {
        " and row_id in (select id from filtered_ids)"
    } else {
        ""
    };

    let fts_filter = if has_filters {
        " and rowid in (select id from filtered_ids)"
    } else {
        ""
    };

    let sql = format!(
        "with {filtered_cte}vec_matches as (
            select
                row_id,
                row_number() over (order by distance) as rank_number,
                distance
            from vec_{doc_name}
            where vec_input_embedding match :embedding
              and k = :k{vec_filter}
        ),
        fts_matches as (
            select
                rowid as row_id,
                row_number() over (order by rank) as rank_number,
                -rank as score
            from fts_{doc_name}
            where vec_input match :query{fts_filter}
        )
        select
            {fields}{doc_name}.vec_input as input,
            vec_matches.rank_number as vec_rank,
            fts_matches.rank_number as fts_rank,
            (
                coalesce(1.0 / (:rrf_k + fts_matches.rank_number), 0.0) * :weight_fts +
                coalesce(1.0 / (:rrf_k + vec_matches.rank_number), 0.0) * :weight_vec
            ) as combined_rank,
            vec_matches.distance as vec_distance,
            fts_matches.score as fts_score
        from fts_matches
        full outer join vec_matches on vec_matches.row_id = fts_matches.row_id
        join {doc_name} on {doc_name}.id = coalesce(fts_matches.row_id, vec_matches.row_id)
        order by combined_rank desc;"
    );

    Ok((sql, params))
}

fn build_conditions(
    doc_name: &str,
    constraints: Option<&BTreeMap<String, Vec<Constraint>>>,
) -> (Vec<String>, Vec<(String, SqlParam)>) {
    let mut conditions = Vec::new();
    let mut params = Vec::new();

    if let Some(constraints) = constraints {
        for (col, values) in constraints {
            let qualified = format!("{doc_name}.\"{col}\"");
            for (i, cons) in values.iter().enumerate() {
                let param_name = format!(":f_{col}_{i}");
                let (condition, param) = match cons {
                    Constraint::Contains(v) => (
                        format!("LOWER({qualified}) LIKE LOWER('%' || {param_name} || '%')"),
                        SqlParam::Text(v.clone()),
                    ),
                    Constraint::Exact(v) => (
                        format!("LOWER({qualified}) = LOWER({param_name})"),
                        SqlParam::Text(v.clone()),
                    ),
                    Constraint::NotEqual(v) => (
                        format!("LOWER({qualified}) != LOWER({param_name})"),
                        SqlParam::Text(v.clone()),
                    ),
                    Constraint::GreaterThan(v) => range_condition(&qualified, ">", &param_name, v),
                    Constraint::GreaterThanOrEqual(v) => {
                        range_condition(&qualified, ">=", &param_name, v)
                    }
                    Constraint::LesserThan(v) => range_condition(&qualified, "<", &param_name, v),
                    Constraint::LesserThanOrEqual(v) => {
                        range_condition(&qualified, "<=", &param_name, v)
                    }
                };

                conditions.push(condition);
                params.push((param_name, param));
            }
        }
    }

    (conditions, params)
}

fn range_condition(qualified_col: &str, op: &str, param_name: &str, raw_value: &str) -> (String, SqlParam) {
    if let Ok(num) = raw_value.trim().parse::<f64>() {
        (format!("CAST({qualified_col} AS REAL) {op} {param_name}"), SqlParam::Float(num))
    } else {
        (format!("{qualified_col} {op} {param_name}"), SqlParam::Text(raw_value.to_owned()))
    }
}

fn process_row_to_strings(row: &rusqlite::Row<'_>) -> Result<Vec<String>, rusqlite::Error> {
    (0..row.as_ref().column_count())
        .map(|idx| {
            let val = match row.get_ref(idx)? {
                ValueRef::Null => String::new(),
                ValueRef::Text(text) => String::from_utf8_lossy(text).into_owned(),
                ValueRef::Real(real) => format!("{real:.3}"),
                ValueRef::Integer(int) => int.to_string(),
                ValueRef::Blob(_) => "[blob]".to_owned(),
            };
            Ok(val)
        })
        .collect()
}

fn validate_and_canonicalize_constraints(
    document: &Document,
    query: &mut Query,
) -> Result<(), HttpError> {
    let valid_fields: Vec<String> = document
        .fields
        .iter()
        .filter(|field| !field.vec_input)
        .map(|field| field.name.clone())
        .collect();

    let Some(constraints) = query.constraints.take() else {
        return Ok(());
    };

    let mut invalid_fields = Vec::new();
    let mut canonical: BTreeMap<String, Vec<Constraint>> = BTreeMap::new();

    for (raw_field, values) in constraints {
        if let Some(matched) =
            valid_fields.iter().find(|f| f.eq_ignore_ascii_case(&raw_field))
        {
            canonical.entry(matched.clone()).or_default().extend(values);
        } else {
            invalid_fields.push(raw_field);
        }
    }

    if !invalid_fields.is_empty() {
        return Err(HttpError::bad_request(
            "You are looking for fields that don't exist in the document.".to_owned(),
            valid_fields,
            invalid_fields,
        ));
    }

    query.constraints = if canonical.is_empty() { None } else { Some(canonical) };
    Ok(())
}

pub struct StreamSearch {
    pub document: Document,
    pub query: Query,
    pub strategy: SearchStrategy,
    pub k_neighbors: u64,
    pub weight_fts: f32,
    pub weight_vec: f32,
    pub limit: i64,
}

#[derive(Serialize)]
#[serde(tag = "type")]
enum StreamMessage {
    #[serde(rename = "metadata")]
    Metadata { columns: Vec<String> },
    #[serde(rename = "rows")]
    Rows { data: Vec<Vec<String>> },
    #[serde(rename = "complete")]
    Complete { total_sent: usize },
    #[serde(rename = "error")]
    Error { msg: String },
}
