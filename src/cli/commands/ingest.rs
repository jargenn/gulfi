use std::collections::{BTreeMap, VecDeque};
use std::io::Write;
use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::thread::JoinHandle;

use crate::embeddings::EmbeddingClient;
use crate::ingest::{
    IngestEvent, IngestOptions, IngestReport, IngestSource, IngestStrategy, MEMORY_DB_PATH,
    ingest as run_ingest, open_connection,
};
use crate::server::configuration::EmbeddingProviderSettings;
use crate::types::embedding_events::{EmbeddingEvent, EmbeddingEventKind};
use color_eyre::owo_colors::OwoColorize;
use eyre::eyre;

use crate::cli::CliError;
use crate::cli::osc7501::ProgramStatus;

pub fn handle<P: AsRef<Path>>(
    db_path: P,
    source_path: &Path,
    options: &IngestOptions,
    embedding_settings: &EmbeddingProviderSettings,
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

    let mut conn = open_connection(db_path)?;

    let client = if matches!(options.strategy, IngestStrategy::Vector | IngestStrategy::All) {
        Some(EmbeddingClient::from_settings(embedding_settings))
    } else {
        None
    };

    let (tx, rx) = mpsc::channel::<IngestEvent>();
    let ui_handle = spawn_cli_progress_listener(rx);

    let start_msg = format!("Ingesting {}...", source_path.display());
    ProgramStatus::working(&start_msg).emit();

    let result = run_ingest(
        &mut conn,
        IngestSource::Path(source_path.to_path_buf()),
        options,
        client.as_ref(),
        Some(&tx),
    );

    drop(tx);
    let _ = ui_handle.join();

    match result {
        Ok(report) => {
            let done_msg =
                format!("Ingested '{}' ({} rows)", report.document.name, report.rows_inserted);
            ProgramStatus::done(&done_msg).emit();
            eprint!("{}", format_summary(&report));
            Ok(report)
        }
        Err(err) => {
            let err_msg = format!("Ingest failed: {err}");
            ProgramStatus::error(&err_msg).emit();
            Err(err.into())
        }
    }
}

// gulfi[impl cli.output.ingest-summary]
pub fn format_summary(report: &IngestReport) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    let _ = writeln!(
        out,
        "\n✓ Ingested document '{}' ({} file(s), {} row(s) inserted in {} ms)",
        report.document.name, report.files_processed, report.rows_inserted, report.elapsed_ms,
    );

    let indexed_cols: Vec<&str> =
        report.document.fields.iter().filter(|f| f.vec_input).map(|f| f.name.as_str()).collect();
    if !indexed_cols.is_empty() {
        let _ = writeln!(out, "  • indexed columns: {}", indexed_cols.join(", "));
    }

    if let Some(fts_rows) = report.fts_synced {
        let _ = writeln!(out, "  • fts_{} synced ({fts_rows} entries)", report.document.name);
    }

    if let Some(stats) = &report.vec_stats {
        let _ = writeln!(
            out,
            "  • vec_{} synced ({} embeddings in {} ms, avg {:.1} ms/chunk)",
            report.document.name, stats.total_inserted, stats.time_elapsed, stats.average,
        );
    }

    out
}

pub fn format_event(event: &IngestEvent) -> Option<String> {
    match event {
        IngestEvent::FileProcessed { name, rows, elapsed_ms } => {
            Some(format!("• {name} ({rows} rows in {elapsed_ms} ms)"))
        }
        IngestEvent::FtsStarted { doc_name } => Some(format!("Rebuilding fts_{doc_name}...")),
        IngestEvent::FtsCompleted { doc_name, rows, elapsed_ms } => {
            Some(format!("✓ fts_{doc_name} rebuilt ({rows} rows in {elapsed_ms} ms)"))
        }
        IngestEvent::VecStarted { doc_name, total_rows, chunks, chunk_size } => Some(format!(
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
            EmbeddingEventKind::SendingRequest { attempt, max_attempts } => {
                ChunkStatus::Sending { attempt, max_attempts }
            }
            EmbeddingEventKind::RateLimit { attempt, max_attempts } => {
                ChunkStatus::RateLimited { attempt, max_attempts }
            }
            EmbeddingEventKind::ParsingResponse | EmbeddingEventKind::RequestSuccessful { .. } => {
                ChunkStatus::Parsing
            }
            EmbeddingEventKind::ProcessingEmbeddings => ChunkStatus::Processing,
            EmbeddingEventKind::Complete { total_elapsed_ms } => {
                ChunkStatus::Completed { elapsed_ms: total_elapsed_ms }
            }
            EmbeddingEventKind::Error { message } => ChunkStatus::Failed { reason: message },
            EmbeddingEventKind::MaxRetriesExceeded => {
                ChunkStatus::Failed { reason: "max retries exceeded".into() }
            }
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
            ChunkStatus::Sending { attempt, max_attempts } => {
                write!(f, "Sending request ({attempt}/{max_attempts})")
            }
            ChunkStatus::RateLimited { attempt, max_attempts } => {
                write!(f, "{}", format!("Rate limited ({attempt}/{max_attempts})").yellow())
            }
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
        let mut total_chunks: usize = 0;
        let mut completed_chunks: usize = 0;
        let mut active_doc = String::new();

        while let Ok(event) = rx.recv() {
            if let Some(line) = format_event(&event) {
                eprintln!("{line}");
            }
            match event {
                IngestEvent::FileProcessed { name, rows, .. } => {
                    let msg = format!("Loaded {rows} rows from {name}");
                    ProgramStatus::working(&msg).emit();
                }
                IngestEvent::FtsStarted { doc_name } => {
                    let msg = format!("Rebuilding fts_{doc_name}");
                    ProgramStatus::working(&msg).emit();
                }
                IngestEvent::VecStarted { doc_name, chunks, .. } => {
                    active_doc = doc_name;
                    total_chunks = chunks;
                    completed_chunks = 0;
                    let msg = format!("Embedding {active_doc} (0/{total_chunks} chunks)");
                    ProgramStatus::working(&msg).with_progress(0).emit();

                    max_lines = chunks.min(16);
                    for _ in 0..max_lines {
                        eprintln!();
                    }
                }
                IngestEvent::Embedding(emb_event) => {
                    let job = emb_event.proc_id;
                    let is_rate_limited = match &emb_event.kind {
                        EmbeddingEventKind::RateLimit { attempt, max_attempts } => {
                            Some((*attempt, *max_attempts))
                        }
                        _ => None,
                    };
                    let new_status = ChunkStatus::from(emb_event);

                    let was_completed =
                        matches!(states.get(&job), Some(ChunkStatus::Completed { .. }));
                    let now_completed = matches!(new_status, ChunkStatus::Completed { .. });
                    if !was_completed && now_completed && total_chunks > 0 {
                        completed_chunks += 1;
                        let pct = ((completed_chunks * 100) / total_chunks).min(100) as u8;
                        let msg = format!(
                            "Embedding {active_doc} ({completed_chunks}/{total_chunks} chunks)"
                        );
                        ProgramStatus::working(&msg).with_progress(pct).emit();
                    } else if let Some((attempt, max_attempts)) = is_rate_limited
                        && total_chunks > 0
                    {
                        let pct = ((completed_chunks * 100) / total_chunks).min(100) as u8;
                        let msg = format!("Rate limited, retrying ({attempt}/{max_attempts})");
                        ProgramStatus::working(&msg).with_progress(pct).emit();
                    }

                    if max_lines == 0 {
                        continue;
                    }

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
                IngestEvent::FtsCompleted { .. } => {}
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
