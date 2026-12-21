# Gulfi

[![CI](https://github.com/jargenn/gulfi/actions/workflows/ci.yml/badge.svg)](https://github.com/jargenn/gulfi/actions/workflows/ci.yml)
[![Release](https://github.com/jargenn/gulfi/actions/workflows/release.yml/badge.svg)](https://github.com/jargenn/gulfi/actions/workflows/release.yml)
[![Rust](https://img.shields.io/badge/Rust-1.99.1-orange?logo=rust)](rust-toolchain.toml)

A lightweight, single-binary local hybrid search engine with an embedded web UI, backed by SQLite (`FTS5`) and pure-Rust vector search.

> **Work in progress** — Gulfi is actively evolving and interfaces may change.

## What Gulfi Is

Gulfi is built for **single-user, local hybrid search over arbitrary CSV and JSON datasets** without pre-declaring schemas:

- **Dynamic ingestion**: Point `gulfi ingest` (or the Web UI / `POST /api/ingest`) at any `.csv` (with delimiter detection), `.json`, or `.jsonl` file or directory—even with mixed column orders. Choose which columns to embed, and Gulfi infers the schema, registers it in an in-DB catalog, and builds `FTS5` and vector `BLOB` tables automatically.
- **Exact & hybrid search**: Combine full-text search (`FTS5`) and pure-Rust cosine vector similarity via Reciprocal Rank Fusion (`RRF`), with quoted phrase queries and dynamic filtering (`:`, `=`, `!=`, `>`, `>=`, `<`, `<=`) over any ingested column.
- **OpenAI-compatible embeddings**: Works with any OpenAI-compatible `/v1/embeddings` endpoint (OpenAI, Ollama, llama.cpp, LM Studio, vLLM, OpenRouter, Mistral, etc.), with retry/backoff, configurable concurrency, and an in-memory query embedding cache.
- **Embedded Web UI, HTTP API, and CLI**:
  - **Web UI**: Bundled Svelte 5 SPA served directly from the binary—live SSE search, column filters, row detail drawer, CSV export, interactive file ingestion with schema preview and streaming progress, favorites, search history, and runtime config editing.
  - **HTTP API**: Streaming SSE search (`GET /api/search`), multipart and streaming ingestion (`POST /api/ingest`, `/api/ingest/stream`, `/api/ingest/preview`), dataset management (`/api/documents`), favorites, history, and runtime configuration (`/api/config`).
  - **CLI**: `ingest`, `serve` (with `--open`), and `delete` commands, with OSC 7501 terminal progress reporting for long-running operations.
- **Simple local architecture**: One Rust binary with embedded static assets (including a fully static Linux `musl` release build via Nix), one SQLite database file, auto-generated XDG YAML configuration (`$XDG_CONFIG_HOME/gulfi/config.yml`), and a single-threaded server runtime.

## Quick Start

```bash
# Ingest a CSV/JSON/JSONL file or directory (FTS5 only by default)
gulfi ingest ./path/to/data.csv --embed-cols title,body --strategy fts

# Or build both FTS5 and vector indexes (requires an embedding_provider in config)
gulfi ingest ./path/to/data.csv --embed-cols title,body --strategy all

# Start the local server and open the embedded Web UI
gulfi serve --open

# Delete an ingested dataset
gulfi delete data
```

## Configuration

On first run, Gulfi creates a default config file at `$XDG_CONFIG_HOME/gulfi/config.yml` (falling back to `~/.config/gulfi/config.yml`). You can pass a custom path with `-c/--config`, override the database path with `--database-path`, or edit runtime settings from the Web UI (`/config` / `PUT /api/config`).

To enable vector/hybrid (`RRF`) search, configure `embedding_provider` (`endpoint_url`, `model`, and optional `auth_token`) for any OpenAI-compatible `/v1/embeddings` server.

## Building from Source

The Rust binary embeds the compiled frontend from `static/` at build time.

```bash
# Build the frontend (pnpm) into static/ and compile the binary
just build

# Standard Cargo build (requires static/ to already be populated)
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
