use eyre::{Result, WrapErr};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::ingest::reader::Document;
use crate::ingest::sqlite::validate_sql_identifier;

pub const DEFAULT_EMBEDDING_MODEL: &str = "text-embedding-3-small";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DocumentSummary {
    #[serde(flatten)]
    pub document: Document,
    pub row_count: usize,
    pub fts_count: usize,
    pub vec_count: usize,
    pub size_bytes: u64,
    pub embedding_model: String,
    pub updated_at: String,
}

pub fn ensure_catalog_table(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS _gulfi_catalog (
            name            TEXT PRIMARY KEY,
            fields_json     TEXT NOT NULL,
            source_path     TEXT NOT NULL,
            embedding_model TEXT NOT NULL DEFAULT 'text-embedding-3-small',
            embedding_dim   INTEGER NOT NULL DEFAULT 1536,
            created_at      DATETIME DEFAULT CURRENT_TIMESTAMP,
            updated_at      DATETIME DEFAULT CURRENT_TIMESTAMP
        );",
    )?;
    Ok(())
}

pub fn upsert_document(
    conn: &Connection,
    doc: &Document,
    source_label: &str,
    embedding_model: &str,
    embedding_dim: usize,
) -> Result<()> {
    validate_sql_identifier(&doc.name)?;
    ensure_catalog_table(conn)?;

    let fields_json = serde_json::to_string(&doc.fields)?;
    conn.execute(
        "INSERT INTO _gulfi_catalog (name, fields_json, source_path, embedding_model, embedding_dim, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, CURRENT_TIMESTAMP)
         ON CONFLICT(name) DO UPDATE SET
            fields_json     = excluded.fields_json,
            source_path     = excluded.source_path,
            embedding_model = excluded.embedding_model,
            embedding_dim   = excluded.embedding_dim,
            updated_at      = CURRENT_TIMESTAMP",
        params![
            doc.name,
            fields_json,
            source_label,
            embedding_model,
            embedding_dim as i64,
        ],
    )?;

    Ok(())
}

pub fn list_documents(conn: &Connection) -> Result<Vec<Document>> {
    ensure_catalog_table(conn)?;

    let mut stmt =
        conn.prepare_cached("SELECT name, fields_json FROM _gulfi_catalog ORDER BY name ASC")?;
    let rows = stmt.query_map([], |row| {
        let name: String = row.get(0)?;
        let fields_json: String = row.get(1)?;
        Ok((name, fields_json))
    })?;

    let mut docs = Vec::new();
    for row in rows {
        let (name, fields_json) = row?;
        let mut de = serde_json::Deserializer::from_str(&fields_json);
        let fields: Vec<crate::ingest::reader::Field> =
            serde_path_to_error::deserialize(&mut de).map_err(|e| {
            eyre::eyre!(
                "Corrupt catalog schema for '{name}' at '{}': {}",
                e.path(),
                e.inner()
            )
        })?;
        docs.push(Document { name, fields });
    }

    Ok(docs)
}

fn count_table_rows(conn: &Connection, table: &str) -> Result<usize> {
    let exists = conn
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type IN ('table', 'view') AND name = ?1 LIMIT 1",
            [table],
            |_| Ok(()),
        )
        .optional()
        .wrap_err_with(|| format!("Failed to check existence of table '{table}'"))?
        .is_some();

    if !exists {
        return Ok(0);
    }

    let count: i64 = conn
        .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| row.get(0))
        .wrap_err_with(|| format!("Failed to count rows in table '{table}'"))?;

    Ok(usize::try_from(count).unwrap_or(0))
}

fn estimate_document_size_bytes(
    conn: &Connection,
    name: &str,
    fields: &[crate::ingest::reader::Field],
    row_count: usize,
    vec_count: usize,
    embedding_dim: usize,
) -> u64 {
    let mut total = 0u64;

    if !fields.is_empty() && row_count > 0 {
        let len_expr = fields
            .iter()
            .map(|f| format!("COALESCE(LENGTH(CAST(\"{}\" AS BLOB)), 0)", f.name))
            .collect::<Vec<_>>()
            .join(" + ");
        let sql = format!(
            "SELECT COUNT(*), COALESCE(SUM({len_expr} + COALESCE(LENGTH(CAST(_gulfi_vec_input AS BLOB)), 0)), 0) \
             FROM (SELECT * FROM {name} LIMIT 200)"
        );
        if let Ok((sampled, sample_bytes)) =
            conn.query_row(&sql, [], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)))
            && sampled > 0
            && sample_bytes > 0
        {
            let avg = (sample_bytes as f64) / (sampled as f64);
            total = total.saturating_add((avg * (row_count as f64)).round() as u64);
        }
    }

    if vec_count > 0 {
        let bytes_per_vec = (embedding_dim.max(1) as u64).saturating_mul(4).saturating_add(64);
        total = total.saturating_add((vec_count as u64).saturating_mul(bytes_per_vec));
    }

    total
}

fn count_fts_rows(conn: &Connection, name: &str) -> Result<usize> {
    let docsize_table = format!("fts_{name}_docsize");
    let has_docsize = conn
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1 LIMIT 1",
            [&docsize_table],
            |_| Ok(()),
        )
        .optional()
        .wrap_err_with(|| format!("Failed to check FTS docsize table '{docsize_table}'"))?
        .is_some();

    if has_docsize {
        count_table_rows(conn, &docsize_table)
    } else {
        count_table_rows(conn, &format!("fts_{name}"))
    }
}

pub fn list_document_summaries(conn: &Connection) -> Result<Vec<DocumentSummary>> {
    ensure_catalog_table(conn).wrap_err("Failed to ensure catalog table")?;

    let mut stmt = conn
        .prepare_cached(
            "SELECT name, fields_json, embedding_model, COALESCE(embedding_dim, 1536), COALESCE(updated_at, '')
             FROM _gulfi_catalog
             ORDER BY name ASC",
        )
        .wrap_err("Failed to prepare document summary query")?;

    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, String>(4)?,
            ))
        })
        .wrap_err("Failed to execute document summary query")?;

    let mut summaries = Vec::new();
    for row in rows {
        let (name, fields_json, embedding_model, embedding_dim_raw, updated_at) =
            row.wrap_err("Failed to read catalog row")?;
        let embedding_dim = usize::try_from(embedding_dim_raw).unwrap_or(1536);
        validate_sql_identifier(&name)
            .wrap_err_with(|| format!("Invalid document identifier '{name}' in catalog"))?;

        let mut de = serde_json::Deserializer::from_str(&fields_json);
        let fields: Vec<crate::ingest::reader::Field> =
            serde_path_to_error::deserialize(&mut de).map_err(|e| {
            eyre::eyre!(
                "Corrupt catalog schema for '{name}' at '{}': {}",
                e.path(),
                e.inner()
            )
        })?;

        let row_count = count_table_rows(conn, &name)
            .wrap_err_with(|| format!("Failed to count document rows for '{name}'"))?;
        let fts_count = count_fts_rows(conn, &name)
            .wrap_err_with(|| format!("Failed to count FTS rows for '{name}'"))?;
        let vec_count = count_table_rows(conn, &format!("vec_{name}"))
            .wrap_err_with(|| format!("Failed to count vector rows for '{name}'"))?;
        let size_bytes =
            estimate_document_size_bytes(conn, &name, &fields, row_count, vec_count, embedding_dim);

        summaries.push(DocumentSummary {
            document: Document { name, fields },
            row_count,
            fts_count,
            vec_count,
            size_bytes,
            embedding_model,
            updated_at,
        });
    }

    Ok(summaries)
}

pub fn get_document(conn: &Connection, name: &str) -> Result<Option<Document>> {
    ensure_catalog_table(conn)?;

    let mut stmt =
        conn.prepare_cached("SELECT name, fields_json FROM _gulfi_catalog WHERE name = lower(?1)")?;
    let row: Option<(String, String)> =
        stmt.query_row([name], |row| Ok((row.get(0)?, row.get(1)?))).optional()?;

    match row {
        Some((doc_name, fields_json)) => {
            let mut de = serde_json::Deserializer::from_str(&fields_json);
            let fields = serde_path_to_error::deserialize(&mut de).map_err(|e| {
                eyre::eyre!(
                    "Corrupt catalog schema for '{doc_name}' at '{}': {}",
                    e.path(),
                    e.inner()
                )
            })?;
            Ok(Some(Document { name: doc_name, fields }))
        }
        None => Ok(None),
    }
}

pub fn document_exists(conn: &Connection, name: &str) -> Result<bool> {
    ensure_catalog_table(conn)?;

    let mut stmt =
        conn.prepare_cached("SELECT 1 FROM _gulfi_catalog WHERE name = lower(?1) LIMIT 1")?;
    let exists = stmt.query_row([name], |_| Ok(())).optional()?.is_some();
    Ok(exists)
}

/// Drops the document's SQLite tables (`{name}`, `fts_{name}`, `vec_{name}`, and any legacy `{name}_raw`)
/// and removes its entry from `_gulfi_catalog`. Returns `true` if the document existed in the catalog.
// gulfi[impl model.catalog.crud-drop-tables]
pub fn delete_document(conn: &Connection, name: &str) -> Result<bool> {
    let normalized = name.trim().to_ascii_lowercase();
    validate_sql_identifier(&normalized)?;
    ensure_catalog_table(conn)?;

    conn.execute_batch(&format!(
        "DROP TABLE IF EXISTS vec_{normalized};
         DROP TABLE IF EXISTS fts_{normalized};
         DROP TABLE IF EXISTS {normalized}_raw;
         DROP TABLE IF EXISTS {normalized};"
    ))?;

    let removed =
        conn.execute("DELETE FROM _gulfi_catalog WHERE name = ?1", params![normalized])?;

    Ok(removed > 0)
}
