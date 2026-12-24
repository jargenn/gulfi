# Gulfi

[![CI](https://github.com/jargenn/gulfi/actions/workflows/ci.yml/badge.svg)](https://github.com/jargenn/gulfi/actions/workflows/ci.yml)
[![Release](https://github.com/jargenn/gulfi/actions/workflows/release.yml/badge.svg)](https://github.com/jargenn/gulfi/actions/workflows/release.yml)
[![Rust](https://img.shields.io/badge/Rust-1.99.1-orange?logo=rust)](rust-toolchain.toml)

A lightweight, single-binary local and self-hosted hybrid search engine with an embedded web UI, backed by SQLite (`FTS5`) and pure-Rust vector search.

> **Work in progress** — Gulfi is actively evolving and interfaces may change.

## What Gulfi Is

Gulfi is built for **single-user local or single-admin VPS hybrid search over arbitrary CSV and JSON datasets** without pre-declaring schemas:

- **Dynamic ingestion**: Point `gulfi ingest` (or the Web UI / `POST /api/ingest`) at any `.csv` (with delimiter detection), `.json`, or `.jsonl` file or directory—even with mixed column orders. Choose which columns to embed, and Gulfi infers the schema, registers it in an in-DB catalog, and builds `FTS5` and vector `BLOB` tables automatically.
- **Exact & hybrid search**: Combine full-text search (`FTS5`) and pure-Rust cosine vector similarity via Reciprocal Rank Fusion (`RRF`), with quoted phrase queries and dynamic filtering (`:`, `=`, `!=`, `>`, `>=`, `<`, `<=`) over any ingested column.
- **OpenAI-compatible embeddings**: Works with any OpenAI-compatible `/v1/embeddings` endpoint (OpenAI, Ollama, llama.cpp, LM Studio, vLLM, OpenRouter, Mistral, etc.), with retry/backoff, configurable concurrency, and an in-memory query embedding cache.
- **Embedded Web UI, HTTP API, and CLI**:
  - **Web UI**: Bundled Svelte 5 SPA served directly from the binary—login gate (when auth is enabled), live SSE search, column filters, row detail drawer, CSV export, interactive file ingestion with schema preview and streaming progress, favorites, search history, and runtime config editing.
  - **HTTP API**: Streaming SSE search (`GET /api/search`), multipart and streaming ingestion (`POST /api/ingest`, `/api/ingest/stream`, `/api/ingest/preview`), dataset management (`/api/documents`), favorites, history, auth (`/api/auth/*`), DB liveness (`/api/health_check`), and runtime configuration (`/api/config`).
  - **CLI**: `ingest`, `serve` (with `--open`, `--no-log-file`, and `--log-format`), `backup` (online SQLite `VACUUM INTO`), and `delete` commands, with OSC 7501 terminal progress reporting for interactive terminals.
- **Self-hostable without NGINX**:
  - Built-in HTTPS via `rustls` (`ring` backend) with optional HTTP→HTTPS `308` redirect listener and fail-fast port binding.
  - Single-admin authentication (Argon2id password + SQLite-persisted `HttpOnly` sessions, or constant-time Bearer `api_token`) with a startup guard refusing non-loopback binds without auth.
  - Edge hardening: per-IP token-bucket rate limiting, request & HTTP/1 header read timeouts, security response headers (including HSTS over TLS), upload concurrency cap, and sanitized `500` responses.
  - Operational readiness: WAL read-only connection pool for concurrent reads during ingests, `GULFI_*` env-var overrides, non-TTY/JSON logging for `journald`, and a typed NixOS module.
- **Simple architecture**: One Rust binary with embedded static assets (including a fully static Linux `musl` release build via Nix), one SQLite database file, auto-generated XDG YAML configuration (`$XDG_CONFIG_HOME/gulfi/config.yml`), and a single-threaded Tokio runtime.

## Quick Start

```bash
# Ingest a CSV/JSON/JSONL file or directory (FTS5 only by default)
gulfi ingest ./path/to/data.csv --embed-cols title,body --strategy fts

# Or build both FTS5 and vector indexes (requires an embedding_provider in config)
gulfi ingest ./path/to/data.csv --embed-cols title,body --strategy all

# Start the local server and open the embedded Web UI
gulfi serve --open

# Create a consistent online SQLite backup while Gulfi is running
gulfi backup ./gulfi-backup.db

# Delete an ingested dataset
gulfi delete data
```

## Configuration

On first run, Gulfi creates a default config file at `$XDG_CONFIG_HOME/gulfi/config.yml` (falling back to `~/.config/gulfi/config.yml`). You can pass a custom path with `-c/--config`, override the database path with `--database-path`, or edit runtime settings from the Web UI (`/config` / `PUT /api/config`).

To enable vector/hybrid (`RRF`) search, configure `embedding_provider` (`endpoint_url`, `model`, and optional `auth_token`) for any OpenAI-compatible `/v1/embeddings` server.

### Environment Variable Overrides

Any YAML setting can be overridden via `GULFI_*` environment variables using `__` as the nested section separator (ideal for `systemd` `EnvironmentFile=`):

- `GULFI_APP_SETTINGS__HOST=0.0.0.0`, `GULFI_APP_SETTINGS__PORT=443`
- `GULFI_APP_SETTINGS__LOG_FILE=""` (disables file logging for `journald`), `GULFI_APP_SETTINGS__LOG_FORMAT=json`
- `GULFI_DB_SETTINGS__PATH=/var/lib/gulfi/gulfi.db`
- `GULFI_EMBEDDING_PROVIDER__AUTH_TOKEN=sk-...`
- `GULFI_AUTH_SETTINGS__PASSWORD=...`, `GULFI_AUTH_SETTINGS__API_TOKEN=...`
- `GULFI_TLS_SETTINGS__CERT_PATH=...`, `GULFI_TLS_SETTINGS__KEY_PATH=...`, `GULFI_TLS_SETTINGS__REDIRECT_HTTP_PORT=80`

> Binding a non-loopback address requires `auth_settings.password` or `auth_settings.api_token` unless `auth_settings.allow_unauthenticated_remote: true` is explicitly set.

## Deploying on NixOS (or Linux VPS)

Gulfi exports a typed NixOS module (`nixosModules.default` / `nixosModules.gulfi`) with a hardened `systemd` service (`DynamicUser`, `ProtectSystem=strict`, `NoNewPrivileges`, automatic `CAP_NET_BIND_SERVICE` when binding ports `< 1024`, `--no-log-file`, JSON `journald` logging, firewall integration, and an optional `gulfi-backup` timer):

```nix
# In your NixOS flake / configuration.nix:
imports = [ inputs.gulfi.nixosModules.default ];

services.gulfi = {
  enable = true;
  openFirewall = true;

  # Inject secrets via EnvironmentFile (keeps secrets out of /nix/store):
  #   GULFI_AUTH_SETTINGS__PASSWORD=...
  #   GULFI_EMBEDDING_PROVIDER__AUTH_TOKEN=...
  environmentFile = "/run/secrets/gulfi.env";

  settings = {
    app_settings = {
      host = "0.0.0.0";
      port = 443;
      log_format = "json";
    };
    embedding_provider = {
      model = "text-embedding-3-small";
      chunk_size = 512;
    };
    tls_settings = {
      cert_path = "/var/lib/acme/example.com/fullchain.pem";
      key_path = "/var/lib/acme/example.com/key.pem";
      redirect_http_port = 80;
    };
  };

  # Optional periodic online SQLite backups via systemd timer
  backup = {
    enable = true;
    interval = "daily";
    keepDays = 14;
  };
};
```

On non-NixOS Linux servers, you can deploy the static `musl` binary (`nix build .#static` or GitHub Releases) directly under `systemd` with `gulfi --config /etc/gulfi/config.yml serve --no-log-file --log-format json` and an `EnvironmentFile=` for secrets.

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
