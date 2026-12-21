use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::Instant;

use eyre::{Result, bail};
use crate::embeddings::EmbeddingClient;
use crate::types::embedding_events::EmbeddingEvent;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::ingest::reader::{
    Document, NamedBytes, ResolvedInput, discover_sources, infer_document_from_inputs,
};
use crate::ingest::sqlite::{
    DEFAULT_EMBEDDING_MODEL, DIMENSION, SyncStatistics, delete_document, ingest_inputs,
    setup_sqlite, update_fts_data, update_vec_data, upsert_document,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IngestStrategy {
    None,
    Fts,
    Vector,
    All,
}

#[derive(Debug, Clone)]
pub enum IngestSource {
    /// A single CSV/JSON file or a directory of CSV/JSON files on disk.
    Path(PathBuf),
    /// A single in-memory CSV/JSON payload (e.g., from an HTTP upload).
    Bytes(NamedBytes),
    /// Multiple in-memory payloads (e.g., from a multi-file HTTP upload).
    Batch(Vec<NamedBytes>),
}

#[derive(Debug, Clone)]
pub struct IngestOptions {
    pub name: Option<String>,
    pub embed_cols: Vec<String>,
    pub unique_cols: Vec<String>,
    pub include_cols: Vec<String>,
    pub force: bool,
    pub strategy: IngestStrategy,
    pub base_delay_ms: u64,
    pub chunk_size: usize,
    pub concurrency: usize,
}

impl Default for IngestOptions {
    fn default() -> Self {
        Self {
            name: None,
            embed_cols: Vec::new(),
            unique_cols: Vec::new(),
            include_cols: Vec::new(),
            force: false,
            strategy: IngestStrategy::Fts,
            base_delay_ms: 2000,
            chunk_size: 512,
            concurrency: 4,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IngestReport {
    pub document: Document,
    pub files_processed: usize,
    pub rows_inserted: usize,
    pub fts_synced: Option<usize>,
    pub vec_stats: Option<SyncStatistics>,
    pub elapsed_ms: u128,
}

#[derive(Debug, Clone)]
pub enum IngestEvent {
    FileProcessed { name: String, rows: usize, elapsed_ms: u128 },
    FtsStarted { doc_name: String },
    FtsCompleted { doc_name: String, rows: usize, elapsed_ms: u128 },
    VecStarted { doc_name: String, total_rows: usize, chunks: usize, chunk_size: usize },
    Embedding(EmbeddingEvent),
}

/// UI-agnostic ingestion entry point shared by both `gulfi_cli` and `gulfi_server`.
pub fn ingest(
    conn: &mut Connection,
    source: IngestSource,
    options: &IngestOptions,
    client: Option<&EmbeddingClient>,
    progress: Option<Sender<IngestEvent>>,
) -> Result<IngestReport> {
    let start = Instant::now();

    if matches!(options.strategy, IngestStrategy::Vector | IngestStrategy::All) && client.is_none()
    {
        bail!("An embedding client is required when strategy is 'vector' or 'all'");
    }

    let (default_name, source_label, inputs) = resolve_source(source)?;

    let doc = infer_document_from_inputs(
        &default_name,
        options.name.as_deref(),
        &inputs,
        &options.embed_cols,
        &options.unique_cols,
        &options.include_cols,
    )?;

    if options.force {
        delete_document(conn, &doc.name)?;
    }

    setup_sqlite(conn, &doc)?;
    let embedding_model =
        client.map(|c| c.model.as_str()).unwrap_or(DEFAULT_EMBEDDING_MODEL);
    let embedding_dim = client.and_then(|c| c.dimensions).unwrap_or(DIMENSION);
    upsert_document(conn, &doc, &source_label, embedding_model, embedding_dim)?;

    let rows_inserted = ingest_inputs(conn, &doc, &inputs, progress.as_ref())?;

    let fts_synced = if matches!(options.strategy, IngestStrategy::Fts | IngestStrategy::All) {
        Some(update_fts_data(conn, &doc, progress.as_ref())?)
    } else {
        None
    };

    let vec_stats = if matches!(options.strategy, IngestStrategy::Vector | IngestStrategy::All) {
        let client = client.expect("validated above");
        Some(update_vec_data(
            conn,
            &doc,
            options.base_delay_ms,
            options.chunk_size,
            options.concurrency,
            client,
            progress.as_ref(),
        )?)
    } else {
        None
    };

    Ok(IngestReport {
        document: doc,
        files_processed: inputs.len(),
        rows_inserted,
        fts_synced,
        vec_stats,
        elapsed_ms: start.elapsed().as_millis(),
    })
}

fn resolve_source(source: IngestSource) -> Result<(String, String, Vec<ResolvedInput>)> {
    match source {
        IngestSource::Path(path) => {
            let discovered = discover_sources(&path)?;
            let default_name = if path.is_file() {
                path.file_stem().and_then(|s| s.to_str()).unwrap_or("document").to_owned()
            } else {
                path.file_name().and_then(|s| s.to_str()).unwrap_or("document").to_owned()
            };
            let source_label = path.display().to_string();
            let inputs = discovered
                .into_iter()
                .map(|(p, filetype)| ResolvedInput::File { path: p, filetype })
                .collect();
            Ok((default_name, source_label, inputs))
        }
        IngestSource::Bytes(named) => {
            let default_name = PathBuf::from(&named.name)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(&named.name)
                .to_owned();
            let source_label = format!("memory:{}", named.name);
            Ok((default_name, source_label, vec![ResolvedInput::Bytes(named)]))
        }
        IngestSource::Batch(items) => {
            if items.is_empty() {
                bail!("Batch ingestion source cannot be empty");
            }
            let first = &items[0].name;
            let default_name = PathBuf::from(first)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(first)
                .to_owned();
            let source_label = format!("memory:batch({})", items.len());
            let inputs = items.into_iter().map(ResolvedInput::Bytes).collect();
            Ok((default_name, source_label, inputs))
        }
    }
}
