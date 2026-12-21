# Gulfi

[![CI](https://github.com/jargenn/gulfi/actions/workflows/ci.yml/badge.svg)](https://github.com/jargenn/gulfi/actions/workflows/ci.yml)
[![Binary Cache](https://github.com/jargenn/gulfi/actions/workflows/push-to-cache.yml/badge.svg)](https://github.com/jargenn/gulfi/actions/workflows/push-to-cache.yml)
[![Release](https://github.com/jargenn/gulfi/actions/workflows/release.yml/badge.svg)](https://github.com/jargenn/gulfi/actions/workflows/release.yml)

A lightweight, single-binary local search engine backed by SQLite (`FTS5`) and pure-Rust vector search.

> **Work in progress** — Gulfi is actively evolving and interfaces may change.

## What Gulfi Aims to Be

Gulfi is built for **single-user, local hybrid search over arbitrary CSV and JSON datasets** without pre-declaring schemas:

- **Dynamic ingestion**: Point `gulfi ingest` (or `POST /api/ingest`) at any `.csv`/`.json` file or directory, choose which columns to embed, and Gulfi infers the schema, stores it in an in-DB catalog, and builds `FTS5` and vector `BLOB` tables automatically.
- **Exact & hybrid search**: Combine full-text search (`FTS5`) and pure-Rust cosine vector similarity via Reciprocal Rank Fusion (`RRF`), with flexible dynamic filtering (`:`, `=`, `!=`, `>`, `>=`, `<`, `<=`) over any ingested column.
- **CLI, HTTP API, and REPL**: Query data over streaming SSE (`GET /api/search`), manage datasets from the CLI or HTTP endpoints, and (upcoming) explore datasets interactively from a terminal REPL with formatted tables and rich DSL diagnostics.
- **Simple local architecture**: One Rust binary (including a fully static Linux `musl` release build via Nix), one SQLite database file, single-threaded server runtime, and OSC 7501 terminal status reporting for long-running operations.

## Quick Start

```bash
# Ingest a CSV/JSON file or directory
gulfi ingest ./path/to/data.csv --embed-cols title,body --strategy fts

# Start the local HTTP server
gulfi serve
```

## Building from Source

```bash
# Standard Cargo build
cargo build --release

# Reproducible build via Nix
nix build

# Static Linux (musl) binary via Nix
nix build .#static
```

## Specifications & Traceability

Gulfi uses [Tracey](https://tracey.bearcove.eu/) to track requirements across specifications, implementations, and tests:

- **Core engine & API (`gulfi`)**: `docs/spec/gulfi/` (`gulfi[...]` markers)
- **Web UI (`gulfi-ui`)**: `docs/spec/ui/` (`ui[...]` markers)

Browse spec coverage interactively with:

```bash
just tracey
```

## License

GPL-3.0 — see [LICENSE](LICENSE).
