use std::collections::{BTreeMap, VecDeque};
use std::io::Write;
use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::thread::JoinHandle;

use color_eyre::owo_colors::OwoColorize;
use eyre::eyre;
use gulfi_ingest::{
    IngestEvent, IngestOptions, IngestReport, IngestSource, IngestStrategy, MEMORY_DB_PATH,
    ingest as run_ingest, spawn_vec_connection,
};
use gulfi_openai::OpenAIClient;
use gulfi_server::configuration::get_configuration;
use gulfi_types::embedding_events::{EmbeddingEvent, EmbeddingEventKind};
use secrecy::ExposeSecret;

use crate::CliError;

pub fn handle<P: AsRef<Path>>(
    db_path: P,
    source_path: &Path,
    options: &IngestOptions,
) -> Result<IngestReport, CliError> {
    let db_path_str = db_path.as_ref().to_string_lossy();
    if db_path_str.trim() == MEMORY_DB_PATH {
        eprintln!(
            "You are running '{}' in a {}.",
            "Ingest".cyan().bold(),
            "transient in-memory database".yellow().underline().bold()
        );
        return Err(CliError::Other(eyre!(
            "You should not ingest into a transient in-memory database"
        )));
    }

    let mut conn = spawn_vec_connection(db_path)?;

    let client = if matches!(options.strategy, IngestStrategy::Vector | IngestStrategy::All) {
        let configuration = get_configuration()?;
        Some(OpenAIClient::new(
            configuration
                .embedding_provider
                .auth_token
                .expose_secret()
                .to_string(),
            configuration.embedding_provider.endpoint_url,
        ))
    } else {
        None
    };

    let (tx, rx) = mpsc::channel::<IngestEvent>();
    let ui_handle = spawn_cli_progress_listener(rx);

    let result = run_ingest(
        &mut conn,
        IngestSource::Path(source_path.to_path_buf()),
        options,
        client.as_ref(),
        Some(tx),
    );

    let _ = ui_handle.join();

    let report = result?;
    eprint!("{}", format_summary(&report));
    Ok(report)
}

pub fn format_summary(report: &IngestReport) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    let _ = writeln!(
        out,
        "\n✓ Ingested document '{}' ({} file(s), {} row(s) inserted in {} ms)",
        report.document.name,
        report.files_processed,
        report.rows_inserted,
        report.elapsed_ms,
    );

    if let Some(fts_rows) = report.fts_synced {
        let _ = writeln!(
            out,
            "  • fts_{} synced ({fts_rows} entries)",
            report.document.name
        );
    }

    if let Some(stats) = &report.vec_stats {
        let _ = writeln!(
            out,
            "  • vec_{} synced ({} embeddings in {} ms, avg {:.1} ms/chunk)",
            report.document.name,
            stats.total_inserted,
            stats.time_elapsed,
            stats.average,
        );
    }

    out
}

pub fn format_event(event: &IngestEvent) -> Option<String> {
    match event {
        IngestEvent::FileProcessed {
            name,
            rows,
            elapsed_ms,
        } => Some(format!("• {name} ({rows} rows in {elapsed_ms} ms)")),
        IngestEvent::FtsStarted { doc_name } => Some(format!("Rebuilding fts_{doc_name}...")),
        IngestEvent::FtsCompleted {
            doc_name,
            rows,
            elapsed_ms,
        } => Some(format!(
            "✓ fts_{doc_name} rebuilt ({rows} rows in {elapsed_ms} ms)"
        )),
        IngestEvent::VecStarted {
            doc_name,
            total_rows,
            chunks,
            chunk_size,
        } => Some(format!(
            "Generating embeddings for {doc_name}: {total_rows} rows in {chunks} chunk(s) of up to {chunk_size}..."
        )),
        IngestEvent::Embedding(_) => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ChunkStatus {
    Preparing { count: usize },
    Sending { attempt: usize, max_attempts: usize },
    RateLimited { attempt: usize, max_attempts: usize },
    Parsing,
    Processing,
    Completed { elapsed_ms: u128 },
    Failed { reason: String },
}

impl From<EmbeddingEvent> for ChunkStatus {
    fn from(value: EmbeddingEvent) -> Self {
        match value.kind {
            EmbeddingEventKind::Preparing { count } => ChunkStatus::Preparing { count },
            EmbeddingEventKind::SendingRequest {
                attempt,
                max_attempts,
            } => ChunkStatus::Sending {
                attempt,
                max_attempts,
            },
            EmbeddingEventKind::RateLimit {
                attempt,
                max_attempts,
            } => ChunkStatus::RateLimited {
                attempt,
                max_attempts,
            },
            EmbeddingEventKind::ParsingResponse => ChunkStatus::Parsing,
            EmbeddingEventKind::ProcessingEmbeddings => ChunkStatus::Processing,
            EmbeddingEventKind::Complete { total_elapsed_ms } => ChunkStatus::Completed {
                elapsed_ms: total_elapsed_ms,
            },
            EmbeddingEventKind::Error { message } => ChunkStatus::Failed { reason: message },
            EmbeddingEventKind::MaxRetriesExceeded => ChunkStatus::Failed {
                reason: "max retries exceeded".into(),
            },
            EmbeddingEventKind::RequestSuccessful { .. } => ChunkStatus::Parsing,
            EmbeddingEventKind::ParsingComplete { elapsed_ms } => {
                ChunkStatus::Completed { elapsed_ms }
            }
        }
    }
}

impl std::fmt::Display for ChunkStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ChunkStatus::Preparing { count } => write!(f, "Preparing {count} embeddings"),
            ChunkStatus::Sending {
                attempt,
                max_attempts,
            } => write!(f, "Sending request ({attempt}/{max_attempts})"),
            ChunkStatus::RateLimited {
                attempt,
                max_attempts,
            } => write!(
                f,
                "{}",
                format!("Rate limited ({attempt}/{max_attempts})").yellow()
            ),
            ChunkStatus::Parsing => write!(f, "Parsing response"),
            ChunkStatus::Processing => write!(f, "Processing embeddings"),
            ChunkStatus::Completed { elapsed_ms } => {
                write!(f, "{}", format!("Completed in {elapsed_ms} ms").green())
            }
            ChunkStatus::Failed { reason } => {
                write!(f, "{}", format!("Failed: {reason}").red().bold())
            }
        }
    }
}

fn spawn_cli_progress_listener(rx: Receiver<IngestEvent>) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let mut states: BTreeMap<usize, ChunkStatus> = BTreeMap::new();
        let mut order: VecDeque<usize> = VecDeque::new();
        let mut max_lines: usize = 0;

        while let Ok(event) = rx.recv() {
            if let Some(line) = format_event(&event) {
                eprintln!("{line}");
            }
            match event {
                IngestEvent::VecStarted { chunks, .. } => {
                    max_lines = chunks.min(16);
                    for _ in 0..max_lines {
                        eprintln!();
                    }
                }
                IngestEvent::Embedding(emb_event) => {
                    if max_lines == 0 {
                        continue;
                    }
                    let job = emb_event.proc_id;
                    let new_status = ChunkStatus::from(emb_event);

                    if !states.contains_key(&job) {
                        order.push_back(job);
                    }

                    let should_redraw = states.get(&job).is_none_or(|old| old != &new_status);
                    if should_redraw {
                        states.insert(job, new_status);
                        while order.len() > max_lines {
                            if let Some(old) = order.pop_front() {
                                states.remove(&old);
                            }
                        }
                        render_chunks(&states, &order, max_lines);
                    }
                }
                _ => {}
            }
        }
    })
}

fn render_chunks(states: &BTreeMap<usize, ChunkStatus>, order: &VecDeque<usize>, max_lines: usize) {
    eprint!("\x1b[{max_lines}A");
    for job in order {
        eprint!("\x1b[2K");
        eprintln!("  [{job:02}] {}", states[job]);
    }
    for _ in order.len()..max_lines {
        eprint!("\x1b[2K");
        eprintln!();
    }
    let _ = std::io::stderr().flush();
}
