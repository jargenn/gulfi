# The Gulfi Core Specification

## Foreword

This specification defines the normative behavior of the **Gulfi** core engine,
data model, ingestion pipeline, query DSL, search ranking, HTTP API, and CLI.

## Conventions

The key words **MUST**, **MUST NOT**, **REQUIRED**, **SHALL**, **SHALL NOT**,
**SHOULD**, **SHOULD NOT**, **RECOMMENDED**, **MAY**, and **OPTIONAL** in this
specification are to be interpreted as described in RFC 2119.

Requirements are identified by `gulfi[...]` markers. Prose outside requirement
blocks and sections marked *(Non-Normative)* are explanatory.

## Organization of This Specification

- **00 Conformance**: Conventions, scope, and non-normative considerations.
- **01 Data Model**: Catalog lifecycle, schema inference, and source profiling.
- **02 Ingestion**: Byte, file, and directory ingestion, FTS5/vector indexing, and embedding generation.
- **03 Query and Search**: Query DSL parsing, FTS5 search, cosine vector similarity, and RRF hybrid search.
- **04 HTTP API**: Multipart ingestion, SSE streaming search, runtime config, and error reporting.
- **05 CLI**: Terminal summaries, deletion status messages, actionable error tips, and OSC 7501 progress.
- **06 Deployment and Security**: Authentication, built-in TLS, edge hardening, env-var overrides, journald logging, WAL read pool, health checks, and online backups.

## Implementation Considerations *(Non-Normative)*

- Gulfi targets both single-user local execution and single-admin VPS hosting
  backed by a single SQLite database file in WAL mode with `FTS5` and pure-Rust
  vector search.
- Incoming query strings are sanitized with `ammonia` before parsing.
