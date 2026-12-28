use std::collections::BTreeSet;
use std::convert::Infallible;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use axum::{
    Json,
    body::Body,
    extract::{Multipart, State},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use futures_core::Stream;
use serde::{Deserialize, Serialize};
use tracing::{error, info, instrument, warn};

use crate::ingest::{
    ColumnProfile, DEFAULT_PROFILE_SAMPLE_ROWS, Filetype, IngestEvent, IngestOptions, IngestReport,
    IngestSource, IngestStrategy, NamedBytes, ResolvedInput, SchemaProfile, inspect_inputs,
    sanitize_identifier,
};
use crate::server::{into_http::HttpError, startup::ServerState};
use crate::types::embedding_events::EmbeddingEventKind;

/// Multipart form payload accepted by `/api/ingest`, `/api/ingest/stream`, and `/api/ingest/preview`.
#[derive(Debug, utoipa::ToSchema)]
#[allow(dead_code)]
pub struct IngestMultipartForm {
    /// One or more `.csv`, `.tsv`, `.json`, `.jsonl`, or `.ndjson` files.
    #[schema(value_type = Vec<String>, format = Binary)]
    pub file: Vec<Vec<u8>>,
    /// Required for `/api/ingest` and `/api/ingest/stream`: comma-separated or repeated column names to index for FTS and vector search.
    pub search_fields: Option<String>,
    /// Optional dataset name override.
    pub name: Option<String>,
    /// Optional comma-separated or repeated UNIQUE column names.
    pub unique_cols: Option<String>,
    /// Drop and recreate existing tables before ingesting (`true` / `1`).
    pub force: Option<bool>,
    /// Indexing strategy: `none`, `fts` (default), `vector`, or `all`.
    pub strategy: Option<String>,
    /// Embedding batch size (default `512`).
    pub chunk_size: Option<usize>,
    /// Maximum concurrent embedding requests (default `4`).
    pub concurrency: Option<usize>,
    /// Exponential backoff base delay in milliseconds (default `2000`).
    pub base_delay_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct FileSchemaPreview {
    pub filename: String,
    pub filetype: Filetype,
    pub sampled_rows: usize,
    pub columns: Vec<ColumnProfile>,
}

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct IngestPreview {
    pub suggested_name: String,
    pub files: usize,
    pub profile: SchemaProfile,
    pub file_profiles: Vec<FileSchemaPreview>,
    pub schemas_differ: bool,
}

/// `POST /api/ingest/preview`
///
/// Accepts `multipart/form-data` with one or more `file` parts (`.csv`, `.tsv`, `.json`,
/// `.jsonl`, `.ndjson`) and returns inferred column metadata, sample values, and suggested
/// `embed` / `unique` columns without modifying the database.
#[utoipa::path(
    post,
    path = "/api/ingest/preview",
    tag = "ingest",
    request_body(content = IngestMultipartForm, content_type = "multipart/form-data"),
    security(("cookie_auth" = []), ("bearer_auth" = [])),
    responses(
        (status = 200, description = "Inferred schema preview", body = IngestPreview),
        (status = 400, description = "Invalid multipart input", body = crate::server::into_http::ApiErrorResponse),
        (status = 401, description = "Authentication required", body = crate::server::into_http::ApiErrorResponse),
        (status = 429, description = "Rate limit exceeded", body = crate::server::into_http::ApiErrorResponse)
    )
)]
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

    let (profile, file_profiles, schemas_differ) = tokio::task::spawn_blocking(move || {
        let merged = inspect_inputs(&inputs, DEFAULT_PROFILE_SAMPLE_ROWS)?;

        let mut per_file = Vec::with_capacity(inputs.len());
        let mut first_cols: Option<BTreeSet<String>> = None;
        let mut differ = false;

        for input in &inputs {
            let single = inspect_inputs(std::slice::from_ref(input), DEFAULT_PROFILE_SAMPLE_ROWS)?;
            let col_set: BTreeSet<String> = single.columns.iter().map(|c| c.name.clone()).collect();
            match &first_cols {
                None => first_cols = Some(col_set),
                Some(first) if first != &col_set => differ = true,
                _ => {}
            }

            let (filename, filetype) = match input {
                ResolvedInput::Bytes(b) => (b.name.clone(), b.filetype),
                ResolvedInput::File { path, filetype } => (path.display().to_string(), *filetype),
            };
            per_file.push(FileSchemaPreview {
                filename,
                filetype,
                sampled_rows: single.sampled_rows,
                columns: single.columns,
            });
        }

        eyre::Ok((merged, per_file, differ))
    })
    .await
    .map_err(|e| HttpError::Internal { err: format!("Preview task failed: {e}") })?
    .map_err(|e| HttpError::from_ingest_report(&e))?;

    Ok(Json(IngestPreview {
        suggested_name,
        files: file_count,
        profile,
        file_profiles,
        schemas_differ,
    }))
}

/// `POST /api/ingest`
///
/// Accepts `multipart/form-data` with:
/// - `file`: one or more `.csv` / `.tsv` / `.json` / `.jsonl` / `.ndjson` files
/// - `search_fields`: required column names to index for FTS and vector search (comma-separated or repeated; alias `embed_cols`)
/// - `name`: optional document name override
/// - `unique_cols`: optional unique column names (comma-separated or repeated)
/// - `force`: optional boolean (`true` / `1`) to drop and recreate existing tables
/// - `strategy`: optional indexing strategy (`none` | `fts` | `vector` | `all`, default `fts`)
/// - `chunk_size`: optional batch size for embedding requests (default `512`)
/// - `concurrency`: optional max concurrent `OpenAI` requests (default `4`)
/// - `base_delay_ms`: optional exponential backoff base delay in ms (default `2000`)
#[utoipa::path(
    post,
    path = "/api/ingest",
    tag = "ingest",
    request_body(content = IngestMultipartForm, content_type = "multipart/form-data"),
    security(("cookie_auth" = []), ("bearer_auth" = [])),
    responses(
        (status = 201, description = "Dataset ingested", body = IngestReport),
        (status = 400, description = "Invalid multipart input", body = crate::server::into_http::ApiErrorResponse),
        (status = 401, description = "Authentication required", body = crate::server::into_http::ApiErrorResponse),
        (status = 429, description = "Rate limit exceeded", body = crate::server::into_http::ApiErrorResponse),
        (status = 503, description = "Ingest concurrency limit reached", body = crate::server::into_http::ApiErrorResponse)
    )
)]
#[instrument(name = "ingest.upload", skip(app, multipart))]
// gulfi[impl api.ingest.multipart-roundtrip]
// gulfi[impl deploy.hardening.ingest-concurrency]
pub async fn ingest_document(
    State(app): State<ServerState>,
    multipart: Multipart,
) -> Result<(StatusCode, Json<IngestReport>), HttpError> {
    let _permit = Arc::clone(&app.ingest_semaphore).try_acquire_owned().map_err(|_| {
        HttpError::service_unavailable(
            "An ingest job is already in progress. Please try again shortly.",
        )
    })?;

    let (mut files, options) = parse_ingest_multipart(multipart).await?;

    if files.is_empty() {
        return Err(HttpError::invalid_input(
            "At least one 'file' part (.csv, .tsv, .json, .jsonl, or .ndjson) is required",
        ));
    }

    if options.embed_cols.is_empty() {
        return Err(HttpError::invalid_input(
            "At least one column must be specified in 'search_fields'",
        ));
    }

    let source = if files.len() == 1 {
        IngestSource::Bytes(files.remove(0))
    } else {
        IngestSource::Batch(files)
    };

    let client = matches!(options.strategy, IngestStrategy::Vector | IngestStrategy::All)
        .then(|| app.embedding_client());

    let report = app
        .with_db(move |conn| {
            crate::ingest::ingest(conn, source, &options, client.as_ref(), None)
                .map_err(|e| HttpError::from_ingest_report(&e))
        })
        .await?;

    Ok((StatusCode::CREATED, Json(report)))
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum IngestStreamEvent {
    FileProcessed {
        name: String,
        rows: usize,
        elapsed_ms: u128,
    },
    FtsStarted {
        doc_name: String,
    },
    FtsCompleted {
        doc_name: String,
        rows: usize,
        elapsed_ms: u128,
    },
    VecStarted {
        doc_name: String,
        total_rows: usize,
        chunks: usize,
        chunk_size: usize,
    },
    VecChunkCompleted {
        chunk_id: usize,
        elapsed_ms: u128,
    },
    VecRateLimit {
        chunk_id: usize,
        attempt: usize,
        max_attempts: usize,
    },
    VecChunkError {
        chunk_id: usize,
        message: String,
    },
    Done {
        report: IngestReport,
    },
    Error {
        code: String,
        err: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        params: Option<serde_json::Value>,
    },
}

struct NdjsonStream(tokio::sync::mpsc::UnboundedReceiver<Result<String, Infallible>>);

impl Stream for NdjsonStream {
    type Item = Result<String, Infallible>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.0.poll_recv(cx)
    }
}

fn send_ndjson(
    tx: &tokio::sync::mpsc::UnboundedSender<Result<String, Infallible>>,
    event: &IngestStreamEvent,
) {
    if let Ok(mut line) = serde_json::to_string(event) {
        line.push('\n');
        let _ = tx.send(Ok(line));
    }
}

/// `POST /api/ingest/stream`
///
/// Same multipart input as `POST /api/ingest`, but streams newline-delimited JSON
/// (`application/x-ndjson`) progress events as files, FTS indexing, and embedding chunks
/// complete, ending with a `done` (carrying `IngestReport`) or `error` event.
#[utoipa::path(
    post,
    path = "/api/ingest/stream",
    tag = "ingest",
    request_body(content = IngestMultipartForm, content_type = "multipart/form-data"),
    security(("cookie_auth" = []), ("bearer_auth" = [])),
    responses(
        (status = 200, description = "Newline-delimited JSON progress stream", content_type = "application/x-ndjson", body = String),
        (status = 400, description = "Invalid multipart input", body = crate::server::into_http::ApiErrorResponse),
        (status = 401, description = "Authentication required", body = crate::server::into_http::ApiErrorResponse),
        (status = 429, description = "Rate limit exceeded", body = crate::server::into_http::ApiErrorResponse),
        (status = 503, description = "Ingest concurrency limit reached", body = crate::server::into_http::ApiErrorResponse)
    )
)]
#[instrument(name = "ingest.upload_stream", skip(app, multipart))]
// gulfi[impl api.ingest.stream-progress]
// gulfi[impl api.ingest.partial-embed-resilience]
// gulfi[impl deploy.hardening.ingest-concurrency]
pub async fn ingest_document_stream(
    State(app): State<ServerState>,
    multipart: Multipart,
) -> Result<Response, HttpError> {
    let permit = Arc::clone(&app.ingest_semaphore).try_acquire_owned().map_err(|_| {
        HttpError::service_unavailable(
            "An ingest job is already in progress. Please try again shortly.",
        )
    })?;

    let (mut files, options) = parse_ingest_multipart(multipart).await?;

    if files.is_empty() {
        return Err(HttpError::invalid_input(
            "At least one 'file' part (.csv, .tsv, .json, .jsonl, or .ndjson) is required",
        ));
    }

    if options.embed_cols.is_empty() {
        return Err(HttpError::invalid_input(
            "At least one column must be specified in 'search_fields'",
        ));
    }

    let source = if files.len() == 1 {
        IngestSource::Bytes(files.remove(0))
    } else {
        IngestSource::Batch(files)
    };

    let client = matches!(options.strategy, IngestStrategy::Vector | IngestStrategy::All)
        .then(|| app.embedding_client());

    let (ndjson_tx, ndjson_rx) = tokio::sync::mpsc::unbounded_channel();
    let (event_tx, event_rx) = std::sync::mpsc::channel::<IngestEvent>();

    let forward_tx = ndjson_tx.clone();
    let forwarder = std::thread::spawn(move || {
        while let Ok(evt) = event_rx.recv() {
            let mapped = match evt {
                IngestEvent::FileProcessed { name, rows, elapsed_ms } => {
                    info!(file = %name, rows, elapsed_ms, "Ingested file");
                    Some(IngestStreamEvent::FileProcessed { name, rows, elapsed_ms })
                }
                IngestEvent::FtsStarted { doc_name } => {
                    info!(doc = %doc_name, "Starting FTS indexing");
                    Some(IngestStreamEvent::FtsStarted { doc_name })
                }
                IngestEvent::FtsCompleted { doc_name, rows, elapsed_ms } => {
                    info!(doc = %doc_name, rows, elapsed_ms, "Completed FTS indexing");
                    Some(IngestStreamEvent::FtsCompleted { doc_name, rows, elapsed_ms })
                }
                IngestEvent::VecStarted { doc_name, total_rows, chunks, chunk_size } => {
                    Some(IngestStreamEvent::VecStarted { doc_name, total_rows, chunks, chunk_size })
                }
                IngestEvent::Embedding(emb) => match emb.kind {
                    EmbeddingEventKind::Complete { total_elapsed_ms } => {
                        Some(IngestStreamEvent::VecChunkCompleted {
                            chunk_id: emb.proc_id,
                            elapsed_ms: total_elapsed_ms,
                        })
                    }
                    EmbeddingEventKind::RateLimit { attempt, max_attempts } => {
                        warn!(
                            chunk_id = emb.proc_id,
                            attempt, max_attempts, "Embedding provider rate limit hit"
                        );
                        Some(IngestStreamEvent::VecRateLimit {
                            chunk_id: emb.proc_id,
                            attempt,
                            max_attempts,
                        })
                    }
                    EmbeddingEventKind::Error { message } => {
                        error!(chunk_id = emb.proc_id, error = %message, "Embedding chunk error");
                        Some(IngestStreamEvent::VecChunkError { chunk_id: emb.proc_id, message })
                    }
                    EmbeddingEventKind::MaxRetriesExceeded => {
                        error!(chunk_id = emb.proc_id, "Embedding chunk exceeded max retries");
                        Some(IngestStreamEvent::VecChunkError {
                            chunk_id: emb.proc_id,
                            message: "Embedding generation failed: max retries exceeded".to_owned(),
                        })
                    }
                    _ => None,
                },
            };
            if let Some(payload) = mapped {
                send_ndjson(&forward_tx, &payload);
            }
        }
    });

    tokio::spawn(async move {
        let _permit = permit;
        let result = app
            .with_db(move |conn| {
                crate::ingest::ingest(conn, source, &options, client.as_ref(), Some(&event_tx))
                    .map_err(|e| HttpError::from_ingest_report(&e))
            })
            .await;

        let _ = tokio::task::spawn_blocking(move || {
            let _ = forwarder.join();
        })
        .await;

        match result {
            Ok(report) => {
                info!(
                    doc = %report.document.name,
                    files = report.files_processed,
                    rows = report.rows_inserted,
                    elapsed_ms = report.elapsed_ms,
                    "Ingest stream completed"
                );
                send_ndjson(&ndjson_tx, &IngestStreamEvent::Done { report });
            }
            Err(err) => {
                error!(code = err.code(), err = %err, "Ingest stream failed");
                send_ndjson(
                    &ndjson_tx,
                    &IngestStreamEvent::Error {
                        code: err.code().to_owned(),
                        err: err.client_message(),
                        params: err.error_params(),
                    },
                );
            }
        }
    });

    let response = (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/x-ndjson"), (header::CACHE_CONTROL, "no-cache")],
        Body::from_stream(NdjsonStream(ndjson_rx)),
    )
        .into_response();

    Ok(response)
}

// gulfi[impl api.ingest.reject-missing-inputs]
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
                    .map_or_else(|| format!("upload_{}.csv", files.len() + 1), str::to_owned);
                let content_type = field.content_type().map(str::to_owned);

                let filetype = detect_filetype(&filename, content_type.as_deref())
                    .map_err(HttpError::invalid_input)?;

                let data = field
                    .bytes()
                    .await
                    .map_err(|e| {
                        HttpError::invalid_input(format!("Failed to read file bytes: {e}"))
                    })?
                    .to_vec();

                files.push(NamedBytes { name: filename, filetype, data });
            }
            "search_fields" | "embed_cols" => {
                let text = read_text_field(field).await?;
                options.embed_cols.extend(split_csv_list(&text));
            }
            "unique_cols" => {
                let text = read_text_field(field).await?;
                options.unique_cols.extend(split_csv_list(&text));
            }
            "include_cols" => {
                let text = read_text_field(field).await?;
                options.include_cols.extend(split_csv_list(&text));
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
    raw.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned)
}

fn parse_bool(raw: &str) -> Result<bool, HttpError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" => Ok(true),
        "false" | "0" | "no" | "" => Ok(false),
        other => Err(HttpError::invalid_input(format!("Invalid boolean for 'force': '{other}'"))),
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

    Err(format!("Could not determine file type for '{filename}' (expected .csv or .json)"))
}
