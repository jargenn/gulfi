use std::{
    collections::{BTreeMap, HashMap},
    convert::Infallible,
    fmt::Write as _,
    sync::Arc,
};

use axum::response::{Sse, sse::Event};
use futures::Stream;
use crate::ingest::Document;
use crate::query::{Constraint, Filter, Query};
use crate::types::SearchStrategy;
use crate::vector::search_top_k;
use reqwest::Client;
use rusqlite::{Connection, ToSql, types::ValueRef};
use serde::{Deserialize, Serialize};
use tracing::{info_span, instrument};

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
    let doc_name = params.document.clone();
    let document = state
        .with_db(move |conn| {
            crate::ingest::get_document(conn, &doc_name)
                .map_err(HttpError::from_report)?
                .ok_or_else(|| {
                    HttpError::missing_document(format!("Document {doc_name} not found"))
                })
        })
        .await?;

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

    tokio::spawn(async move {
        let search_result = state
            .with_db(move |conn| {
                let span = info_span!("search.query");
                let _guard = span.enter();
                execute_search(conn, &search, query_emb)
            })
            .await;

        let search_result = match search_result {
            Ok(res) => res,
            Err(err) => {
                let _ = result_tx.send(Err(eyre::eyre!("{err}"))).await;
                return;
            }
        };

        if result_tx
            .send(Ok(StreamMessage::Metadata { columns: search_result.columns }))
            .await
            .is_err()
        {
            return;
        }

        let batch_size = batch_size.max(1);
        let mut iter = search_result.rows.into_iter();
        loop {
            let batch: Vec<Vec<String>> = iter.by_ref().take(batch_size).collect();
            if batch.is_empty() {
                break;
            }
            if result_tx.send(Ok(StreamMessage::Rows { data: batch })).await.is_err() {
                break;
            }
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

const RRF_K: f64 = 60.0;

#[derive(Debug, Clone)]
pub struct SearchResult {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

pub fn execute_search(
    conn: &Connection,
    search: &StreamSearch,
    query_emb: Option<Arc<Vec<f32>>>,
) -> Result<SearchResult, HttpError> {
    match search.strategy {
        SearchStrategy::Fts => execute_fts_search(conn, search),
        SearchStrategy::ReciprocalRankFusion => execute_rrf_search(conn, search, query_emb),
    }
}

fn execute_fts_search(conn: &Connection, search: &StreamSearch) -> Result<SearchResult, HttpError> {
    let doc_name = &search.document.name;
    let (sql, named_params) = build_fts_query(search);
    let mut stmt = conn.prepare_cached(&sql).map_err(|e| HttpError::Internal {
        err: format!("Failed to prepare FTS query for '{doc_name}': {e}"),
    })?;

    let columns: Vec<String> = stmt.column_names().into_iter().map(str::to_owned).collect();
    let named_refs: Vec<(&str, &dyn ToSql)> =
        named_params.iter().map(|(k, v)| (k.as_str(), v as &dyn ToSql)).collect();

    let rows = stmt
        .query_map(named_refs.as_slice(), process_row_to_strings)
        .map_err(|e| HttpError::Internal {
            err: format!("Failed to execute FTS query for '{doc_name}': {e}"),
        })?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| HttpError::Internal {
            err: format!("Failed to read FTS result rows for '{doc_name}': {e}"),
        })?;

    Ok(SearchResult { columns, rows })
}

pub fn build_fts_query(search: &StreamSearch) -> (String, Vec<(String, SqlParam)>) {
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

#[derive(Default)]
struct RrfEntry {
    vec_rank: Option<i64>,
    vec_distance: Option<f64>,
    fts_rank: Option<i64>,
    fts_score: Option<f64>,
}

fn execute_rrf_search(
    conn: &Connection,
    search: &StreamSearch,
    query_emb: Option<Arc<Vec<f32>>>,
) -> Result<SearchResult, HttpError> {
    let embedding = query_emb
        .ok_or_else(|| HttpError::Internal { err: "failed to create embedding".to_owned() })?;

    let doc_name = &search.document.name;
    let non_vec_fields: Vec<&str> = search
        .document
        .fields
        .iter()
        .filter(|field| !field.vec_input)
        .map(|field| field.name.as_str())
        .collect();

    let mut columns: Vec<String> = non_vec_fields.iter().map(|f| (*f).to_owned()).collect();
    columns.extend([
        "input".to_owned(),
        "vec_rank".to_owned(),
        "fts_rank".to_owned(),
        "combined_rank".to_owned(),
        "vec_distance".to_owned(),
        "fts_score".to_owned(),
    ]);

    let (conditions, filter_params) = build_conditions(doc_name, search.query.constraints.as_ref());
    let filter_where = if conditions.is_empty() { None } else { Some(conditions.join(" and ")) };
    let filter_refs: Vec<(&str, &dyn ToSql)> =
        filter_params.iter().map(|(k, v)| (k.as_str(), v as &dyn ToSql)).collect();

    // 1. Vector top-k (pure Rust exact cosine with SQL pre-filtering)
    let vec_matches = search_top_k(
        conn,
        doc_name,
        &embedding,
        search.k_neighbors as usize,
        filter_where.as_deref(),
        filter_refs.as_slice(),
    )
    .map_err(|e| HttpError::Internal { err: format!("Vector search error: {e}") })?;

    // 2. FTS5 matches (with the same SQL pre-filtering)
    let fts_sql = match &filter_where {
        Some(where_clause) => format!(
            "select rowid as row_id, row_number() over (order by rank) as rank_number, -rank as score
             from fts_{doc_name}
             where vec_input match :query
               and rowid in (select id from {doc_name} where {where_clause})"
        ),
        None => format!(
            "select rowid as row_id, row_number() over (order by rank) as rank_number, -rank as score
             from fts_{doc_name}
             where vec_input match :query"
        ),
    };

    let fts_query_param = SqlParam::Text(build_fts_match_expr(&search.query.query));
    let mut fts_refs: Vec<(&str, &dyn ToSql)> = Vec::with_capacity(filter_refs.len() + 1);
    fts_refs.push((":query", &fts_query_param));
    fts_refs.extend_from_slice(&filter_refs);

    let fts_matches: Vec<(i64, i64, f64)> = {
        let mut stmt = conn.prepare_cached(&fts_sql).map_err(|e| HttpError::Internal {
            err: format!("Failed to prepare RRF FTS query for '{doc_name}': {e}"),
        })?;
        stmt.query_map(fts_refs.as_slice(), |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?, row.get::<_, f64>(2)?))
        })
        .map_err(|e| HttpError::Internal {
            err: format!("Failed to execute RRF FTS query for '{doc_name}': {e}"),
        })?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| HttpError::Internal {
            err: format!("Failed to read RRF FTS rows for '{doc_name}': {e}"),
        })?
    };

    // 3. Reciprocal Rank Fusion in Rust
    let mut fused: HashMap<i64, RrfEntry> =
        HashMap::with_capacity(vec_matches.len() + fts_matches.len());

    for vm in vec_matches {
        let entry = fused.entry(vm.row_id).or_default();
        entry.vec_rank = Some(vm.rank_number);
        entry.vec_distance = Some(vm.distance);
    }

    for (row_id, rank_number, score) in fts_matches {
        let entry = fused.entry(row_id).or_default();
        entry.fts_rank = Some(rank_number);
        entry.fts_score = Some(score);
    }

    if fused.is_empty() {
        return Ok(SearchResult { columns, rows: Vec::new() });
    }

    let weight_fts = f64::from(search.weight_fts);
    let weight_vec = f64::from(search.weight_vec);

    let mut ranked: Vec<(i64, RrfEntry, f64)> = fused
        .into_iter()
        .map(|(row_id, entry)| {
            let fts_term = entry.fts_rank.map_or(0.0, |r| 1.0 / (RRF_K + r as f64)) * weight_fts;
            let vec_term = entry.vec_rank.map_or(0.0, |r| 1.0 / (RRF_K + r as f64)) * weight_vec;
            (row_id, entry, fts_term + vec_term)
        })
        .collect();

    ranked.sort_by(|a, b| b.2.total_cmp(&a.2).then_with(|| a.0.cmp(&b.0)));

    // 4. Fetch display columns for matched row_ids in a single SQLite query
    let mut fields_select = String::new();
    for field in &non_vec_fields {
        let _ = write!(fields_select, "{doc_name}.\"{field}\", ");
    }
    let placeholders = vec!["?"; ranked.len()].join(", ");
    let fetch_sql = format!(
        "select {doc_name}.id, {fields_select}{doc_name}.vec_input from {doc_name} where {doc_name}.id in ({placeholders})"
    );

    let id_params: Vec<i64> = ranked.iter().map(|(id, _, _)| *id).collect();
    let mut row_fields_map: HashMap<i64, Vec<String>> = HashMap::with_capacity(ranked.len());
    {
        let mut stmt = conn.prepare(&fetch_sql).map_err(|e| HttpError::Internal {
            err: format!("Failed to prepare row fetch query for '{doc_name}': {e}"),
        })?;
        let mut rows = stmt
            .query(rusqlite::params_from_iter(id_params.iter()))
            .map_err(|e| HttpError::Internal {
                err: format!("Failed to execute row fetch query for '{doc_name}': {e}"),
            })?;
        while let Some(row) = rows.next().map_err(|e| HttpError::Internal {
            err: format!("Failed to read fetched row for '{doc_name}': {e}"),
        })? {
            let id: i64 = row.get(0).map_err(|e| HttpError::Internal {
                err: format!("Failed to read row id for '{doc_name}': {e}"),
            })?;
            let all_vals = process_row_to_strings(row).map_err(|e| HttpError::Internal {
                err: format!("Failed to format display columns for row {id} in '{doc_name}': {e}"),
            })?;
            row_fields_map.insert(id, all_vals.into_iter().skip(1).collect());
        }
    }

    let mut out_rows = Vec::with_capacity(ranked.len());
    for (row_id, entry, combined_rank) in ranked {
        let Some(mut vals) = row_fields_map.remove(&row_id) else {
            continue;
        };
        vals.push(entry.vec_rank.map_or_else(String::new, |r| r.to_string()));
        vals.push(entry.fts_rank.map_or_else(String::new, |r| r.to_string()));
        vals.push(format!("{combined_rank:.3}"));
        vals.push(entry.vec_distance.map_or_else(String::new, |d| format!("{d:.3}")));
        vals.push(entry.fts_score.map_or_else(String::new, |s| format!("{s:.3}")));
        out_rows.push(vals);
    }

    Ok(SearchResult { columns, rows: out_rows })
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
