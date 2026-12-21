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
        let fields = serde_path_to_error::deserialize(&mut de).map_err(|e| {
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

pub fn list_document_summaries(conn: &Connection) -> Result<Vec<DocumentSummary>> {
    ensure_catalog_table(conn).wrap_err("Failed to ensure catalog table")?;

    let mut stmt = conn
        .prepare_cached(
            "SELECT name, fields_json, embedding_model, COALESCE(updated_at, '')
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
                row.get::<_, String>(3)?,
            ))
        })
        .wrap_err("Failed to execute document summary query")?;

    let mut summaries = Vec::new();
    for row in rows {
        let (name, fields_json, embedding_model, updated_at) =
            row.wrap_err("Failed to read catalog row")?;
        validate_sql_identifier(&name)
            .wrap_err_with(|| format!("Invalid document identifier '{name}' in catalog"))?;

        let mut de = serde_json::Deserializer::from_str(&fields_json);
        let fields = serde_path_to_error::deserialize(&mut de).map_err(|e| {
            eyre::eyre!(
                "Corrupt catalog schema for '{name}' at '{}': {}",
                e.path(),
                e.inner()
            )
        })?;

        let row_count = count_table_rows(conn, &name)
            .wrap_err_with(|| format!("Failed to count document rows for '{name}'"))?;
        let fts_count = count_table_rows(conn, &format!("fts_{name}"))
            .wrap_err_with(|| format!("Failed to count FTS rows for '{name}'"))?;
        let vec_count = count_table_rows(conn, &format!("vec_{name}"))
            .wrap_err_with(|| format!("Failed to count vector rows for '{name}'"))?;

        summaries.push(DocumentSummary {
            document: Document { name, fields },
            row_count,
            fts_count,
            vec_count,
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
