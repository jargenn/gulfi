use std::io::IsTerminal;
use std::path::Path;

use gulfi_ingest::{Document, list_documents, spawn_vec_connection};

use crate::{CliError, MessageFormat};

pub fn format_documents_pretty(documents: &[Document]) -> String {
    if documents.is_empty() {
        return "No documents found in catalog.".to_owned();
    }

    documents
        .iter()
        .map(|doc| {
            let fields: Vec<String> = doc
                .fields
                .iter()
                .map(|f| {
                    let mut flags = Vec::new();
                    if f.vec_input {
                        flags.push("embed");
                    }
                    if f.unique {
                        flags.push("unique");
                    }
                    if flags.is_empty() {
                        f.name.clone()
                    } else {
                        format!("{} [{}]", f.name, flags.join(", "))
                    }
                })
                .collect();
            format!("{}: {}", doc.name, fields.join(", "))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn format_documents_json(documents: &[Document]) -> Result<String, serde_json::Error> {
    serde_json::to_string(documents)
}

pub fn handle<P: AsRef<Path>>(
    db_path: P,
    message_format: MessageFormat,
) -> Result<(), CliError> {
    let conn = spawn_vec_connection(db_path)?;
    let documents = list_documents(&conn)?;

    let emit_json = matches!(message_format, MessageFormat::Json)
        || !std::io::stdout().is_terminal();

    if emit_json {
        println!("{}", format_documents_json(&documents)?);
    } else {
        println!("{}", format_documents_pretty(&documents));
    }
    Ok(())
}
