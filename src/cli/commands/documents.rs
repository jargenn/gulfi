use std::path::Path;

use crate::ingest::open_connection;
use eyre::eyre;

use crate::cli::CliError;

// gulfi[impl cli.output.delete-status]
pub fn format_delete_success(doc: &str) -> String {
    format!("  ✓ Deleted document '{doc}' and its tables.")
}

// gulfi[impl cli.output.delete-status]
pub fn format_delete_not_found(doc: &str) -> String {
    format!("No document named '{doc}' exists in the database catalog.")
}

pub fn delete_document<P: AsRef<Path>>(db_path: P, doc: &str) -> Result<(), CliError> {
    let conn = open_connection(db_path)?;
    let deleted = crate::ingest::delete_document(&conn, doc)?;
    if deleted {
        eprintln!("{}", format_delete_success(doc));
        Ok(())
    } else {
        Err(CliError::Other(eyre!("{}", format_delete_not_found(doc))))
    }
}
