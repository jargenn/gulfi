use std::path::Path;

use axum::{
    Json,
    extract::{Multipart, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use tracing::instrument;

use crate::ingest::{
    DEFAULT_PROFILE_SAMPLE_ROWS, Filetype, IngestOptions, IngestReport, IngestSource,
    IngestStrategy, NamedBytes, ResolvedInput, SchemaProfile, inspect_inputs, sanitize_identifier,
};
use crate::server::{into_http::HttpError, startup::ServerState};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IngestPreview {
    pub suggested_name: String,
    pub files: usize,
    pub profile: SchemaProfile,
}

/// `POST /api/ingest/preview`
///
/// Accepts `multipart/form-data` with one or more `file` parts (`.csv`, `.tsv`, `.json`,
/// `.jsonl`, `.ndjson`) and returns inferred column metadata, sample values, and suggested
/// `embed` / `unique` columns without modifying the database.
#[instrument(name = "ingest.preview", skip(multipart))]
pub async fn preview_ingest(multipart: Multipart) -> Result<Json<IngestPreview>, HttpError> {
    let (files, options) = parse_ingest_multipart(multipart).await?;

    if files.is_empty() {
        return Err(HttpError::invalid_input(
            "At least one 'file' part (.csv, .tsv, .json, .jsonl, or .ndjson) is required",
        ));
    }

    let raw_stem = options.name.unwrap_or_else(|| {
        Path::new(&files[0].name)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("document")
            .to_owned()
    });
    let sanitized = sanitize_identifier(&raw_stem);
    let suggested_name = if sanitized.is_empty() { "document".to_owned() } else { sanitized };

    let file_count = files.len();
    let inputs: Vec<ResolvedInput> = files.into_iter().map(ResolvedInput::Bytes).collect();

    let profile = tokio::task::spawn_blocking(move || {
        inspect_inputs(&inputs, DEFAULT_PROFILE_SAMPLE_ROWS)
    })
    .await
    .map_err(|e| HttpError::Internal { err: format!("Preview task failed: {e}") })?
    .map_err(|e| HttpError::invalid_input(e.to_string()))?;

    Ok(Json(IngestPreview { suggested_name, files: file_count, profile }))
}

/// `POST /api/ingest`
///
/// Accepts `multipart/form-data` with:
/// - `file`: one or more `.csv` / `.tsv` / `.json` / `.jsonl` / `.ndjson` files
/// - `embed_cols`: required column names to embed (comma-separated or repeated)
/// - `name`: optional document name override
/// - `unique_cols`: optional unique column names (comma-separated or repeated)
/// - `force`: optional boolean (`true` / `1`) to drop and recreate existing tables
/// - `strategy`: optional indexing strategy (`none` | `fts` | `vector` | `all`, default `fts`)
/// - `chunk_size`: optional batch size for embedding requests (default `512`)
/// - `concurrency`: optional max concurrent OpenAI requests (default `4`)
/// - `base_delay_ms`: optional exponential backoff base delay in ms (default `2000`)
#[instrument(name = "ingest.upload", skip(app, multipart))]
pub async fn ingest_document(
    State(app): State<ServerState>,
    multipart: Multipart,
) -> Result<(StatusCode, Json<IngestReport>), HttpError> {
    let (mut files, options) = parse_ingest_multipart(multipart).await?;

    if files.is_empty() {
        return Err(HttpError::invalid_input(
            "At least one 'file' part (.csv, .tsv, .json, .jsonl, or .ndjson) is required",
        ));
    }

    if options.embed_cols.is_empty() {
        return Err(HttpError::invalid_input(
            "At least one column must be specified in 'embed_cols'",
        ));
    }

    let source = if files.len() == 1 {
        IngestSource::Bytes(files.remove(0))
    } else {
        IngestSource::Batch(files)
    };

    let client = matches!(options.strategy, IngestStrategy::Vector | IngestStrategy::All)
        .then(|| app.embeddings_provider.clone());

    let report = app
        .with_db(move |conn| {
            crate::ingest::ingest(conn, source, &options, client.as_ref(), None)
                .map_err(|e| HttpError::invalid_input(e.to_string()))
        })
        .await?;

    Ok((StatusCode::CREATED, Json(report)))
}

async fn parse_ingest_multipart(
    mut multipart: Multipart,
) -> Result<(Vec<NamedBytes>, IngestOptions), HttpError> {
    let mut files: Vec<NamedBytes> = Vec::new();
    let mut options = IngestOptions::default();

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| HttpError::invalid_input(format!("Failed to read multipart field: {e}")))?
    {
        let field_name = field.name().unwrap_or("").to_owned();

        match field_name.as_str() {
            "file" | "files" => {
                let filename = field
                    .file_name()
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("upload_{}.csv", files.len() + 1));
                let content_type = field.content_type().map(str::to_owned);

                let filetype = detect_filetype(&filename, content_type.as_deref())
                    .map_err(HttpError::invalid_input)?;

                let data = field
                    .bytes()
                    .await
                    .map_err(|e| HttpError::invalid_input(format!("Failed to read file bytes: {e}")))?
                    .to_vec();

                files.push(NamedBytes {
                    name: filename,
                    filetype,
                    data,
                });
            }
            "embed_cols" => {
                let text = read_text_field(field).await?;
                options.embed_cols.extend(split_csv_list(&text));
            }
            "unique_cols" => {
                let text = read_text_field(field).await?;
                options.unique_cols.extend(split_csv_list(&text));
            }
            "name" => {
                let text = read_text_field(field).await?;
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    options.name = Some(trimmed.to_owned());
                }
            }
            "force" => {
                let text = read_text_field(field).await?;
                options.force = parse_bool(&text)?;
            }
            "strategy" => {
                let text = read_text_field(field).await?;
                options.strategy = parse_strategy(&text)?;
            }
            "chunk_size" => {
                let text = read_text_field(field).await?;
                options.chunk_size = text.trim().parse().map_err(|_| {
                    HttpError::invalid_input(format!("Invalid chunk_size: '{text}'"))
                })?;
            }
            "concurrency" => {
                let text = read_text_field(field).await?;
                options.concurrency = text.trim().parse().map_err(|_| {
                    HttpError::invalid_input(format!("Invalid concurrency: '{text}'"))
                })?;
            }
            "base_delay_ms" => {
                let text = read_text_field(field).await?;
                options.base_delay_ms = text.trim().parse().map_err(|_| {
                    HttpError::invalid_input(format!("Invalid base_delay_ms: '{text}'"))
                })?;
            }
            _ => {}
        }
    }

    Ok((files, options))
}

async fn read_text_field(field: axum::extract::multipart::Field<'_>) -> Result<String, HttpError> {
    field
        .text()
        .await
        .map_err(|e| HttpError::invalid_input(format!("Invalid UTF-8 form field: {e}")))
}

fn split_csv_list(raw: &str) -> impl Iterator<Item = String> + '_ {
    raw.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn parse_bool(raw: &str) -> Result<bool, HttpError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" => Ok(true),
        "false" | "0" | "no" | "" => Ok(false),
        other => Err(HttpError::invalid_input(format!(
            "Invalid boolean for 'force': '{other}'"
        ))),
    }
}

fn parse_strategy(raw: &str) -> Result<IngestStrategy, HttpError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "none" => Ok(IngestStrategy::None),
        "fts" => Ok(IngestStrategy::Fts),
        "vector" => Ok(IngestStrategy::Vector),
        "all" => Ok(IngestStrategy::All),
        other => Err(HttpError::invalid_input(format!(
            "Invalid strategy '{other}' (expected none, fts, vector, or all)"
        ))),
    }
}

fn detect_filetype(filename: &str, content_type: Option<&str>) -> Result<Filetype, String> {
    if let Ok(ft) = Filetype::from_path(Path::new(filename)) {
        return Ok(ft);
    }

    if let Some(ct) = content_type {
        let mime = ct.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
        match mime.as_str() {
            "text/csv" | "application/csv" | "text/tab-separated-values" => {
                return Ok(Filetype::Csv);
            }
            "application/json" | "text/json" => return Ok(Filetype::Json),
            "application/x-ndjson" | "application/jsonl" | "application/ndjson" => {
                return Ok(Filetype::Jsonl);
            }
            _ => {}
        }
    }

    Err(format!(
        "Could not determine file type for '{filename}' (expected .csv or .json)"
    ))
}
