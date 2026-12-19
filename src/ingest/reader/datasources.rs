use std::borrow::Borrow;
use std::collections::HashSet;
use std::fs::{File, metadata};
use std::io::{BufReader, Cursor, Read};
use std::path::{Path, PathBuf};

use eyre::{Result, bail, eyre};
use serde::{Deserialize, Deserializer, Serialize};

use crate::ingest::sqlite::validate_sql_identifier;

const RESERVED_COLUMNS: &[&str] = &["id", "vec_input"];

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Document {
    #[serde(deserialize_with = "to_lowercase")]
    pub name: String,
    pub fields: Vec<Field>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub vec_input: bool,
    pub unique: bool,
}

impl AsRef<str> for Field {
    fn as_ref(&self) -> &str {
        &self.name
    }
}

impl Borrow<str> for Field {
    fn borrow(&self) -> &str {
        &self.name
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Filetype {
    Csv,
    Json,
}

impl Filetype {
    pub fn from_extension(ext: &str) -> Result<Self> {
        match ext.to_ascii_lowercase().as_str() {
            "csv" => Ok(Filetype::Csv),
            "json" => Ok(Filetype::Json),
            _ => Err(eyre!("Unsupported file extension: .{ext} (expected .csv or .json)")),
        }
    }

    pub fn from_path(path: &Path) -> Result<Self> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .ok_or_else(|| eyre!("File '{}' has no valid extension", path.display()))?;
        Self::from_extension(ext)
    }
}

/// An in-memory CSV or JSON payload (for example, from an HTTP upload).
#[derive(Debug, Clone)]
pub struct NamedBytes {
    pub name: String,
    pub filetype: Filetype,
    pub data: Vec<u8>,
}

/// A single resolved ingestion input, backed either by a file on disk or by in-memory bytes.
#[derive(Debug, Clone)]
pub enum ResolvedInput {
    File { path: PathBuf, filetype: Filetype },
    Bytes(NamedBytes),
}

pub enum InputReader<'a> {
    File(BufReader<File>),
    Bytes(Cursor<&'a [u8]>),
}

impl Read for InputReader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            InputReader::File(reader) => reader.read(buf),
            InputReader::Bytes(cursor) => cursor.read(buf),
        }
    }
}

impl ResolvedInput {
    pub fn label(&self) -> String {
        match self {
            ResolvedInput::File { path, .. } => path.display().to_string(),
            ResolvedInput::Bytes(b) => b.name.clone(),
        }
    }

    pub fn filetype(&self) -> Filetype {
        match self {
            ResolvedInput::File { filetype, .. } => *filetype,
            ResolvedInput::Bytes(b) => b.filetype,
        }
    }

    pub fn open_reader(&self) -> Result<InputReader<'_>> {
        match self {
            ResolvedInput::File { path, .. } => {
                let file = File::open(path)?;
                Ok(InputReader::File(BufReader::new(file)))
            }
            ResolvedInput::Bytes(b) => Ok(InputReader::Bytes(Cursor::new(b.data.as_slice()))),
        }
    }
}

/// Discovers CSV/JSON files from a single file path or a directory path.
pub fn discover_sources(path: &Path) -> Result<Vec<(PathBuf, Filetype)>> {
    let meta = metadata(path)
        .map_err(|err| eyre!("Source path '{}' is not accessible: {err}", path.display()))?;

    if meta.is_file() {
        let filetype = Filetype::from_path(path)?;
        return Ok(vec![(path.to_path_buf(), filetype)]);
    }

    if !meta.is_dir() {
        bail!("Source path '{}' is neither a file nor a directory", path.display());
    }

    let mut datasources = Vec::new();
    for entry in std::fs::read_dir(path)? {
        let entry_path = entry?.path();
        if entry_path.is_file()
            && let Some(ext) = entry_path.extension().and_then(|e| e.to_str())
            && let Ok(filetype) = Filetype::from_extension(ext)
        {
            datasources.push((entry_path, filetype));
        }
    }

    datasources.sort_by(|(a, _), (b, _)| a.cmp(b));

    if datasources.is_empty() {
        bail!("Directory '{}' does not contain any .csv or .json files", path.display());
    }

    Ok(datasources)
}

/// Sanitizes an arbitrary filename or folder name into a lowercase SQL-friendly identifier.
pub fn sanitize_identifier(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_underscore = false;

    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_underscore = false;
        } else if !prev_underscore && !out.is_empty() {
            out.push('_');
            prev_underscore = true;
        }
    }

    while out.ends_with('_') {
        out.pop();
    }

    out
}

/// Infers a `Document` schema from one or more CSV/JSON inputs and validates
/// `embed_cols` and `unique_cols` against the discovered columns.
pub fn infer_document_from_inputs(
    default_name: &str,
    name_override: Option<&str>,
    inputs: &[ResolvedInput],
    embed_cols: &[String],
    unique_cols: &[String],
) -> Result<Document> {
    if inputs.is_empty() {
        bail!("No input files or payloads provided for ingestion");
    }

    if embed_cols.is_empty() {
        bail!("At least one embedding column must be provided via --embed-cols");
    }

    let doc_name = match name_override {
        Some(custom) => custom.trim().to_ascii_lowercase(),
        None => sanitize_identifier(default_name),
    };
    validate_sql_identifier(&doc_name).map_err(|e| {
        eyre!(
            "Invalid document name '{doc_name}': {e}. Use --name to specify a valid SQL identifier."
        )
    })?;

    let mut columns: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    for input in inputs {
        let input_cols = extract_columns(input)?;
        for col in input_cols {
            if seen.insert(col.clone()) {
                columns.push(col);
            }
        }
    }

    if columns.is_empty() {
        bail!("Could not infer any columns from the provided input(s)");
    }

    for col in &columns {
        if RESERVED_COLUMNS.contains(&col.to_ascii_lowercase().as_str()) {
            bail!(
                "Column '{col}' conflicts with an internal Gulfi column name ({RESERVED_COLUMNS:?})"
            );
        }
        validate_sql_identifier(col)
            .map_err(|e| eyre!("Invalid column name '{col}' in input data: {e}"))?;
    }

    let embed_set: HashSet<&str> = embed_cols.iter().map(|s| s.trim()).collect();
    let unique_set: HashSet<&str> = unique_cols.iter().map(|s| s.trim()).collect();

    let missing_embed: Vec<&str> =
        embed_set.iter().copied().filter(|col| !seen.contains(*col)).collect();
    if !missing_embed.is_empty() {
        bail!(
            "Embedding column(s) {missing_embed:?} not found in input data. Discovered columns: {columns:?}"
        );
    }

    let missing_unique: Vec<&str> =
        unique_set.iter().copied().filter(|col| !seen.contains(*col)).collect();
    if !missing_unique.is_empty() {
        bail!(
            "Unique column(s) {missing_unique:?} not found in input data. Discovered columns: {columns:?}"
        );
    }

    let overlap: Vec<&str> =
        unique_set.iter().copied().filter(|col| embed_set.contains(*col)).collect();
    if !overlap.is_empty() {
        bail!(
            "Column(s) {overlap:?} cannot be both embedded (--embed-cols) and unique (--unique-cols)"
        );
    }

    let fields = columns
        .into_iter()
        .map(|name| {
            let is_embed = embed_set.contains(name.as_str());
            let is_unique = unique_set.contains(name.as_str());
            Field { name, vec_input: is_embed, unique: is_unique }
        })
        .collect();

    Ok(Document { name: doc_name, fields })
}

fn extract_columns(input: &ResolvedInput) -> Result<Vec<String>> {
    match input.filetype() {
        Filetype::Csv => {
            let reader = input.open_reader()?;
            let mut csv_reader = csv::ReaderBuilder::new()
                .flexible(true)
                .trim(csv::Trim::All)
                .has_headers(true)
                .quote(b'"')
                .from_reader(reader);

            let headers = csv_reader
                .headers()?
                .iter()
                .map(|h| h.trim().to_owned())
                .filter(|h| !h.is_empty())
                .collect();
            Ok(headers)
        }
        Filetype::Json => {
            let reader = input.open_reader()?;
            let mut de = serde_json::Deserializer::from_reader(reader);
            let data: Vec<serde_json::Value> =
                serde_path_to_error::deserialize(&mut de).map_err(|e| {
                    eyre!(
                        "Failed to parse JSON input '{}' at '{}': {}",
                        input.label(),
                        e.path(),
                        e.inner()
                    )
                })?;
            let mut cols = Vec::new();
            let mut seen = HashSet::new();

            for item in &data {
                let obj = item.as_object().ok_or_else(|| {
                    eyre!("JSON input '{}' must be an array of JSON objects", input.label())
                })?;
                for key in obj.keys() {
                    if seen.insert(key.clone()) {
                        cols.push(key.clone());
                    }
                }
            }

            Ok(cols)
        }
    }
}

fn to_lowercase<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    let s = String::deserialize(deserializer)?;
    Ok(s.to_lowercase())
}
