use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::{
    Arc, Mutex, Once,
    mpsc::{self, Sender},
};
use std::time::{Duration, Instant};

use csv::ReaderBuilder;
use eyre::{Result, bail, eyre};
use gulfi_openai::OpenAIClient;
use gulfi_types::embedding_events::EmbeddingEvent;
use rusqlite::{
    Connection,
    ffi::{sqlite3, sqlite3_api_routines, sqlite3_auto_extension},
    params_from_iter,
};
use serde::{Deserialize, Serialize};
use sqlite_vec::sqlite3_vec_init;
use zerocopy::IntoBytes;

use crate::pipeline::IngestEvent;
use crate::reader::{Document, Filetype, ResolvedInput};
use crate::sqlite::catalog::ensure_catalog_table;

pub const DIMENSION: usize = 1536;

const KEYWORDS: &[&str] = &[
    "SELECT", "DROP", "DELETE", "UPDATE", "INSERT", "TABLE", "FROM", "WHERE", "CREATE", "ALTER",
    "INDEX", "TRIGGER", "VIRTUAL", "VALUES",
];

static VEC_EXT_INIT: Once = Once::new();

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncStatistics {
    pub total_inserted: usize,
    pub average: f32,
    pub time_elapsed: u128,
}

pub fn spawn_vec_connection<P: AsRef<Path>>(db_path: P) -> Result<Connection, rusqlite::Error> {
    VEC_EXT_INIT.call_once(|| unsafe {
        sqlite3_auto_extension(Some(std::mem::transmute::<
            *const (),
            unsafe extern "C" fn(*mut sqlite3, *mut *mut i8, *const sqlite3_api_routines) -> i32,
        >(sqlite3_vec_init as *const ())));
    });

    let db = Connection::open(db_path)?;
    db.busy_timeout(Duration::from_secs(5))?;
    db.pragma_update(None, "journal_mode", "WAL")?;
    db.pragma_update(None, "synchronous", "NORMAL")?;
    db.pragma_update(None, "foreign_keys", "ON")?;
    db.pragma_update(None, "cache_size", -64000)?;

    Ok(db)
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
            nombre text not null unique,
            data text,
            doc text,
            busquedas text,
            tipos text,
            timestamp datetime default current_timestamp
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
        end;",
    )?;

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
        .filter(|x| !x.vec_input)
        .map(|x| {
            if x.unique {
                format!("{} text unique on conflict ignore", x.name)
            } else {
                format!("{} text", x.name)
            }
        })
        .collect::<Vec<_>>()
        .join(", ");

    let field_names: String = doc
        .fields
        .iter()
        .filter(|x| !x.vec_input)
        .map(|x| x.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");

    let doc_columns = if fields_str.is_empty() {
        "id integer primary key, vec_input text".to_owned()
    } else {
        format!("id integer primary key, {fields_str}, vec_input text")
    };

    let fts_columns = if field_names.is_empty() {
        "vec_input".to_owned()
    } else {
        format!("vec_input, {field_names}")
    };

    let statement = format!(
        "create table if not exists {doc_name}(
            {doc_columns}
        );

        create virtual table if not exists fts_{doc_name} using fts5(
            {fts_columns},
            content='{doc_name}',
            content_rowid='id',
            prefix='2 3 4',
            tokenize='unicode61 remove_diacritics 1'
        );

        create virtual table if not exists vec_{doc_name} using vec0(
            row_id integer primary key,
            vec_input_embedding float[{DIMENSION}] distance_metric=cosine
        );"
    );

    conn.execute_batch(&statement)?;

    Ok(())
}

/// Streams CSV/JSON inputs directly into `{doc.name}`, computing `vec_input` in Rust
/// without a redundant `{doc}_raw` staging table.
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
    let non_vec_fields: Vec<&str> = doc
        .fields
        .iter()
        .filter(|f| !f.vec_input)
        .map(|f| f.name.as_str())
        .collect();
    let vec_fields: Vec<&str> = doc
        .fields
        .iter()
        .filter(|f| f.vec_input)
        .map(|f| f.name.as_str())
        .collect();

    let insert_sql = if non_vec_fields.is_empty() {
        format!("INSERT OR IGNORE INTO {doc_name} (vec_input) VALUES (?)")
    } else {
        let cols = non_vec_fields.join(", ");
        let placeholders = vec!["?"; non_vec_fields.len() + 1].join(", ");
        format!("INSERT OR IGNORE INTO {doc_name} ({cols}, vec_input) VALUES ({placeholders})")
    };

    let mut total_inserted = 0usize;

    for input in inputs {
        let file_start = Instant::now();
        let inserted = match input.filetype() {
            Filetype::Csv => ingest_csv(
                conn,
                input,
                &insert_sql,
                &non_vec_fields,
                &vec_fields,
            )?,
            Filetype::Json => ingest_json(
                conn,
                input,
                &insert_sql,
                &non_vec_fields,
                &vec_fields,
            )?,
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
    non_vec_fields: &[&str],
    vec_fields: &[&str],
) -> Result<usize> {
    let reader = input.open_reader()?;
    let mut csv_reader = ReaderBuilder::new()
        .flexible(true)
        .trim(csv::Trim::All)
        .has_headers(true)
        .quote(b'"')
        .from_reader(reader);

    let header_index: HashMap<String, usize> = csv_reader
        .headers()?
        .iter()
        .enumerate()
        .map(|(idx, name)| (name.trim().to_owned(), idx))
        .collect();

    let non_vec_indices: Vec<Option<usize>> = non_vec_fields
        .iter()
        .map(|name| header_index.get(*name).copied())
        .collect();
    let vec_indices: Vec<Option<usize>> = vec_fields
        .iter()
        .map(|name| header_index.get(*name).copied())
        .collect();

    let tx = conn.transaction()?;
    let mut inserted = 0usize;
    {
        let mut stmt = tx.prepare_cached(insert_sql)?;
        let mut params = Vec::with_capacity(non_vec_fields.len() + 1);

        for result in csv_reader.records() {
            let record = result?;
            params.clear();

            for idx in &non_vec_indices {
                let val = idx
                    .and_then(|i| record.get(i))
                    .unwrap_or("")
                    .to_owned();
                params.push(val);
            }

            let vec_input = assemble_vec_input(vec_indices.iter().filter_map(|idx| {
                idx.and_then(|i| record.get(i))
            }));
            params.push(vec_input);

            inserted += stmt.execute(params_from_iter(params.iter()))?;
        }
    }
    tx.commit()?;

    Ok(inserted)
}

fn ingest_json(
    conn: &mut Connection,
    input: &ResolvedInput,
    insert_sql: &str,
    non_vec_fields: &[&str],
    vec_fields: &[&str],
) -> Result<usize> {
    let reader = input.open_reader()?;
    let data: Vec<serde_json::Value> = serde_json::from_reader(reader)?;

    let tx = conn.transaction()?;
    let mut inserted = 0usize;
    {
        let mut stmt = tx.prepare_cached(insert_sql)?;
        let mut params = Vec::with_capacity(non_vec_fields.len() + 1);

        for record in &data {
            params.clear();

            for field in non_vec_fields {
                let val = record
                    .get(*field)
                    .map(json_value_to_string)
                    .unwrap_or_default();
                params.push(val);
            }

            let vec_parts: Vec<String> = vec_fields
                .iter()
                .filter_map(|field| record.get(*field).map(json_value_to_string))
                .collect();
            let vec_input = assemble_vec_input(vec_parts.iter().map(String::as_str));
            params.push(vec_input);

            inserted += stmt.execute(params_from_iter(params.iter()))?;
        }
    }
    tx.commit()?;

    Ok(inserted)
}

fn json_value_to_string(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Number(n) => n.to_string(),
        serde_json::Value::Bool(b) => b.to_string(),
        serde_json::Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn assemble_vec_input<'a>(parts: impl IntoIterator<Item = &'a str>) -> String {
    parts
        .into_iter()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Rebuilds and optimizes the external-content FTS5 table for `doc`.
/// Idempotent: safe to run repeatedly without duplicating FTS entries.
pub fn update_fts_data(
    conn: &Connection,
    doc: &Document,
    progress: Option<&Sender<IngestEvent>>,
) -> Result<usize> {
    let doc_name = &doc.name;
    validate_sql_identifier(doc_name)?;

    if let Some(tx) = progress {
        let _ = tx.send(IngestEvent::FtsStarted {
            doc_name: doc_name.clone(),
        });
    }

    let start = Instant::now();
    conn.execute(
        &format!("insert into fts_{doc_name}(fts_{doc_name}) values('rebuild')"),
        [],
    )?;
    conn.execute(
        &format!("insert into fts_{doc_name}(fts_{doc_name}) values('optimize')"),
        [],
    )?;

    let count: usize =
        conn.query_row(&format!("select count(*) from {doc_name}"), [], |row| {
            row.get(0)
        })?;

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
pub fn update_vec_data(
    conn: &mut Connection,
    doc: &Document,
    base_delay_ms: u64,
    chunk_size: usize,
    concurrency: usize,
    client: &OpenAIClient,
    progress: Option<&Sender<IngestEvent>>,
) -> Result<SyncStatistics> {
    let doc_name = &doc.name;
    validate_sql_identifier(doc_name)?;

    if chunk_size == 0 {
        bail!("chunk_size must be greater than 0");
    }

    let start = Instant::now();

    let embedding_inputs: Vec<(u64, String)> = {
        let mut statement = conn.prepare_cached(&format!(
            "SELECT d.id, d.vec_input
             FROM {doc_name} d
             LEFT JOIN vec_{doc_name} v ON v.row_id = d.id
             WHERE trim(coalesce(d.vec_input, '')) != ''
               AND v.row_id IS NULL"
        ))?;

        let rows = statement.query_map([], |row| {
            let id: u64 = row.get(0)?;
            let input: String = row.get(1)?;
            Ok((id, input))
        })?;

        rows.collect::<Result<Vec<_>, _>>()?
    };

    if embedding_inputs.is_empty() {
        return Ok(SyncStatistics {
            total_inserted: 0,
            average: 0.0,
            time_elapsed: start.elapsed().as_millis(),
        });
    }

    let chunks_queue: VecDeque<(usize, Vec<(u64, String)>)> = embedding_inputs
        .chunks(chunk_size)
        .enumerate()
        .map(|(job_id, chunk)| (job_id, chunk.to_vec()))
        .collect();
    let total_chunks = chunks_queue.len();

    if let Some(tx) = progress {
        let _ = tx.send(IngestEvent::VecStarted {
            doc_name: doc_name.clone(),
            total_rows: embedding_inputs.len(),
            chunks: total_chunks,
            chunk_size,
        });
    }

    let http_client = Arc::new(
        reqwest::blocking::ClientBuilder::new()
            .deflate(true)
            .gzip(true)
            .build()?,
    );

    let queue = Arc::new(Mutex::new(chunks_queue));
    let worker_count = concurrency.max(1).min(total_chunks);

    let (result_tx, result_rx) =
        mpsc::channel::<Result<(Vec<(u64, Vec<f32>)>, u128), String>>();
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
        let http_client = Arc::clone(&http_client);
        let result_tx = result_tx.clone();
        let emb_tx = emb_tx.clone();

        handles.push(std::thread::spawn(move || loop {
            let next_job = {
                let mut guard = queue.lock().expect("work queue mutex poisoned");
                guard.pop_front()
            };

            let Some((job_id, chunk)) = next_job else {
                break;
            };

            let (indices, v_inputs): (Vec<u64>, Vec<String>) = chunk.into_iter().unzip();
            let res = client
                .embed_vector(
                    indices,
                    v_inputs,
                    &http_client,
                    job_id,
                    base_delay_ms,
                    emb_tx.clone(),
                )
                .map_err(|e| format!("chunk {job_id}: {e}"));

            if result_tx.send(res).is_err() {
                break;
            }
        }));
    }

    drop(result_tx);
    drop(emb_tx);

    let insert_sql = format!(
        "INSERT INTO vec_{doc_name}(row_id, vec_input_embedding) VALUES (?, ?)"
    );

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
                        if embedding.len() != DIMENSION {
                            bail!(
                                "Embedding dimension mismatch for row {id}: expected {DIMENSION}, got {}",
                                embedding.len()
                            );
                        }
                        insertions += stmt.execute(rusqlite::params![id, embedding.as_bytes()])?;
                    }
                }
                tx.commit()?;

                total_inserted += insertions;
                acc_time_ms += elapsed;
                succeeded_chunks += 1;
            }
            Err(err_msg) => {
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
        bail!(
            "{} of {} embedding chunk(s) failed ({total_inserted} rows were saved; re-run to resume): {}",
            chunk_errors.len(),
            total_chunks,
            chunk_errors.join("; ")
        );
    }

    let average = if succeeded_chunks > 0 {
        acc_time_ms as f32 / succeeded_chunks as f32
    } else {
        0.0
    };

    Ok(SyncStatistics {
        total_inserted,
        average,
        time_elapsed: start.elapsed().as_millis(),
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
