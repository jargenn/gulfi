# Ingest Flow

This chapter specifies client-side file filtering, preview profiling, schema
column toggling, and streaming ingest progress in the web UI.

## File Selection & Preview

ui[ingest.files.filter-supported]
The ingest file selector MUST filter uploaded files to supported formats and
report the count of skipped unsupported files.

ui[ingest.preview.suggested-columns]
Selecting files MUST emit a `PREVIEW_FILES` command and, upon receiving preview
metadata, pre-check suggested columns for ingestion.

ui[ingest.columns.toggle-consistency]
Toggling include, embed, or unique flags on a column MUST keep `includeCols`
consistent and gate submission via `canSubmit` when required selections are
missing.

ui[ingest.preview.heterogeneous-tabs]
When previewed files have differing schemas across a batch, the ingest state
machine MUST open the first file tab so the user can inspect per-file schemas.

## Streaming Submission

ui[ingest.stream.progress-and-select]
Submitting a valid ingest configuration MUST emit `SUBMIT_INGEST`, track live
file, `FTS5`, and embedding progress events, and emit `SELECT_DOCUMENT` for the
newly created dataset upon completion.
