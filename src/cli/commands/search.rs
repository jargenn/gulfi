use std::io::Write;
use std::path::Path;
use std::sync::Arc;

use eyre::eyre;

use crate::cli::{CliError, SearchOutputFormat};
use crate::embeddings::EmbeddingClient;
use crate::ingest::{Document, get_document, list_documents, open_connection};
use crate::query::Query;
use crate::server::configuration::EmbeddingProviderSettings;
use crate::server::search::{
    SearchResult, StreamSearch, execute_search, validate_and_canonicalize_constraints,
};
use crate::types::SearchStrategy;

#[derive(Debug, Clone)]
pub struct SearchCliOptions {
    pub query: String,
    pub doc: Option<String>,
    pub strategy: SearchStrategy,
    pub filters: Vec<String>,
    pub limit: Option<u64>,
    pub format: SearchOutputFormat,
    pub cols: Vec<String>,
    pub k_neighbors: u64,
    pub weight_fts: f32,
    pub weight_semantic: f32,
}

pub fn handle<P: AsRef<Path>>(
    db_path: P,
    options: &SearchCliOptions,
    embedding_settings: &EmbeddingProviderSettings,
) -> Result<(), CliError> {
    let result = run_search_cli(db_path, options, embedding_settings)?;
    let formatted = format_results(&result, options.format, &options.cols)?;
    let mut stdout = std::io::stdout().lock();
    stdout.write_all(formatted.as_bytes()).map_err(|e| CliError::Other(eyre!("{e}")))?;
    if !formatted.is_empty() && !formatted.ends_with('\n') {
        stdout.write_all(b"\n").map_err(|e| CliError::Other(eyre!("{e}")))?;
    }
    Ok(())
}

pub fn run_search_cli<P: AsRef<Path>>(
    db_path: P,
    options: &SearchCliOptions,
    embedding_settings: &EmbeddingProviderSettings,
) -> Result<SearchResult, CliError> {
    let conn = open_connection(db_path)?;
    let document = resolve_document(&conn, options.doc.as_deref())?;

    let mut parsed = Query::parse(&format!("query: {}", options.query))
        .map_err(|e| CliError::Other(eyre!("Invalid query: {e}")))?;
    parsed
        .merge_constraint_exprs(&options.filters)
        .map_err(|e| CliError::Other(eyre!("Invalid filter: {e}")))?;

    validate_and_canonicalize_constraints(&document, &mut parsed)
        .map_err(|e| CliError::Other(eyre!("{e}")))?;

    let query_emb = if options.strategy.requires_embedding() {
        let client = EmbeddingClient::from_settings(embedding_settings);
        let http_client = reqwest::blocking::Client::new();
        let base_delay_ms = embedding_settings.base_delay_secs.saturating_mul(1000);
        let vec = client
            .embed_one(&parsed.query, &http_client, base_delay_ms)
            .map_err(|e| CliError::Other(eyre!("Failed to generate query embedding: {e:#}")))?;
        Some(Arc::new(vec))
    } else {
        None
    };

    let limit = match options.limit {
        Some(n) => i64::try_from(n).unwrap_or(i64::MAX),
        None => -1,
    };

    let stream_search = StreamSearch {
        document,
        raw_query: options.query.trim().to_owned(),
        query: parsed,
        strategy: options.strategy,
        k_neighbors: options.k_neighbors,
        weight_fts: options.weight_fts,
        weight_vec: options.weight_semantic,
        limit,
    };

    execute_search(&conn, &stream_search, query_emb).map_err(|e| CliError::Other(eyre!("{e}")))
}

fn resolve_document(
    conn: &rusqlite::Connection,
    doc_name: Option<&str>,
) -> Result<Document, CliError> {
    if let Some(name) = doc_name {
        return get_document(conn, name)?.ok_or_else(|| {
            CliError::Other(eyre!("No document named '{name}' exists in the database catalog."))
        });
    }

    let docs = list_documents(conn)?;
    match docs.as_slice() {
        [] => Err(CliError::Other(eyre!(
            "No documents exist in the database yet. Run `gulfi ingest <PATH>` first."
        ))),
        [only] => get_document(conn, &only.name)?.ok_or_else(|| {
            CliError::Other(eyre!(
                "No document named '{}' exists in the database catalog.",
                only.name
            ))
        }),
        many => {
            let names: Vec<&str> = many.iter().map(|d| d.name.as_str()).collect();
            Err(CliError::Other(eyre!(
                "Multiple documents exist in the database ({}). Specify one with --doc <NAME>.",
                names.join(", ")
            )))
        }
    }
}

pub fn format_results(
    result: &SearchResult,
    format: SearchOutputFormat,
    requested_cols: &[String],
) -> Result<String, CliError> {
    let indices = select_column_indices(&result.columns, requested_cols)?;
    let headers: Vec<&str> = indices.iter().map(|&i| result.columns[i].as_str()).collect();
    let rows: Vec<Vec<&str>> = result
        .rows
        .iter()
        .map(|row| indices.iter().map(|&i| row.get(i).map_or("", String::as_str)).collect())
        .collect();

    match format {
        SearchOutputFormat::Json => format_json(&headers, &rows),
        SearchOutputFormat::Jsonl => format_jsonl(&headers, &rows),
    }
}

fn select_column_indices(
    available: &[String],
    requested: &[String],
) -> Result<Vec<usize>, CliError> {
    if requested.is_empty() {
        return Ok(available
            .iter()
            .enumerate()
            .filter(|(_, name)| !matches!(name.as_str(), "input" | "match_type"))
            .map(|(i, _)| i)
            .collect());
    }

    let mut indices = Vec::with_capacity(requested.len());
    let mut missing = Vec::new();
    for raw in requested {
        let trimmed = raw.trim();
        if let Some(idx) = available.iter().position(|c| c.eq_ignore_ascii_case(trimmed)) {
            if !indices.contains(&idx) {
                indices.push(idx);
            }
        } else {
            missing.push(trimmed);
        }
    }

    if !missing.is_empty() {
        return Err(CliError::Other(eyre!(
            "Requested column(s) {missing:?} not found in search results. Available columns: {available:?}"
        )));
    }

    Ok(indices)
}

fn row_to_json_value(headers: &[&str], row: &[&str]) -> serde_json::Value {
    let mut obj = serde_json::Map::with_capacity(headers.len());
    for (&header, &val) in headers.iter().zip(row.iter()) {
        obj.insert(header.to_owned(), serde_json::Value::String(val.to_owned()));
    }
    serde_json::Value::Object(obj)
}

fn format_json(headers: &[&str], rows: &[Vec<&str>]) -> Result<String, CliError> {
    let items: Vec<serde_json::Value> =
        rows.iter().map(|row| row_to_json_value(headers, row)).collect();
    let mut out = serde_json::to_string_pretty(&items)?;
    out.push('\n');
    Ok(out)
}

fn format_jsonl(headers: &[&str], rows: &[Vec<&str>]) -> Result<String, CliError> {
    let mut out = String::new();
    for row in rows {
        let line = serde_json::to_string(&row_to_json_value(headers, row))?;
        out.push_str(&line);
        out.push('\n');
    }
    Ok(out)
}
