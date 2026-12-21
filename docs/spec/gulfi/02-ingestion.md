# Ingestion Pipeline

This chapter specifies how Gulfi ingests CSV and JSON sources into SQLite and
builds full-text (`FTS5`) and vector indexes.

## Input Sources

gulfi[ingest.source.bytes-csv-json]
The ingestion pipeline MUST support ingesting both CSV and JSON payloads from
in-memory byte buffers, creating the backing dataset table and catalog entry.

gulfi[ingest.source.mixed-column-orders]
When ingesting a file or directory containing multiple files with differing
column orders, the ingestion pipeline MUST align columns by name so rows are
inserted into their matching schema columns.

## Indexing & Embeddings

gulfi[ingest.index.fts-and-vec-idempotent]
Rebuilding the `FTS5` index or vector index for an existing dataset MUST be
idempotent and MUST NOT duplicate indexed rows or fail on repeated execution.

gulfi[ingest.embed.vector-generation]
When ingesting with a vector-enabled strategy, the pipeline MUST generate
embeddings for the configured `embed_cols` and persist them in the dataset's
vector table.
