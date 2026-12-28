use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{BufRead, BufReader, Read};

use eyre::{Result, WrapErr, bail, eyre};
use serde::{Deserialize, Serialize};

use crate::ingest::reader::datasources::{Filetype, ResolvedInput, sanitize_identifier};

pub const DEFAULT_PROFILE_SAMPLE_ROWS: usize = 500;
const MAX_SAMPLE_VALUES: usize = 3;
const MAX_SAMPLE_CHARS: usize = 80;

/// Inferred logical type for a discovered column (used for preview hints and embed heuristics).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum ColumnType {
    Integer,
    Real,
    Boolean,
    Date,
    #[default]
    Text,
}

/// Statistics and heuristics for a single discovered column.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ColumnProfile {
    /// Original header or flattened JSON key in the source file(s).
    pub raw_name: String,
    /// Sanitized, deduplicated SQL-safe column identifier.
    pub name: String,
    pub col_type: ColumnType,
    pub non_null_count: usize,
    pub distinct_count: usize,
    pub avg_chars: f32,
    pub avg_words: f32,
    pub samples: Vec<String>,
    /// Heuristic recommendation: `true` for prose-like text columns suitable for embedding.
    pub suggested_embed: bool,
    /// Heuristic recommendation: `true` for short, 100%-unique identifier columns.
    pub suggested_unique: bool,
}

/// Result of profiling one or more ingestion inputs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct SchemaProfile {
    pub sampled_rows: usize,
    pub columns: Vec<ColumnProfile>,
}

/// Formats a `csv::Error` with filename, detected delimiter, line/record/byte location,
/// and an actionable hint (e.g. non-UTF-8 / Latin-1 encoding or unescaped quotes).
pub fn format_csv_error(label: &str, delimiter: u8, err: &csv::Error) -> eyre::Report {
    let delim_display = match delimiter {
        b'\t' => "\\t".to_owned(),
        other => format!("'{}'", other as char),
    };
    let loc = err
        .position()
        .map(|p| format!(" at line {}, record {} (byte {})", p.line(), p.record(), p.byte()))
        .unwrap_or_default();

    let detail = match err.kind() {
        csv::ErrorKind::Utf8 { err: utf8_err, .. } => format!(
            "invalid UTF-8 in column {} (byte offset {}): the file may be encoded in Latin-1/Windows-1252 instead of UTF-8",
            utf8_err.field() + 1,
            utf8_err.valid_up_to()
        ),
        csv::ErrorKind::UnequalLengths { expected_len, len, .. } => format!(
            "expected {expected_len} columns but found {len} (check unescaped quotes or delimiter)"
        ),
        csv::ErrorKind::Io(io_err) => format!("I/O error: {io_err}"),
        _ => err.to_string(),
    };

    eyre!("CSV error in '{label}' (delimiter {delim_display}){loc}: {detail}")
}

fn format_json_path_suffix(path: Option<&str>) -> String {
    match path {
        Some(p) if !p.is_empty() && p != "." => format!(" at '{p}'"),
        _ => String::new(),
    }
}

/// Structured error for JSON and JSONL/NDJSON ingestion failures, capturing file context,
/// `serde_path_to_error` field paths, and line/column locations.
#[derive(Debug, thiserror::Error)]
pub enum JsonIngestError {
    #[error(
        "JSON input '{label}' starts with a JSON object ({{...}}) instead of an array ([{{...}}]). Wrap records in a JSON array or use .jsonl (one JSON object per line)."
    )]
    ObjectInsteadOfArray { label: String },

    #[error("JSON input '{label}' must be an array of JSON objects ([{{...}}]): {source}")]
    ExpectedArray {
        label: String,
        #[source]
        source: serde_json::Error,
    },

    #[error("JSON input '{label}' must be an array of JSON objects")]
    NonObjectElement { label: String },

    #[error(
        "Failed to parse JSON input '{label}'{path_suffix} (line {line}, column {column}): {source}",
        path_suffix = format_json_path_suffix(.path.as_deref())
    )]
    JsonSyntax {
        label: String,
        path: Option<String>,
        line: usize,
        column: usize,
        #[source]
        source: serde_json::Error,
    },

    #[error(
        "Failed to parse JSONL '{label}' line {line}{path_suffix} (column {column}): {source}",
        path_suffix = format_json_path_suffix(.path.as_deref())
    )]
    JsonlSyntax {
        label: String,
        line: usize,
        path: Option<String>,
        column: usize,
        #[source]
        source: serde_json::Error,
    },

    #[error("JSONL input '{label}' line {line} must be a JSON object")]
    JsonlNonObject { label: String, line: usize },
}

impl JsonIngestError {
    pub fn from_path_error(
        label: impl Into<String>,
        err: serde_path_to_error::Error<serde_json::Error>,
    ) -> Self {
        let label = label.into();
        let raw_path = err.path().to_string();
        let path = (!raw_path.is_empty() && raw_path != ".").then_some(raw_path);
        let source = err.into_inner();
        let raw_detail = source.to_string();

        if path.is_none() && raw_detail.contains("invalid type: map, expected a sequence") {
            return Self::ObjectInsteadOfArray { label };
        }
        if path.is_none() && raw_detail.contains("expected a sequence") {
            return Self::ExpectedArray { label, source };
        }

        let line = source.line();
        let column = source.column();
        Self::JsonSyntax { label, path, line, column, source }
    }

    pub fn from_jsonl_path_error(
        label: impl Into<String>,
        line: usize,
        err: serde_path_to_error::Error<serde_json::Error>,
    ) -> Self {
        let label = label.into();
        let raw_path = err.path().to_string();
        let path = (!raw_path.is_empty() && raw_path != ".").then_some(raw_path);
        let source = err.into_inner();
        let column = source.column();
        Self::JsonlSyntax { label, line, path, column, source }
    }
}

/// Sniffs the most likely CSV delimiter (`,`, `;`, or `\t`) from the first few lines.
pub fn sniff_csv_delimiter(sample: &[u8]) -> u8 {
    let text = String::from_utf8_lossy(sample);
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).take(10).collect();
    if lines.is_empty() {
        return b',';
    }

    let candidates = *b",;\t";
    let mut best_delim = b',';
    let mut best_score: i64 = -1;

    for delim in candidates {
        let counts: Vec<usize> = lines.iter().map(|line| count_unquoted(line, delim)).collect();
        let first = counts[0];
        if first == 0 {
            continue;
        }
        let consistent = counts.iter().all(|&c| c == first);
        let score = if consistent {
            (first as i64) * 100 + 50
        } else {
            let min_c = counts.iter().copied().min().unwrap_or(0);
            (min_c as i64) * 10
        };
        if score > best_score {
            best_score = score;
            best_delim = delim;
        }
    }

    best_delim
}

fn count_unquoted(line: &str, delim: u8) -> usize {
    let mut in_quotes = false;
    let mut count = 0usize;
    for b in line.bytes() {
        if b == b'"' {
            in_quotes = !in_quotes;
        } else if b == delim && !in_quotes {
            count += 1;
        }
    }
    count
}

/// Flattens a JSON object into `(key, string_value)` pairs, joining nested object keys with `.`.
/// Arrays of primitives are joined with `", "`; other nested values fall back to compact JSON.
pub fn flatten_json_object(
    obj: &serde_json::Map<String, serde_json::Value>,
) -> Vec<(String, String)> {
    let mut out = Vec::new();
    flatten_into(obj, "", &mut out);
    out
}

fn flatten_into(
    obj: &serde_json::Map<String, serde_json::Value>,
    prefix: &str,
    out: &mut Vec<(String, String)>,
) {
    for (key, value) in obj {
        let full_key = if prefix.is_empty() { key.clone() } else { format!("{prefix}.{key}") };

        match value {
            serde_json::Value::Object(nested) if !nested.is_empty() => {
                flatten_into(nested, &full_key, out);
            }
            serde_json::Value::Object(_) | serde_json::Value::Null => {
                out.push((full_key, String::new()));
            }
            serde_json::Value::String(s) => out.push((full_key, s.clone())),
            serde_json::Value::Number(n) => out.push((full_key, n.to_string())),
            serde_json::Value::Bool(b) => out.push((full_key, b.to_string())),
            serde_json::Value::Array(arr) => {
                let all_primitive = arr.iter().all(|v| {
                    matches!(
                        v,
                        serde_json::Value::String(_)
                            | serde_json::Value::Number(_)
                            | serde_json::Value::Bool(_)
                    )
                });
                let rendered = if all_primitive {
                    arr.iter()
                        .map(|v| match v {
                            serde_json::Value::String(s) => s.clone(),
                            serde_json::Value::Number(n) => n.to_string(),
                            serde_json::Value::Bool(b) => b.to_string(),
                            _ => String::new(),
                        })
                        .collect::<Vec<_>>()
                        .join(", ")
                } else {
                    value.to_string()
                };
                out.push((full_key, rendered));
            }
        }
    }
}

/// Converts an arbitrary raw column header into a unique, SQL-safe lowercase identifier.
pub fn sanitize_column_name(raw: &str, used: &mut HashSet<String>) -> String {
    let mut base = sanitize_identifier(raw);
    if base.is_empty() {
        base.push_str("col");
    }
    if base.as_bytes()[0].is_ascii_digit() {
        base.insert_str(0, "col_");
    }
    if is_reserved_or_sql_keyword(&base) {
        base.push_str("_col");
    }

    if used.insert(base.clone()) {
        return base;
    }

    let mut suffix = 2usize;
    loop {
        let candidate = format!("{base}_{suffix}");
        if used.insert(candidate.clone()) {
            return candidate;
        }
        suffix += 1;
    }
}

fn is_reserved_or_sql_keyword(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "_GULFI_ID"
            | "_GULFI_VEC_INPUT"
            | "SELECT"
            | "DROP"
            | "DELETE"
            | "UPDATE"
            | "INSERT"
            | "TABLE"
            | "FROM"
            | "WHERE"
            | "CREATE"
            | "ALTER"
            | "INDEX"
            | "TRIGGER"
            | "VIRTUAL"
            | "VALUES"
    )
}

#[derive(Default)]
struct ColumnAccumulator {
    non_null_count: usize,
    distinct: HashSet<String>,
    total_chars: usize,
    total_words: usize,
    samples: Vec<String>,
    all_int: bool,
    all_real: bool,
    all_bool: bool,
    all_date: bool,
    identifier_like_count: usize,
}

impl ColumnAccumulator {
    fn new() -> Self {
        Self { all_int: true, all_real: true, all_bool: true, all_date: true, ..Default::default() }
    }

    fn observe(&mut self, raw_value: &str) {
        let trimmed = raw_value.trim();
        if trimmed.is_empty() {
            return;
        }

        self.non_null_count += 1;
        self.total_chars += trimmed.chars().count();
        self.total_words += trimmed.split_whitespace().count();

        if self.distinct.len() <= DEFAULT_PROFILE_SAMPLE_ROWS {
            self.distinct.insert(trimmed.to_owned());
        }

        if self.samples.len() < MAX_SAMPLE_VALUES {
            let truncated = if trimmed.chars().count() > MAX_SAMPLE_CHARS {
                let mut s: String = trimmed.chars().take(MAX_SAMPLE_CHARS).collect();
                s.push('…');
                s
            } else {
                trimmed.to_owned()
            };
            if !self.samples.contains(&truncated) {
                self.samples.push(truncated);
            }
        }

        if self.all_int && trimmed.parse::<i64>().is_err() {
            self.all_int = false;
        }
        if self.all_real && trimmed.parse::<f64>().is_err() {
            self.all_real = false;
        }
        if self.all_bool
            && !matches!(
                trimmed.to_ascii_lowercase().as_str(),
                "true" | "false" | "0" | "1" | "yes" | "no"
            )
        {
            self.all_bool = false;
        }
        if self.all_date && !looks_like_date(trimmed) {
            self.all_date = false;
        }
        if looks_like_url_email_or_uuid(trimmed) {
            self.identifier_like_count += 1;
        }
    }

    fn finalize(self, raw_name: String, name: String) -> ColumnProfile {
        let col_type = if self.non_null_count == 0 {
            ColumnType::Text
        } else if self.all_int {
            ColumnType::Integer
        } else if self.all_real {
            ColumnType::Real
        } else if self.all_bool {
            ColumnType::Boolean
        } else if self.all_date {
            ColumnType::Date
        } else {
            ColumnType::Text
        };

        let avg_chars = if self.non_null_count == 0 {
            0.0
        } else {
            self.total_chars as f32 / self.non_null_count as f32
        };
        let avg_words = if self.non_null_count == 0 {
            0.0
        } else {
            self.total_words as f32 / self.non_null_count as f32
        };
        let distinct_count = self.distinct.len();
        let mostly_identifier_like = self.non_null_count > 0
            && (self.identifier_like_count as f32 / self.non_null_count as f32) >= 0.5;

        let suggested_embed = col_type == ColumnType::Text
            && self.non_null_count > 0
            && !mostly_identifier_like
            && (avg_words >= 3.0 || avg_chars >= 20.0);

        let suggested_unique = self.non_null_count > 0
            && distinct_count == self.non_null_count
            && avg_chars <= 64.0
            && !suggested_embed;

        ColumnProfile {
            raw_name,
            name,
            col_type,
            non_null_count: self.non_null_count,
            distinct_count,
            avg_chars,
            avg_words,
            samples: self.samples,
            suggested_embed,
            suggested_unique,
        }
    }
}

fn looks_like_date(s: &str) -> bool {
    let bytes = s.as_bytes();
    // Matches YYYY-MM-DD or YYYY-MM-DDTHH:MM:SS... / YYYY-MM-DD HH:MM:SS...
    if bytes.len() < 10 {
        return false;
    }
    bytes[0..4].iter().all(u8::is_ascii_digit)
        && (bytes[4] == b'-' || bytes[4] == b'/')
        && bytes[5..7].iter().all(u8::is_ascii_digit)
        && bytes[7] == bytes[4]
        && bytes[8..10].iter().all(u8::is_ascii_digit)
}

fn looks_like_url_email_or_uuid(s: &str) -> bool {
    if s.contains(char::is_whitespace) {
        return false;
    }
    if s.starts_with("http://") || s.starts_with("https://") {
        return true;
    }
    if let Some((_, domain)) = s.split_once('@')
        && domain.contains('.')
    {
        return true;
    }
    // UUID: 8-4-4-4-12 hex chars
    s.len() == 36
        && s.as_bytes()[8] == b'-'
        && s.as_bytes()[13] == b'-'
        && s.as_bytes()[18] == b'-'
        && s.as_bytes()[23] == b'-'
        && s.bytes()
            .enumerate()
            .all(|(i, b)| matches!(i, 8 | 13 | 18 | 23) || b.is_ascii_hexdigit())
}

fn observe_row(
    column_order: &mut Vec<String>,
    accumulators: &mut HashMap<String, ColumnAccumulator>,
    pairs: Vec<(String, String)>,
) {
    for (raw_key, val) in pairs {
        if !accumulators.contains_key(&raw_key) {
            column_order.push(raw_key.clone());
            accumulators.insert(raw_key.clone(), ColumnAccumulator::new());
        }
        if let Some(acc) = accumulators.get_mut(&raw_key) {
            acc.observe(&val);
        }
    }
}

/// Inspects up to `sample_rows` across `inputs` (CSV, JSON array, or JSONL/NDJSON) and returns
/// per-column inferred types, statistics, samples, and embedding/unique suggestions.
// gulfi[impl model.profile.csv-delimiter-and-jsonl]
pub fn inspect_inputs(inputs: &[ResolvedInput], max_sample_rows: usize) -> Result<SchemaProfile> {
    if inputs.is_empty() {
        bail!("No input files or payloads provided to inspect");
    }

    let max_rows = max_sample_rows.max(1);
    let mut column_order: Vec<String> = Vec::new();
    let mut accumulators: HashMap<String, ColumnAccumulator> = HashMap::new();
    let mut sampled_rows = 0usize;

    for input in inputs {
        if sampled_rows >= max_rows {
            break;
        }
        let remaining = max_rows - sampled_rows;

        match input.filetype() {
            Filetype::Csv => {
                let mut sample_buf = vec![0u8; 8192];
                let n = {
                    let mut r = input.open_reader().wrap_err_with(|| {
                        format!("Failed to open CSV '{}' for sniffing", input.label())
                    })?;
                    r.read(&mut sample_buf).wrap_err_with(|| {
                        format!("Failed to read CSV sample from '{}'", input.label())
                    })?
                };
                let delimiter = sniff_csv_delimiter(&sample_buf[..n]);

                let reader = input.open_reader().wrap_err_with(|| {
                    format!("Failed to open CSV '{}' for profiling", input.label())
                })?;
                let mut csv_reader = csv::ReaderBuilder::new()
                    .delimiter(delimiter)
                    .flexible(true)
                    .trim(csv::Trim::All)
                    .has_headers(true)
                    .quote(b'"')
                    .from_reader(reader);

                let headers: Vec<String> = csv_reader
                    .headers()
                    .map_err(|e| format_csv_error(&input.label(), delimiter, &e))?
                    .iter()
                    .enumerate()
                    .map(|(i, h)| {
                        let trimmed = h.trim();
                        if i == 0 {
                            trimmed.trim_start_matches('\u{feff}').to_owned()
                        } else {
                            trimmed.to_owned()
                        }
                    })
                    .collect();

                for h in &headers {
                    if !h.is_empty() && !accumulators.contains_key(h) {
                        column_order.push(h.clone());
                        accumulators.insert(h.clone(), ColumnAccumulator::new());
                    }
                }

                for record in csv_reader.records().take(remaining) {
                    let record =
                        record.map_err(|e| format_csv_error(&input.label(), delimiter, &e))?;
                    let pairs: Vec<(String, String)> = headers
                        .iter()
                        .enumerate()
                        .filter(|(_, h)| !h.is_empty())
                        .map(|(i, h)| (h.clone(), record.get(i).unwrap_or("").to_owned()))
                        .collect();
                    observe_row(&mut column_order, &mut accumulators, pairs);
                    sampled_rows += 1;
                }
            }
            Filetype::Json => {
                let reader = input.open_reader().wrap_err_with(|| {
                    format!("Failed to open JSON '{}' for profiling", input.label())
                })?;
                let mut de = serde_json::Deserializer::from_reader(reader);
                let data: Vec<serde_json::Value> = serde_path_to_error::deserialize(&mut de)
                    .map_err(|e| JsonIngestError::from_path_error(input.label(), e))?;

                for item in data.iter().take(remaining) {
                    let obj = item.as_object().ok_or_else(|| {
                        JsonIngestError::NonObjectElement { label: input.label() }
                    })?;
                    observe_row(&mut column_order, &mut accumulators, flatten_json_object(obj));
                    sampled_rows += 1;
                }
            }
            Filetype::Jsonl => {
                let reader = input.open_reader().wrap_err_with(|| {
                    format!("Failed to open JSONL '{}' for profiling", input.label())
                })?;
                let buf_reader = BufReader::new(reader);
                for (line_idx, line) in buf_reader.lines().enumerate() {
                    if sampled_rows >= max_rows {
                        break;
                    }
                    let line = line.wrap_err_with(|| {
                        format!("Failed to read line {} of '{}'", line_idx + 1, input.label())
                    })?;
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    let mut de = serde_json::Deserializer::from_str(trimmed);
                    let val: serde_json::Value = serde_path_to_error::deserialize(&mut de)
                        .map_err(|e| {
                            JsonIngestError::from_jsonl_path_error(input.label(), line_idx + 1, e)
                        })?;
                    let obj = val.as_object().ok_or_else(|| JsonIngestError::JsonlNonObject {
                        label: input.label(),
                        line: line_idx + 1,
                    })?;
                    observe_row(&mut column_order, &mut accumulators, flatten_json_object(obj));
                    sampled_rows += 1;
                }
            }
        }
    }

    let mut used_names = HashSet::new();
    let mut columns = Vec::with_capacity(column_order.len());
    for raw_name in column_order {
        if let Some(acc) = accumulators.remove(&raw_name) {
            let name = sanitize_column_name(&raw_name, &mut used_names);
            columns.push(acc.finalize(raw_name, name));
        }
    }

    Ok(SchemaProfile { sampled_rows, columns })
}

/// Computes a deterministic 128-bit FNV-1a hex hash of `input` (used to skip re-embedding
/// unchanged rows without adding an external crypto dependency).
pub fn content_hash(input: &str) -> String {
    const FNV_OFFSET_BASIS: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    const FNV_PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013b;

    let mut hash = FNV_OFFSET_BASIS;
    for &byte in input.as_bytes() {
        hash ^= u128::from(byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    format!("{hash:032x}")
}

/// Builds a deterministic, sorted lookup map of `raw_name -> sanitized_name` from a profile.
pub fn raw_to_sanitized_map(profile: &SchemaProfile) -> BTreeMap<String, String> {
    profile.columns.iter().map(|c| (c.raw_name.clone(), c.name.clone())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ingest::reader::NamedBytes;

    #[test]
    // gulfi[verify model.profile.csv-delimiter-and-jsonl]
    fn sniffs_comma_semicolon_and_tab_delimiters() {
        assert_eq!(sniff_csv_delimiter(b"a,b,c\n1,2,3\n"), b',');
        assert_eq!(sniff_csv_delimiter(b"a;b;c\n1;2;3\n"), b';');
        assert_eq!(sniff_csv_delimiter(b"a\tb\tc\n1\t2\t3\n"), b'\t');
    }

    #[test]
    fn sanitizes_and_deduplicates_column_names() {
        let mut used = HashSet::new();
        assert_eq!(sanitize_column_name("First Name", &mut used), "first_name");
        assert_eq!(sanitize_column_name("first-name", &mut used), "first_name_2");
        assert_eq!(sanitize_column_name("2025_score", &mut used), "col_2025_score");
        assert_eq!(sanitize_column_name("select", &mut used), "select_col");
        assert_eq!(sanitize_column_name("id", &mut used), "id");
    }

    #[test]
    fn profiles_csv_types_and_suggestions() {
        let csv = b"id;email;views;rating;published;title;body\n\
1;alice@example.com;120;4.5;2026-01-10;Rust Hybrid Search Engine;Combining BM25 full-text search with pure-Rust cosine vector similarity.\n\
2;bob@example.com;85;4.9;2026-02-14;SQLite Local Storage Design;Storing dynamic tables and embeddings inside a single local SQLite file.\n";

        let input = ResolvedInput::Bytes(NamedBytes {
            name: "articles.csv".into(),
            filetype: Filetype::Csv,
            data: csv.to_vec(),
        });

        let profile = inspect_inputs(&[input], 100).expect("profile csv");
        assert_eq!(profile.sampled_rows, 2);

        let by_name: HashMap<&str, &ColumnProfile> =
            profile.columns.iter().map(|c| (c.name.as_str(), c)).collect();

        assert_eq!(by_name["id"].col_type, ColumnType::Integer);
        assert!(by_name["id"].suggested_unique);
        assert!(!by_name["id"].suggested_embed);

        assert_eq!(by_name["email"].col_type, ColumnType::Text);
        assert!(!by_name["email"].suggested_embed);
        assert!(by_name["email"].suggested_unique);

        assert_eq!(by_name["views"].col_type, ColumnType::Integer);
        assert_eq!(by_name["rating"].col_type, ColumnType::Real);
        assert_eq!(by_name["published"].col_type, ColumnType::Date);

        assert!(by_name["title"].suggested_embed);
        assert!(by_name["body"].suggested_embed);
    }

    #[test]
    // gulfi[verify model.profile.csv-delimiter-and-jsonl]
    fn profiles_jsonl_and_flattens_nested_objects() {
        let jsonl = br#"{"id": 1, "author": {"name": "Alice"}, "tags": ["rust", "sqlite"], "summary": "A local hybrid search engine built in Rust with SQLite."}
{"id": 2, "author": {"name": "Bob"}, "tags": ["ml"], "summary": "Fast cosine similarity over BLOB vectors without C extensions."}
"#;

        let input = ResolvedInput::Bytes(NamedBytes {
            name: "docs.jsonl".into(),
            filetype: Filetype::Jsonl,
            data: jsonl.to_vec(),
        });

        let profile = inspect_inputs(&[input], 100).expect("profile jsonl");
        assert_eq!(profile.sampled_rows, 2);

        let by_name: HashMap<&str, &ColumnProfile> =
            profile.columns.iter().map(|c| (c.name.as_str(), c)).collect();

        assert_eq!(by_name["author_name"].raw_name, "author.name");
        assert_eq!(by_name["author_name"].samples, vec!["Alice", "Bob"]);
        assert_eq!(by_name["tags"].samples, vec!["rust, sqlite", "ml"]);
        assert!(by_name["summary"].suggested_embed);
    }

    #[test]
    fn test_csv_invalid_utf8_reports_actionable_location() {
        // Contains Latin-1 'é' (0xE9) in column 2 on line 2
        let bad_csv = b"id,name\n1,Jos\xe9\n".to_vec();
        let input = ResolvedInput::Bytes(NamedBytes {
            name: "latin1.csv".into(),
            filetype: Filetype::Csv,
            data: bad_csv,
        });
        let err = inspect_inputs(&[input], 10).expect_err("expected invalid UTF-8 error");
        let msg = format!("{err:#}");
        assert!(msg.contains("latin1.csv"), "missing filename: {msg}");
        assert!(msg.contains("line 2"), "missing line number: {msg}");
        assert!(msg.contains("column 2"), "missing column number: {msg}");
        assert!(msg.contains("UTF-8"), "missing UTF-8 hint: {msg}");
    }

    #[test]
    fn test_json_object_instead_of_array_returns_typed_error() {
        let input = ResolvedInput::Bytes(NamedBytes {
            name: "single_obj.json".into(),
            filetype: Filetype::Json,
            data: br#"{"id": 1, "title": "Oops"}"#.to_vec(),
        });
        let err = inspect_inputs(&[input], 10).expect_err("expected JsonIngestError");
        let typed = err
            .chain()
            .find_map(|c| c.downcast_ref::<JsonIngestError>())
            .expect("should downcast to JsonIngestError");
        assert!(matches!(
            typed,
            JsonIngestError::ObjectInsteadOfArray { label } if label == "single_obj.json"
        ));
    }

    #[test]
    fn test_json_syntax_error_captures_file_line_and_column() {
        let input = ResolvedInput::Bytes(NamedBytes {
            name: "broken.json".into(),
            filetype: Filetype::Json,
            data: b"[\n  {\"id\": 1,}\n]".to_vec(),
        });
        let err = inspect_inputs(&[input], 10).expect_err("expected JsonIngestError");
        let typed = err
            .chain()
            .find_map(|c| c.downcast_ref::<JsonIngestError>())
            .expect("should downcast to JsonIngestError");
        assert!(matches!(
            typed,
            JsonIngestError::JsonSyntax { label, line: 2, .. } if label == "broken.json"
        ));
    }

    #[test]
    fn test_jsonl_syntax_error_captures_file_and_line() {
        let input = ResolvedInput::Bytes(NamedBytes {
            name: "broken.jsonl".into(),
            filetype: Filetype::Jsonl,
            data: b"{\"id\": 1}\n{\"id\": }\n".to_vec(),
        });
        let err = inspect_inputs(&[input], 10).expect_err("expected JsonIngestError");
        let typed = err
            .chain()
            .find_map(|c| c.downcast_ref::<JsonIngestError>())
            .expect("should downcast to JsonIngestError");
        assert!(matches!(
            typed,
            JsonIngestError::JsonlSyntax { label, line: 2, .. } if label == "broken.jsonl"
        ));
    }
}
