use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::sync::{
    Arc, Mutex,
    mpsc::{self, Sender},
};
use std::time::{Duration, Instant};

use crate::embeddings::EmbeddingClient;
use crate::types::embedding_events::EmbeddingEvent;
use csv::ReaderBuilder;
use eyre::{Result, WrapErr, bail, eyre};
use rusqlite::{Connection, params_from_iter};
use serde::{Deserialize, Serialize};

use crate::ingest::pipeline::IngestEvent;
use crate::ingest::reader::{
    Document, Field, Filetype, JsonIngestError, ResolvedInput, content_hash, flatten_json_object,
    format_csv_error, sniff_csv_delimiter,
};
use crate::ingest::sqlite::catalog::ensure_catalog_table;

pub const DIMENSION: usize = 1536;

const KEYWORDS: &[&str] = &[
    "SELECT", "DROP", "DELETE", "UPDATE", "INSERT", "TABLE", "FROM", "WHERE", "CREATE", "ALTER",
    "INDEX", "TRIGGER", "VIRTUAL", "VALUES",
];

#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct SyncStatistics {
    pub total_inserted: usize,
    pub average: f32,
    pub time_elapsed: u128,
    #[serde(default)]
    pub failed_chunks: usize,
    #[serde(default)]
    pub errors: Vec<String>,
}

pub fn open_connection<P: AsRef<Path>>(db_path: P) -> Result<Connection, rusqlite::Error> {
    let db = Connection::open(db_path)?;
    db.busy_timeout(Duration::from_secs(5))?;
    db.pragma_update(None, "journal_mode", "WAL")?;
    db.pragma_update(None, "synchronous", "NORMAL")?;
    db.pragma_update(None, "foreign_keys", "ON")?;
    db.pragma_update(None, "cache_size", -64000)?;

    Ok(db)
}

/// Opens a read-only SQLite connection tuned for concurrent WAL readers.
pub fn open_read_only_connection<P: AsRef<Path>>(
    db_path: P,
) -> Result<Connection, rusqlite::Error> {
    let flags =
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let db = Connection::open_with_flags(db_path, flags)?;
    db.busy_timeout(Duration::from_secs(5))?;
    db.pragma_update(None, "query_only", "ON")?;
    db.pragma_update(None, "cache_size", -64000)?;

    Ok(db)
}

/// Creates a consistent, compacted online backup of `source_db` at `dest_path` using SQLite's
/// `VACUUM INTO`. Safe to run while Gulfi is serving traffic in WAL mode.
// gulfi[impl deploy.storage.online-backup]
pub fn backup_database<P: AsRef<Path>, Q: AsRef<Path>>(
    source_db: P,
    dest_path: Q,
    overwrite: bool,
) -> Result<()> {
    let source = source_db.as_ref();
    let dest = dest_path.as_ref();

    if !source.exists() {
        bail!("Source database '{}' does not exist", source.display());
    }

    if dest.exists() {
        if overwrite {
            std::fs::remove_file(dest).wrap_err_with(|| {
                format!("Failed to remove existing backup file '{}'", dest.display())
            })?;
        } else {
            bail!(
                "Backup destination '{}' already exists (pass --overwrite to replace it)",
                dest.display()
            );
        }
    }

    if let Some(parent) = dest.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).wrap_err_with(|| {
            format!("Failed to create backup directory '{}'", parent.display())
        })?;
    }

    let dest_str = dest
        .to_str()
        .ok_or_else(|| eyre!("Backup destination path '{}' is not valid UTF-8", dest.display()))?;

    let conn = open_connection(source)
        .wrap_err_with(|| format!("Failed to open source database '{}'", source.display()))?;
    conn.execute("VACUUM INTO ?1", [dest_str])
        .wrap_err_with(|| format!("Failed to run VACUUM INTO '{}'", dest.display()))?;

    Ok(())
}

pub fn setup_base_tables(conn: &Connection) -> Result<()> {
    ensure_catalog_table(conn)?;

    conn.execute_batch(
        "create table if not exists historial(
            id integer primary key,
            query text not null unique,
            strategy text,
            doc text,
            peso_fts real,
            peso_semantic real,
            neighbors number,
            timestamp datetime default current_timestamp
        );

        create table if not exists favoritos (
            id integer primary key,
            nombre text not null,
            data text,
            doc text,
            busquedas text,
            tipos text,
            detalles text,
            timestamp datetime default current_timestamp,
            unique(doc, nombre)
        );

        create virtual table if not exists fts_historial using fts5(
            query,
            content='historial', content_rowid='id'
        );

        create trigger if not exists after_insert_historial
            after insert on historial
            begin
            insert into fts_historial(rowid, query) values (new.id, new.query);
        end;

        create trigger if not exists after_update_historial
            after update on historial
            begin
            update fts_historial set query = new.query where rowid = old.id;
        end;

        create trigger if not exists after_delete_historial
            after delete on historial
            begin
            delete from fts_historial where rowid = old.id;
        end;

        create table if not exists auth_sessions (
            token text primary key,
            expires_at integer not null,
            created_at integer not null
        );",
    )?;

    ensure_favoritos_details_column(conn)?;
    ensure_favoritos_per_doc_unique(conn)?;

    Ok(())
}

fn ensure_favoritos_details_column(conn: &Connection) -> Result<()> {
    let mut stmt = conn.prepare("pragma table_info(favoritos)")?;
    let has_detalles = stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .filter_map(std::result::Result::ok)
        .any(|col| col == "detalles");

    if !has_detalles {
        conn.execute("alter table favoritos add column detalles text", [])?;
    }
    Ok(())
}

fn ensure_favoritos_per_doc_unique(conn: &Connection) -> Result<()> {
    let table_sql: Option<String> = conn
        .query_row(
            "select sql from sqlite_master where type = 'table' and name = 'favoritos'",
            [],
            |row| row.get(0),
        )
        .ok();

    let Some(sql) = table_sql else {
        return Ok(());
    };

    let normalized = sql.to_ascii_lowercase();
    let has_per_doc_unique =
        normalized.contains("unique(doc, nombre)") || normalized.contains("unique (doc, nombre)");
    let has_global_name_unique = normalized.contains("nombre text not null unique");

    if has_per_doc_unique || !has_global_name_unique {
        return Ok(());
    }

    tracing::info!("Migrating favoritos table from global UNIQUE(nombre) to UNIQUE(doc, nombre)");
    conn.execute_batch(
        "savepoint migrate_favoritos_unique;
        create table favoritos_new (
            id integer primary key,
            nombre text not null,
            data text,
            doc text,
            busquedas text,
            tipos text,
            detalles text,
            timestamp datetime default current_timestamp,
            unique(doc, nombre)
        );
        insert into favoritos_new (id, nombre, data, doc, busquedas, tipos, detalles, timestamp)
        select id, nombre, data, doc, busquedas, tipos, detalles, timestamp from favoritos;
        drop table favoritos;
        alter table favoritos_new rename to favoritos;
        release savepoint migrate_favoritos_unique;",
    )
    .inspect_err(|_| {
        let _ = conn.execute_batch("rollback to savepoint migrate_favoritos_unique; release savepoint migrate_favoritos_unique;");
    })?;

    Ok(())
}

pub fn setup_sqlite(conn: &Connection, doc: &Document) -> Result<()> {
    validate_sql_identifier(&doc.name)?;
    for field in &doc.fields {
        validate_sql_identifier(&field.name)?;
    }

    setup_base_tables(conn)?;

    let doc_name = &doc.name;

    let fields_str: String = doc
        .fields
        .iter()
        .map(|x| {
            if x.unique {
                format!("\"{}\" text unique on conflict ignore", x.name)
            } else {
                format!("\"{}\" text", x.name)
            }
        })
        .collect::<Vec<_>>()
        .join(", ");

    let field_names: String =
        doc.fields.iter().map(|x| format!("\"{}\"", x.name)).collect::<Vec<_>>().join(", ");

    let doc_columns = if fields_str.is_empty() {
        "_gulfi_id integer primary key, _gulfi_vec_input text".to_owned()
    } else {
        format!("_gulfi_id integer primary key, {fields_str}, _gulfi_vec_input text")
    };

    let fts_columns = if field_names.is_empty() {
        "_gulfi_vec_input".to_owned()
    } else {
        format!("_gulfi_vec_input, {field_names}")
    };

    let statement = format!(
        "create table if not exists {doc_name}(
            {doc_columns}
        );

        create virtual table if not exists fts_{doc_name} using fts5(
            {fts_columns},
            content='{doc_name}',
            content_rowid='_gulfi_id',
            prefix='2 3 4',
            tokenize='unicode61 remove_diacritics 1'
        );

        create table if not exists vec_{doc_name}(
            row_id integer primary key,
            vec_hash text not null default '',
            vec_input_embedding blob not null
        );"
    );

    conn.execute_batch(&statement)?;

    Ok(())
}

/// Streams CSV/TSV/JSON/JSONL inputs directly into `{doc.name}`, keeping all source columns
/// and computing labeled `_gulfi_vec_input` in Rust.
// gulfi[impl ingest.source.bytes-csv-json]
// gulfi[impl ingest.source.mixed-column-orders]
pub fn ingest_inputs(
    conn: &mut Connection,
    doc: &Document,
    inputs: &[ResolvedInput],
    progress: Option<&Sender<IngestEvent>>,
) -> Result<usize> {
    validate_sql_identifier(&doc.name)?;
    for field in &doc.fields {
        validate_sql_identifier(&field.name)?;
    }

    let doc_name = &doc.name;
    let insert_sql = if doc.fields.is_empty() {
        format!("INSERT OR IGNORE INTO {doc_name} (_gulfi_vec_input) VALUES (?)")
    } else {
        let cols: String =
            doc.fields.iter().map(|f| format!("\"{}\"", f.name)).collect::<Vec<_>>().join(", ");
        let placeholders = vec!["?"; doc.fields.len() + 1].join(", ");
        format!(
            "INSERT OR IGNORE INTO {doc_name} ({cols}, _gulfi_vec_input) VALUES ({placeholders})"
        )
    };

    let mut total_inserted = 0usize;

    for input in inputs {
        let file_start = Instant::now();
        let inserted = match input.filetype() {
            Filetype::Csv => ingest_csv(conn, input, &insert_sql, &doc.fields)?,
            Filetype::Json => ingest_json(conn, input, &insert_sql, &doc.fields)?,
            Filetype::Jsonl => ingest_jsonl(conn, input, &insert_sql, &doc.fields)?,
        };

        total_inserted += inserted;
        if let Some(tx) = progress {
            let _ = tx.send(IngestEvent::FileProcessed {
                name: input.label(),
                rows: inserted,
                elapsed_ms: file_start.elapsed().as_millis(),
            });
        }
    }

    Ok(total_inserted)
}

fn ingest_csv(
    conn: &mut Connection,
    input: &ResolvedInput,
    insert_sql: &str,
    fields: &[Field],
) -> Result<usize> {
    let label = input.label();
    let mut sample_buf = vec![0u8; 8192];
    let n = {
        let mut r = input
            .open_reader()
            .wrap_err_with(|| format!("Failed to open CSV '{label}' for delimiter sniffing"))?;
        r.read(&mut sample_buf)
            .wrap_err_with(|| format!("Failed to read CSV sample from '{label}'"))?
    };
    let delimiter = sniff_csv_delimiter(&sample_buf[..n]);

    let reader = input
        .open_reader()
        .wrap_err_with(|| format!("Failed to open CSV '{label}' for ingestion"))?;
    let mut csv_reader = ReaderBuilder::new()
        .delimiter(delimiter)
        .flexible(true)
        .trim(csv::Trim::All)
        .has_headers(true)
        .quote(b'"')
        .from_reader(reader);

    let header_index: HashMap<String, usize> = csv_reader
        .headers()
        .map_err(|e| format_csv_error(&label, delimiter, &e))?
        .iter()
        .enumerate()
        .map(|(idx, name)| {
            let trimmed = name.trim();
            let clean = if idx == 0 {
                trimmed.trim_start_matches('\u{feff}').to_owned()
            } else {
                trimmed.to_owned()
            };
            (clean, idx)
        })
        .collect();

    let field_indices: Vec<Option<usize>> = fields
        .iter()
        .map(|f| header_index.get(f.source_key()).or_else(|| header_index.get(&f.name)).copied())
        .collect();

    let embed_count = fields.iter().filter(|f| f.vec_input).count();

    let tx = conn
        .transaction()
        .wrap_err_with(|| format!("Failed to start transaction for CSV '{label}'"))?;
    let mut inserted = 0usize;
    {
        let mut stmt = tx
            .prepare_cached(insert_sql)
            .wrap_err_with(|| format!("Failed to prepare insert statement for CSV '{label}'"))?;
        let mut params = Vec::with_capacity(fields.len() + 1);

        for (row_idx, result) in csv_reader.records().enumerate() {
            let record = result.map_err(|e| format_csv_error(&label, delimiter, &e))?;
            params.clear();

            let mut embed_parts: Vec<(&str, &str)> = Vec::with_capacity(embed_count);
            for (field, idx) in fields.iter().zip(&field_indices) {
                let raw = idx.and_then(|i| record.get(i)).unwrap_or("");
                if field.vec_input {
                    embed_parts.push((field.name.as_str(), raw));
                }
                params.push(raw.to_owned());
            }

            params.push(assemble_vec_input(&embed_parts));
            inserted += stmt.execute(params_from_iter(params.iter())).wrap_err_with(|| {
                format!("Failed to insert CSV row {} from '{label}'", row_idx + 2)
            })?;
        }
    }
    tx.commit().wrap_err_with(|| format!("Failed to commit transaction for CSV '{label}'"))?;

    Ok(inserted)
}

fn ingest_json(
    conn: &mut Connection,
    input: &ResolvedInput,
    insert_sql: &str,
    fields: &[Field],
) -> Result<usize> {
    let reader = input.open_reader()?;
    let mut de = serde_json::Deserializer::from_reader(reader);
    let data: Vec<serde_json::Value> = serde_path_to_error::deserialize(&mut de)
        .map_err(|e| JsonIngestError::from_path_error(input.label(), e))?;

    let embed_count = fields.iter().filter(|f| f.vec_input).count();
    let tx = conn.transaction()?;
    let mut inserted = 0usize;
    {
        let mut stmt = tx.prepare_cached(insert_sql)?;
        let mut params = Vec::with_capacity(fields.len() + 1);

        for record in &data {
            let obj = record
                .as_object()
                .ok_or_else(|| JsonIngestError::NonObjectElement { label: input.label() })?;
            let flat: HashMap<String, String> = flatten_json_object(obj).into_iter().collect();
            inserted += insert_mapped_row(&mut stmt, fields, &flat, embed_count, &mut params)?;
        }
    }
    tx.commit()?;

    Ok(inserted)
}

fn ingest_jsonl(
    conn: &mut Connection,
    input: &ResolvedInput,
    insert_sql: &str,
    fields: &[Field],
) -> Result<usize> {
    let reader = input.open_reader()?;
    let buf_reader = BufReader::new(reader);
    let embed_count = fields.iter().filter(|f| f.vec_input).count();

    let tx = conn.transaction()?;
    let mut inserted = 0usize;
    {
        let mut stmt = tx.prepare_cached(insert_sql)?;
        let mut params = Vec::with_capacity(fields.len() + 1);

        for (line_idx, line) in buf_reader.lines().enumerate() {
            let line = line.wrap_err_with(|| {
                format!("Failed to read line {} of '{}'", line_idx + 1, input.label())
            })?;
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let mut de = serde_json::Deserializer::from_str(trimmed);
            let val: serde_json::Value =
                serde_path_to_error::deserialize(&mut de).map_err(|e| {
                    JsonIngestError::from_jsonl_path_error(input.label(), line_idx + 1, e)
                })?;
            let obj = val.as_object().ok_or_else(|| JsonIngestError::JsonlNonObject {
                label: input.label(),
                line: line_idx + 1,
            })?;
            let flat: HashMap<String, String> = flatten_json_object(obj).into_iter().collect();
            inserted += insert_mapped_row(&mut stmt, fields, &flat, embed_count, &mut params)?;
        }
    }
    tx.commit()?;

    Ok(inserted)
}

fn insert_mapped_row(
    stmt: &mut rusqlite::CachedStatement<'_>,
    fields: &[Field],
    flat: &HashMap<String, String>,
    embed_count: usize,
    params: &mut Vec<String>,
) -> Result<usize> {
    params.clear();
    let mut embed_parts: Vec<(&str, &str)> = Vec::with_capacity(embed_count);

    for field in fields {
        let val = flat
            .get(field.source_key())
            .or_else(|| flat.get(&field.name))
            .map_or("", String::as_str);
        if field.vec_input {
            embed_parts.push((field.name.as_str(), val));
        }
        params.push(val.to_owned());
    }

    params.push(assemble_vec_input(&embed_parts));
    let n = stmt.execute(params_from_iter(params.iter()))?;
    Ok(n)
}

/// Formats embedded fields into `_gulfi_vec_input`.
/// Single-field embeddings stay plain; multi-field embeddings are labeled (`field: value`)
/// separated by newlines so embedding models preserve column semantics.
fn assemble_vec_input(parts: &[(&str, &str)]) -> String {
    let non_empty: Vec<(&str, &str)> =
        parts.iter().map(|(k, v)| (*k, v.trim())).filter(|(_, v)| !v.is_empty()).collect();

    if non_empty.is_empty() {
        return String::new();
    }
    if parts.len() == 1 {
        return non_empty[0].1.to_owned();
    }

    non_empty.into_iter().map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().join("\n")
}

/// Rebuilds and optimizes the external-content FTS5 table for `doc`.
/// Idempotent: safe to run repeatedly without duplicating FTS entries.
// gulfi[impl ingest.index.fts-and-vec-idempotent]
pub fn update_fts_data(
    conn: &Connection,
    doc: &Document,
    progress: Option<&Sender<IngestEvent>>,
) -> Result<usize> {
    let doc_name = &doc.name;
    validate_sql_identifier(doc_name)?;

    if let Some(tx) = progress {
        let _ = tx.send(IngestEvent::FtsStarted { doc_name: doc_name.clone() });
    }

    let start = Instant::now();
    conn.execute(&format!("insert into fts_{doc_name}(fts_{doc_name}) values('rebuild')"), [])?;
    conn.execute(&format!("insert into fts_{doc_name}(fts_{doc_name}) values('optimize')"), [])?;

    let count: i64 =
        conn.query_row(&format!("select count(*) from {doc_name}"), [], |row| row.get(0))?;
    let count = usize::try_from(count).unwrap_or_default();

    if let Some(tx) = progress {
        let _ = tx.send(IngestEvent::FtsCompleted {
            doc_name: doc_name.clone(),
            rows: count,
            elapsed_ms: start.elapsed().as_millis(),
        });
    }

    Ok(count)
}

/// Incrementally generates and stores embeddings for rows in `{doc.name}` that do not yet
/// have an entry in `vec_{doc.name}`, using a bounded worker pool and committing each chunk
/// immediately as it arrives.
// gulfi[impl ingest.index.fts-and-vec-idempotent]
// gulfi[impl ingest.embed.vector-generation]
pub fn update_vec_data(
    conn: &mut Connection,
    doc: &Document,
    base_delay_ms: u64,
    chunk_size: usize,
    concurrency: usize,
    client: &EmbeddingClient,
    progress: Option<&Sender<IngestEvent>>,
) -> Result<SyncStatistics> {
    let doc_name = &doc.name;
    validate_sql_identifier(doc_name)?;

    if chunk_size == 0 {
        bail!("chunk_size must be greater than 0");
    }

    let start = Instant::now();

    let (embedding_inputs, hashes_by_id): (Vec<(u64, String)>, HashMap<u64, String>) = {
        let mut statement = conn.prepare_cached(&format!(
            "SELECT d._gulfi_id, d._gulfi_vec_input, v.vec_hash
             FROM {doc_name} d
             LEFT JOIN vec_{doc_name} v ON v.row_id = d._gulfi_id
             WHERE trim(coalesce(d._gulfi_vec_input, '')) != ''"
        ))?;

        let rows = statement.query_map([], |row| {
            let id = u64::try_from(row.get::<_, i64>(0)?).unwrap_or_default();
            let input: String = row.get(1)?;
            let existing_hash: Option<String> = row.get(2)?;
            Ok((id, input, existing_hash))
        })?;

        let mut inputs = Vec::new();
        let mut hashes = HashMap::new();
        for row in rows {
            let (id, input, existing_hash) = row?;
            let current_hash = content_hash(&input);
            if existing_hash.as_deref() == Some(current_hash.as_str()) {
                continue;
            }
            hashes.insert(id, current_hash);
            inputs.push((id, input));
        }
        (inputs, hashes)
    };

    if embedding_inputs.is_empty() {
        return Ok(SyncStatistics {
            total_inserted: 0,
            average: 0.0,
            time_elapsed: start.elapsed().as_millis(),
            failed_chunks: 0,
            errors: Vec::new(),
        });
    }

    let chunks_queue: VecDeque<(usize, Vec<(u64, String)>)> = embedding_inputs
        .chunks(chunk_size)
        .enumerate()
        .map(|(job_id, chunk)| (job_id, chunk.to_vec()))
        .collect();
    let total_chunks = chunks_queue.len();

    tracing::info!(
        doc = %doc_name,
        total_rows = embedding_inputs.len(),
        chunks = total_chunks,
        chunk_size,
        concurrency = concurrency.max(1).min(total_chunks),
        "Starting embedding generation"
    );

    if let Some(tx) = progress {
        let _ = tx.send(IngestEvent::VecStarted {
            doc_name: doc_name.clone(),
            total_rows: embedding_inputs.len(),
            chunks: total_chunks,
            chunk_size,
        });
    }

    let queue = Arc::new(Mutex::new(chunks_queue));
    let worker_count = concurrency.max(1).min(total_chunks);

    let (result_tx, result_rx) = mpsc::channel::<Result<(Vec<(u64, Vec<f32>)>, u128), String>>();
    let (emb_tx, emb_rx) = mpsc::channel::<EmbeddingEvent>();

    let forward_handle = progress.cloned().map(|out_tx| {
        std::thread::spawn(move || {
            while let Ok(evt) = emb_rx.recv() {
                if out_tx.send(IngestEvent::Embedding(evt)).is_err() {
                    break;
                }
            }
        })
    });

    let mut handles = Vec::with_capacity(worker_count);
    for _ in 0..worker_count {
        let queue = Arc::clone(&queue);
        let client = client.clone();
        let result_tx = result_tx.clone();
        let emb_tx = emb_tx.clone();

        handles.push(std::thread::spawn(move || {
            // Build and drop `reqwest::blocking::Client` strictly on a plain OS thread
            // outside any Tokio runtime context (e.g. when called from `spawn_blocking`).
            #[allow(deprecated)]
            let _ = rustls::crypto::ring::default_provider().install_default();
            let http_client =
                match reqwest::blocking::ClientBuilder::new().deflate(true).gzip(true).build() {
                    Ok(c) => c,
                    Err(e) => {
                        let _ = result_tx.send(Err(format!("failed to build HTTP client: {e}")));
                        return;
                    }
                };

            loop {
                let next_job = {
                    let mut guard = queue.lock().expect("work queue mutex poisoned");
                    guard.pop_front()
                };

                let Some((job_id, chunk)) = next_job else {
                    break;
                };

                let (indices, v_inputs): (Vec<u64>, Vec<String>) = chunk.into_iter().unzip();
                let res = client
                    .embed_vector(indices, v_inputs, &http_client, job_id, base_delay_ms, &emb_tx)
                    .map_err(|e| format!("chunk {job_id}: {e}"));

                if result_tx.send(res).is_err() {
                    break;
                }
            }
        }));
    }

    drop(result_tx);
    drop(emb_tx);

    let insert_sql = format!(
        "INSERT OR REPLACE INTO vec_{doc_name}(row_id, vec_hash, vec_input_embedding) VALUES (?, ?, ?)"
    );

    let mut expected_dim = client.dimensions;
    let mut total_inserted = 0usize;
    let mut acc_time_ms = 0u128;
    let mut succeeded_chunks = 0usize;
    let mut chunk_errors: Vec<String> = Vec::new();

    while let Ok(chunk_result) = result_rx.recv() {
        match chunk_result {
            Ok((payload, elapsed)) => {
                let tx = conn.transaction()?;
                let mut insertions = 0usize;
                {
                    let mut stmt = tx.prepare_cached(&insert_sql)?;
                    for (id, embedding) in payload {
                        if let Some(dim) = expected_dim {
                            if embedding.len() != dim {
                                bail!(
                                    "Embedding dimension mismatch for row {id}: expected {dim}, got {}",
                                    embedding.len()
                                );
                            }
                        } else if !embedding.is_empty() {
                            expected_dim = Some(embedding.len());
                        }
                        let bytes = crate::vector::encode_f32_le(&embedding);
                        let hash = hashes_by_id.get(&id).map_or("", String::as_str);
                        let row_id = i64::try_from(id).wrap_err("row id exceeds i64::MAX")?;
                        insertions += stmt
                            .execute(rusqlite::params![row_id, hash, bytes])
                            .wrap_err_with(|| {
                                format!("Failed to insert embedding for row {id} in vec_{doc_name}")
                            })?;
                    }
                }
                tx.commit()?;

                total_inserted += insertions;
                acc_time_ms += elapsed;
                succeeded_chunks += 1;
                tracing::info!(
                    doc = %doc_name,
                    chunk = succeeded_chunks,
                    total_chunks,
                    rows_saved = total_inserted,
                    elapsed_ms = elapsed,
                    "Committed embedding chunk"
                );
            }
            Err(err_msg) => {
                tracing::error!(doc = %doc_name, error = %err_msg, "Embedding chunk failed");
                chunk_errors.push(err_msg);
            }
        }
    }

    for handle in handles {
        let _ = handle.join();
    }
    if let Some(handle) = forward_handle {
        let _ = handle.join();
    }

    if !chunk_errors.is_empty() {
        tracing::warn!(
            doc = %doc_name,
            failed_chunks = chunk_errors.len(),
            total_chunks,
            total_inserted,
            errors = %chunk_errors.join("; "),
            "Embedding generation completed with failed chunks; keeping created dataset"
        );
    }

    let average =
        if succeeded_chunks > 0 { acc_time_ms as f32 / succeeded_chunks as f32 } else { 0.0 };

    Ok(SyncStatistics {
        total_inserted,
        average,
        time_elapsed: start.elapsed().as_millis(),
        failed_chunks: chunk_errors.len(),
        errors: chunk_errors,
    })
}

pub fn validate_sql_identifier(name: &str) -> Result<()> {
    if name.is_empty() || name.len() > 64 {
        return Err(eyre!("Invalid identifier length"));
    }

    match name.chars().next() {
        Some(first) if first.is_ascii_alphabetic() => (),
        _ => return Err(eyre!("Identifier must start with an ASCII letter")),
    }

    if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err(eyre!("Identifier contains invalid characters"));
    }

    if KEYWORDS.contains(&name.to_ascii_uppercase().as_str()) {
        return Err(eyre!("Identifier cannot be an SQL keyword"));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_favoritos_unique_constraint_to_per_doc() {
        let conn = Connection::open_in_memory().expect("in-memory sqlite");
        conn.execute_batch(
            "create table favoritos (
                id integer primary key,
                nombre text not null unique,
                data text,
                doc text,
                busquedas text,
                tipos text,
                timestamp datetime default current_timestamp
            );
            insert into favoritos (nombre, data, doc, busquedas, tipos)
            values ('Lautaro_FTS', 'a', 'doc_a', '[\"q\"]', '[\"Fts\"]');",
        )
        .expect("legacy favoritos schema");

        setup_base_tables(&conn).expect("setup_base_tables migration");

        // Same name in a different dataset should now succeed
        conn.execute(
            "insert into favoritos (nombre, data, doc, busquedas, tipos, detalles)
             values ('Lautaro_FTS', 'b', 'doc_b', '[\"q\"]', '[\"Fts\"]', '[]')",
            [],
        )
        .expect("same favorite name allowed in different dataset");

        // Same name in the same dataset must still fail with SQLITE_CONSTRAINT_UNIQUE (2067)
        let dup_err = conn
            .execute(
                "insert into favoritos (nombre, data, doc, busquedas, tipos, detalles)
                 values ('Lautaro_FTS', 'c', 'doc_a', '[\"q\"]', '[\"Fts\"]', '[]')",
                [],
            )
            .expect_err("duplicate (doc, nombre) must fail");

        match dup_err {
            rusqlite::Error::SqliteFailure(err, _) => {
                assert_eq!(err.extended_code.get(), rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE);
            }
            other => panic!("expected SqliteFailure, got {other:?}"),
        }

        // Original row preserved
        let count: i64 = conn
            .query_row("select count(*) from favoritos where nombre = 'Lautaro_FTS'", [], |r| {
                r.get(0)
            })
            .expect("count rows");
        assert_eq!(count, 2);
    }
}
