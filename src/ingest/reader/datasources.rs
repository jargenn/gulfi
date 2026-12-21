use std::borrow::Borrow;
use std::collections::HashSet;
use std::fs::{File, metadata};
use std::io::{BufReader, Cursor, Read};
use std::path::{Path, PathBuf};

use eyre::{Result, bail, eyre};
use serde::{Deserialize, Deserializer, Serialize};

use crate::ingest::reader::profile::{
    ColumnType, DEFAULT_PROFILE_SAMPLE_ROWS, inspect_inputs,
};
use crate::ingest::sqlite::validate_sql_identifier;

const RESERVED_COLUMNS: &[&str] = &["_gulfi_id", "_gulfi_vec_input"];

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Document {
    #[serde(deserialize_with = "to_lowercase")]
    pub name: String,
    pub fields: Vec<Field>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_name: Option<String>,
    pub vec_input: bool,
    pub unique: bool,
}

impl Field {
    /// Returns the original source header / flattened JSON key for this field.
    pub fn source_key(&self) -> &str {
        self.raw_name.as_deref().unwrap_or(&self.name)
    }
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
    Jsonl,
}

impl Filetype {
    pub fn from_extension(ext: &str) -> Result<Self> {
        match ext.to_ascii_lowercase().as_str() {
            "csv" | "tsv" => Ok(Filetype::Csv),
            "json" => Ok(Filetype::Json),
            "jsonl" | "ndjson" => Ok(Filetype::Jsonl),
            _ => Err(eyre!(
                "Unsupported file extension: .{ext} (expected .csv, .tsv, .json, .jsonl, or .ndjson)"
            )),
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
        bail!(
            "Directory '{}' does not contain any .csv, .tsv, .json, .jsonl, or .ndjson files",
            path.display()
        );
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

/// Infers a `Document` schema from one or more CSV/TSV/JSON/JSONL inputs using the schema
/// profiler, auto-sanitizing headers and validating `embed_cols` (or `"auto"`) and `unique_cols`.
// gulfi[impl model.schema.reject-unknown-embed-cols]
// gulfi[impl model.schema.reject-reserved-names]
pub fn infer_document_from_inputs(
    default_name: &str,
    name_override: Option<&str>,
    inputs: &[ResolvedInput],
    embed_cols: &[String],
    unique_cols: &[String],
    include_cols: &[String],
) -> Result<Document> {
    if inputs.is_empty() {
        bail!("No input files or payloads provided for ingestion");
    }

    if embed_cols.is_empty() {
        bail!("At least one embedding column must be provided via --embed-cols (or use 'auto')");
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

    let profile = inspect_inputs(inputs, DEFAULT_PROFILE_SAMPLE_ROWS)?;
    if profile.columns.is_empty() {
        bail!("Could not infer any columns from the provided input(s)");
    }

    for col in &profile.columns {
        if RESERVED_COLUMNS.contains(&col.name.to_ascii_lowercase().as_str()) {
            bail!(
                "Column '{}' conflicts with an internal Gulfi column name ({RESERVED_COLUMNS:?})",
                col.name
            );
        }
        validate_sql_identifier(&col.name)
            .map_err(|e| eyre!("Invalid column name '{}' in input data: {e}", col.name))?;
    }

    let resolve_col = |query: &str| -> Option<String> {
        let q = query.trim();
        profile
            .columns
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case(q) || c.raw_name.eq_ignore_ascii_case(q))
            .map(|c| c.name.clone())
    };

    let auto_embed =
        embed_cols.len() == 1 && embed_cols[0].trim().eq_ignore_ascii_case("auto");

    let embed_set: HashSet<String> = if auto_embed {
        let suggested: HashSet<String> =
            profile.columns.iter().filter(|c| c.suggested_embed).map(|c| c.name.clone()).collect();
        if !suggested.is_empty() {
            suggested
        } else {
            let fallback: HashSet<String> = profile
                .columns
                .iter()
                .filter(|c| c.col_type == ColumnType::Text)
                .map(|c| c.name.clone())
                .collect();
            if fallback.is_empty() {
                profile.columns.iter().map(|c| c.name.clone()).collect()
            } else {
                fallback
            }
        }
    } else {
        let mut resolved = HashSet::new();
        let mut missing = Vec::new();
        for raw in embed_cols {
            let trimmed = raw.trim();
            if let Some(name) = resolve_col(trimmed) {
                resolved.insert(name);
            } else {
                missing.push(trimmed);
            }
        }
        if !missing.is_empty() {
            let discovered: Vec<&str> = profile.columns.iter().map(|c| c.name.as_str()).collect();
            bail!(
                "Embedding column(s) {missing:?} not found in input data. Discovered columns: {discovered:?}"
            );
        }
        resolved
    };

    let mut unique_set: HashSet<String> = HashSet::new();
    let mut missing_unique = Vec::new();
    for raw in unique_cols {
        let trimmed = raw.trim();
        if let Some(name) = resolve_col(trimmed) {
            unique_set.insert(name);
        } else {
            missing_unique.push(trimmed);
        }
    }
    if !missing_unique.is_empty() {
        let discovered: Vec<&str> = profile.columns.iter().map(|c| c.name.as_str()).collect();
        bail!(
            "Unique column(s) {missing_unique:?} not found in input data. Discovered columns: {discovered:?}"
        );
    }

    let include_set: Option<HashSet<String>> = if include_cols.is_empty() {
        None
    } else {
        let mut resolved = HashSet::new();
        let mut missing_include = Vec::new();
        for raw in include_cols {
            let trimmed = raw.trim();
            if let Some(name) = resolve_col(trimmed) {
                resolved.insert(name);
            } else {
                missing_include.push(trimmed);
            }
        }
        if !missing_include.is_empty() {
            let discovered: Vec<&str> = profile.columns.iter().map(|c| c.name.as_str()).collect();
            bail!(
                "Included column(s) {missing_include:?} not found in input data. Discovered columns: {discovered:?}"
            );
        }
        Some(resolved)
    };

    let fields = profile
        .columns
        .into_iter()
        .filter(|col| {
            include_set.as_ref().is_none_or(|set| {
                set.contains(&col.name)
                    || embed_set.contains(&col.name)
                    || unique_set.contains(&col.name)
            })
        })
        .map(|col| {
            let is_embed = embed_set.contains(&col.name);
            let is_unique = unique_set.contains(&col.name);
            let raw_name = if col.raw_name != col.name { Some(col.raw_name) } else { None };
            Field {
                name: col.name,
                raw_name,
                vec_input: is_embed,
                unique: is_unique,
            }
        })
        .collect();

    Ok(Document { name: doc_name, fields })
}

fn to_lowercase<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    let s = String::deserialize(deserializer)?;
    Ok(s.to_lowercase())
}
