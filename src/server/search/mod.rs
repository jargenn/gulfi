pub mod fusion;

use std::{
    collections::{BTreeMap, HashMap},
    fmt::Write as _,
    sync::Arc,
};

use crate::ingest::Document;
use crate::query::{Constraint, Filter, Query};
use crate::types::SearchStrategy;
use crate::vector::{ExactScanRetriever, VectorQuery, VectorRetriever};
use reqwest::Client;
use rusqlite::{Connection, ToSql, types::ValueRef};
use serde::{Deserialize, Serialize};
use tracing::{info_span, instrument};

use crate::server::{into_http::HttpError, startup::ServerState};

pub use fusion::{FtsMatch, FusedMatch, FusionParams, HybridFusion, ReciprocalRankFusion};

const DEFAULT_SEARCH_LIMIT: i64 = 1000;

#[derive(Deserialize, Debug, Clone, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SearchParams {
    #[serde(rename = "query")]
    pub search_str: String,
    pub document: String,
    pub strategy: SearchStrategy,
    pub peso_fts: f32,
    pub peso_semantic: f32,
    #[serde(rename = "k")]
    pub k_neighbors: u64,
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
    fn to_sql(&self, a: rusqlite::types::Assign<'_>) -> rusqlite::Result<()> {
        match self {
            SqlParam::Text(s) => s.to_sql(a),
            SqlParam::Int(i) => i.to_sql(a),
            SqlParam::Float(f) => f.to_sql(a),
            SqlParam::Blob(b) => b.to_sql(a),
        }
    }
}

#[instrument(name = "searching", skip(state, client, params), fields(source = tracing::field::Empty))]
pub async fn run_search(
    state: ServerState,
    client: Client,
    params: SearchParams,
) -> Result<SearchResult, HttpError> {
    let search = prepare_search(&state, &params).await?;

    let query_emb = {
        let span = info_span!("query.embedding");
        let _guard = span.enter();

        state
            .get_embeddings(&search.query.query, &client, search.strategy, &span)
            .await?
            .into_inner()
    };

    let (res, search) = state
        .with_read_db(move |conn| {
            let span = info_span!("search.query");
            let _guard = span.enter();
            let res = execute_search(conn, &search, query_emb)?;
            Ok((res, search))
        })
        .await?;

    let _ = state
        .with_db(move |conn| {
            record_search_history(conn, &search);
            Ok(())
        })
        .await;

    Ok(res)
}

async fn prepare_search(
    state: &ServerState,
    params: &SearchParams,
) -> Result<StreamSearch, HttpError> {
    let doc_name = params.document.clone();
    let document = state
        .with_read_db(move |conn| {
            crate::ingest::get_document(conn, &doc_name)
                .map_err(|e| HttpError::from_report(&e))?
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

    let mut query =
        if !structured_filters.is_empty() && !params.search_str.trim().starts_with("query:") {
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
        raw_query: params.search_str.trim().to_owned(),
        query,
        strategy: params.strategy,
        k_neighbors: params.k_neighbors,
        weight_fts: params.peso_fts,
        weight_vec: params.peso_semantic,
        limit: params.limit.filter(|&l| l > 0).map_or(DEFAULT_SEARCH_LIMIT, |l| l as i64),
    })
}

/// Builds a safe FTS5 MATCH expression from user input:
/// - Preserves explicit `"quoted phrases"` (escaping internal quotes cleanly).
/// - Tokenizes unquoted words into `"word"*` prefix terms joined by `AND` so multi-word
///   queries match non-adjacent terms without triggering FTS5 syntax errors.
// gulfi[impl search.fts.escape-and-phrases]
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

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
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
        SearchStrategy::ReciprocalRankFusion => execute_hybrid_search(
            conn,
            search,
            query_emb,
            &ExactScanRetriever::cosine(),
            &ReciprocalRankFusion::default(),
        ),
    }
}

fn execute_fts_search(conn: &Connection, search: &StreamSearch) -> Result<SearchResult, HttpError> {
    let doc_name = &search.document.name;
    let (sql, named_params) = build_fts_query(search);
    let mut stmt = conn.prepare_cached(&sql).map_err(|e| HttpError::Internal {
        err: format!("Failed to prepare FTS query for '{doc_name}': {e}"),
    })?;

    let columns: Vec<String> = stmt.column_names().map(str::to_owned).collect();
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

fn record_search_history(conn: &Connection, search: &StreamSearch) {
    let raw = search.raw_query.trim();
    if raw.is_empty() {
        return;
    }
    let _ = crate::ingest::setup_base_tables(conn);
    let _ = conn.execute(
        "INSERT INTO historial (query, strategy, doc, peso_fts, peso_semantic, neighbors, timestamp)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, CURRENT_TIMESTAMP)
         ON CONFLICT(query) DO UPDATE SET
            strategy = excluded.strategy,
            doc = excluded.doc,
            peso_fts = excluded.peso_fts,
            peso_semantic = excluded.peso_semantic,
            neighbors = excluded.neighbors,
            timestamp = CURRENT_TIMESTAMP",
        rusqlite::params![
            raw,
            search.strategy,
            search.document.name,
            search.weight_fts,
            search.weight_vec,
            search.k_neighbors as i64,
        ],
    );
}

// gulfi[impl search.fts.numeric-operators]
pub fn build_fts_query(search: &StreamSearch) -> (String, Vec<(String, SqlParam)>) {
    let doc_name = &search.document.name;
    let mut fields = String::new();
    for field in &search.document.fields {
        let _ = write!(fields, "{doc_name}.\"{}\", ", field.name);
    }

    let select_clause = format!(
        "select -fts_{doc_name}.rank as score, {fields}{doc_name}._gulfi_vec_input as input, 'fts' as match_type \
         from fts_{doc_name} \
         join {doc_name} on {doc_name}._gulfi_id = fts_{doc_name}.rowid"
    );

    let (mut conditions, mut params) =
        build_conditions(doc_name, search.query.constraints.as_ref());

    conditions.push(format!("fts_{doc_name}._gulfi_vec_input match :query"));
    params.push((":query".to_owned(), SqlParam::Text(build_fts_match_expr(&search.query.query))));
    params.push((":limit".to_owned(), SqlParam::Int(search.limit)));

    let where_clause = format!("where {}", conditions.join(" and "));
    let sql =
        format!("{select_clause} {where_clause} order by fts_{doc_name}.rank asc limit :limit");

    (sql, params)
}

/// Runs a hybrid search pipeline: SQL pre-filtered vector retrieval via `retriever`,
/// SQL pre-filtered FTS5 candidate retrieval, fusion via `fusion`, and display row hydration.
// gulfi[impl search.hybrid.rrf-prefilter]
pub fn execute_hybrid_search(
    conn: &Connection,
    search: &StreamSearch,
    query_emb: Option<Arc<Vec<f32>>>,
    retriever: &dyn VectorRetriever,
    fusion: &dyn HybridFusion,
) -> Result<SearchResult, HttpError> {
    let embedding = query_emb
        .ok_or_else(|| HttpError::Internal { err: "failed to create embedding".to_owned() })?;

    let doc_name = &search.document.name;
    let doc_fields: Vec<&str> =
        search.document.fields.iter().map(|field| field.name.as_str()).collect();

    let mut columns: Vec<String> = Vec::with_capacity(doc_fields.len() + 6);
    columns.push("score".to_owned());
    columns.extend(doc_fields.iter().map(|f| (*f).to_owned()));
    columns.extend([
        "input".to_owned(),
        "vec_rank".to_owned(),
        "fts_rank".to_owned(),
        "vec_distance".to_owned(),
        "fts_score".to_owned(),
    ]);

    let (conditions, filter_params) = build_conditions(doc_name, search.query.constraints.as_ref());
    let filter_where = if conditions.is_empty() { None } else { Some(conditions.join(" and ")) };
    let filter_refs: Vec<(&str, &dyn ToSql)> =
        filter_params.iter().map(|(k, v)| (k.as_str(), v as &dyn ToSql)).collect();

    // 1. Vector top-k candidates (with SQL pre-filtering)
    let vec_matches = retriever
        .search(
            conn,
            &VectorQuery {
                doc_name,
                embedding: &embedding,
                k: search.k_neighbors as usize,
                filter_where: filter_where.as_deref(),
                filter_params: filter_refs.as_slice(),
            },
        )
        .map_err(|e| HttpError::Internal { err: format!("Vector search error: {e}") })?;

    // 2. FTS5 candidates (with the same SQL pre-filtering)
    let fts_matches = fetch_fts_candidates(
        conn,
        doc_name,
        &search.query.query,
        filter_where.as_deref(),
        filter_refs.as_slice(),
    )?;

    // 3. Fuse vector and FTS rankings
    let limit = usize::try_from(search.limit).unwrap_or(0);
    let ranked = fusion.fuse(
        &fts_matches,
        &vec_matches,
        FusionParams {
            weight_fts: f64::from(search.weight_fts),
            weight_vec: f64::from(search.weight_vec),
            limit,
        },
    );

    if ranked.is_empty() {
        return Ok(SearchResult { columns, rows: Vec::new() });
    }

    // 4. Fetch display columns for matched row_ids in a single SQLite query
    let out_rows = hydrate_hybrid_rows(conn, doc_name, &doc_fields, ranked)?;

    Ok(SearchResult { columns, rows: out_rows })
}

fn fetch_fts_candidates(
    conn: &Connection,
    doc_name: &str,
    raw_query: &str,
    filter_where: Option<&str>,
    filter_refs: &[(&str, &dyn ToSql)],
) -> Result<Vec<FtsMatch>, HttpError> {
    let fts_sql = match filter_where {
        Some(where_clause) => format!(
            "select rowid as row_id, row_number() over (order by rank) as rank_number, -rank as score
             from fts_{doc_name}
             where _gulfi_vec_input match :query
               and rowid in (select _gulfi_id from {doc_name} where {where_clause})"
        ),
        None => format!(
            "select rowid as row_id, row_number() over (order by rank) as rank_number, -rank as score
             from fts_{doc_name}
             where _gulfi_vec_input match :query"
        ),
    };

    let fts_query_param = SqlParam::Text(build_fts_match_expr(raw_query));
    let mut fts_refs: Vec<(&str, &dyn ToSql)> = Vec::with_capacity(filter_refs.len() + 1);
    fts_refs.push((":query", &fts_query_param));
    fts_refs.extend_from_slice(filter_refs);

    let mut stmt = conn.prepare_cached(&fts_sql).map_err(|e| HttpError::Internal {
        err: format!("Failed to prepare hybrid FTS query for '{doc_name}': {e}"),
    })?;
    stmt.query_map(fts_refs.as_slice(), |row| {
        Ok(FtsMatch { row_id: row.get(0)?, rank_number: row.get(1)?, score: row.get(2)? })
    })
    .map_err(|e| HttpError::Internal {
        err: format!("Failed to execute hybrid FTS query for '{doc_name}': {e}"),
    })?
    .collect::<Result<Vec<_>, _>>()
    .map_err(|e| HttpError::Internal {
        err: format!("Failed to read hybrid FTS rows for '{doc_name}': {e}"),
    })
}

fn hydrate_hybrid_rows(
    conn: &Connection,
    doc_name: &str,
    doc_fields: &[&str],
    ranked: Vec<FusedMatch>,
) -> Result<Vec<Vec<String>>, HttpError> {
    let mut fields_select = String::new();
    for field in doc_fields {
        let _ = write!(fields_select, "{doc_name}.\"{field}\", ");
    }
    let placeholders = vec!["?"; ranked.len()].join(", ");
    let fetch_sql = format!(
        "select {doc_name}._gulfi_id, {fields_select}{doc_name}._gulfi_vec_input from {doc_name} where {doc_name}._gulfi_id in ({placeholders})"
    );

    let id_params: Vec<i64> = ranked.iter().map(|hit| hit.row_id).collect();
    let mut row_fields_map: HashMap<i64, Vec<String>> = HashMap::with_capacity(ranked.len());
    {
        let mut stmt = conn.prepare(&fetch_sql).map_err(|e| HttpError::Internal {
            err: format!("Failed to prepare row fetch query for '{doc_name}': {e}"),
        })?;
        let mut rows = stmt.query(rusqlite::params_from_iter(id_params.iter())).map_err(|e| {
            HttpError::Internal {
                err: format!("Failed to execute row fetch query for '{doc_name}': {e}"),
            }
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
    for hit in ranked {
        let Some(field_vals) = row_fields_map.remove(&hit.row_id) else {
            continue;
        };
        let mut vals = Vec::with_capacity(field_vals.len() + 5);
        vals.push(format!("{:.3}", hit.score));
        vals.extend(field_vals);
        vals.push(hit.vec_rank.map_or_else(String::new, |r| r.to_string()));
        vals.push(hit.fts_rank.map_or_else(String::new, |r| r.to_string()));
        vals.push(hit.vec_distance.map_or_else(String::new, |d| format!("{d:.3}")));
        vals.push(hit.fts_score.map_or_else(String::new, |s| format!("{s:.3}")));
        out_rows.push(vals);
    }

    Ok(out_rows)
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

fn range_condition(
    qualified_col: &str,
    op: &str,
    param_name: &str,
    raw_value: &str,
) -> (String, SqlParam) {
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

pub fn validate_and_canonicalize_constraints(
    document: &Document,
    query: &mut Query,
) -> Result<(), HttpError> {
    let valid_fields: Vec<String> =
        document.fields.iter().map(|field| field.name.clone()).collect();

    let Some(constraints) = query.constraints.take() else {
        return Ok(());
    };

    let mut invalid_fields = Vec::new();
    let mut canonical: BTreeMap<String, Vec<Constraint>> = BTreeMap::new();

    for (raw_field, values) in constraints {
        if let Some(matched) = valid_fields.iter().find(|f| f.eq_ignore_ascii_case(&raw_field)) {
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
    pub raw_query: String,
    pub query: Query,
    pub strategy: SearchStrategy,
    pub k_neighbors: u64,
    pub weight_fts: f32,
    pub weight_vec: f32,
    pub limit: i64,
}
