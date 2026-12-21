# Data Model & Catalog

This chapter specifies how Gulfi infers dataset schemas, profiles input files,
and manages dataset metadata and backing SQLite tables in its catalog.

## Catalog Lifecycle

gulfi[model.catalog.crud-drop-tables]
The catalog MUST support registering, listing, retrieving, and deleting datasets,
and deleting a dataset MUST remove its catalog entry and drop its associated
data, FTS5, and vector tables from SQLite.

## Schema Inference Validation

gulfi[model.schema.reject-unknown-embed-cols]
Schema inference MUST reject an ingestion request when any requested embedding
column (`embed_cols`) does not exist in the inferred dataset schema.

gulfi[model.schema.reject-reserved-names]
Schema inference MUST reject datasets or columns whose names conflict with
Gulfi's reserved internal names.

## Source Profiling

gulfi[model.profile.csv-delimiter-and-jsonl]
Source profiling MUST detect delimiter-separated CSV inputs (including
semicolon-delimited CSV) as well as newline-delimited JSON (`JSONL`) records
and report inferred columns and sample values.
