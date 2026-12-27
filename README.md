# Gulfi

[![CI](https://github.com/jargenn/gulfi/actions/workflows/ci.yml/badge.svg)](https://github.com/jargenn/gulfi/actions/workflows/ci.yml)
[![Release](https://github.com/jargenn/gulfi/actions/workflows/release.yml/badge.svg)](https://github.com/jargenn/gulfi/actions/workflows/release.yml)
[![Rust](https://img.shields.io/badge/Rust-1.99.1-orange?logo=rust)](rust-toolchain.toml)

Gulfi is a tool for doing hybrid search over arbitrary shaped CSV and JSON datasets. It uses SQLite as a storage engine and search engine for full text searches ([`FTS5`](https://sqlite.org/fts5.html)) and, for now, uses a pure rust implementation for cosine similarity between vector embeddings. For it's use, it offers HTTP API and a zero setup, embedded web frontend, to know more got to [usage]().

## Why

This project was built to solve the need of a client that had different datasets with different fields, many which are collected from free-response fields, and was tired of spending time normalizing or searching for the same keywords in different columns. They were also in need of avoiding the limitations of searching for exact words, that's why I chosed vector search as an answer to it.

## Why not X

A very early version of this project used [Meillisearch](https://www.meilisearch.com/) but I ended up choosing to simplify the database layer since realistically my client doesn't have huge datasets of millions of rows, I also wanted to aggresively reduce the number of moving parts so I could deliver a self-contained binary to my client. The exact same can be said on why I didn't used [PgVector](https://github.com/pgvector/pgvector).

## Should you use it

Sure, why not. The only limiting factors right now are that's completely untested on "large" datasets, it runs on a single-thread by default and it's not optimized to avoid unnecesary allocations so experience tells me it's not your best choice for it. Anyhow, for that to be a fact it has to be measured first.

If you happen to have many datasets which are not so big together, it's a nice tool for searching.

## Usage

```
 _____       _  __ _
|  __ \     | |/ _(_)
| |  \/_   _| | |_ _
| | __| | | | |  _| |
| |_\ \ |_| | | | | |
 \____/\__,_|_|_| |_| 1.4.0

    @lauacosta/gulfi


Usage: gulfi [OPTIONS] <COMMAND>

Commands:
  serve    Starts the HTTP server
  ingest   Dynamically ingests a CSV/JSON file or directory into SQLite
  search   Searches an ingested dataset using FTS5 or hybrid (RRF) search
  delete   Deletes a document and its tables from the SQLite database
  backup   Creates a consistent online backup of the SQLite database using VACUUM INTO
  openapi  Exports Gulfi's `OpenAPI` 3.1 specification as JSON
  help     Print this message or the help of the given subcommand(s)

Options:
  -c, --config <CONFIG>     Path to the configuration file (defaults to $`XDG_CONFIG_HOME/gulfi/config.yml`)
      --level <LOGLEVEL>    Log level filter (overrides `app_settings.log_level` in config)
      --database-path <DB>  Path to the sqlite database
  -h, --help                Print help
  -V, --version             Print version
```

You can search datasets either directly from the CLI via `gulfi search` or through the embedded Svelte UI by running `gulfi serve --open`, which starts the HTTP server listening on the configured host and port (default config at `XDG_CONFIG_HOME/gulfi/config.yml`).

From then on, ingesting arbirtrary files or folders can be done by running `gulfi ingest`:
```
Usage: gulfi ingest [OPTIONS] <PATH>

Arguments:
  <PATH>  Path to a CSV/JSON file or a directory containing CSV/JSON files

Options:
  -c, --config <CONFIG>                Path to the configuration file (defaults to $`XDG_CONFIG_HOME/gulfi/config.yml`)
      --search-fields <SEARCH_FIELDS>  Column names to index for FTS and vector search (comma-separated or repeated; defaults to 'auto') [default: auto] [alias: --embed-cols]
      --name <NAME>                    Optional document/table name (defaults to file stem or directory name)
      --unique-cols <UNIQUE_COLS>      Optional column names with UNIQUE constraints (comma-separated or repeated)
      --force                          Drop and recreate existing tables for this document before ingesting
      --strategy <STRATEGY>            Indexing strategy after loading rows: none, fts, vector, or all [default: fts] [possible values: none, fts, vector, all]
      --base-delay <BASE_DELAY>        Base delay (in seconds) for exponential backoff on embedding rate limits (overrides config)
      --chunk-size <CHUNK_SIZE>        Number of rows per embedding request (overrides config)
      --concurrency <CONCURRENCY>      Maximum number of concurrent embedding requests (overrides config)
  -h, --help                           Print help
```

Searching ingested datasets from the CLI can be done with `gulfi search` (outputs JSON to stdout by default):
```
Usage: gulfi search [OPTIONS] <QUERY>

Arguments:
  <QUERY>  Search query (supports quoted phrases and inline filters like "rust, city: Cordoba")

Options:
  -c, --config <CONFIG>                Path to the configuration file (defaults to $`XDG_CONFIG_HOME/gulfi/config.yml`)
  -d, --doc <DOC>                      Dataset/document name to search (optional if only one dataset exists in the database) [alias: --document]
  -s, --strategy <STRATEGY>            Search strategy: fts (default, local SQLite FTS5) or rrf (hybrid FTS5 + vector) [default: fts] [possible values: fts, rrf]
  -f, --filter <FILTERS>               Filter expression using Gulfi operators (:, =, !=, >, >=, <, <=). Can be repeated
  -n, --limit <LIMIT>                  Maximum number of results to return [default: 20]
      --no-limit                       Return all matching results with no row limit
      --format <FORMAT>                Output format: json (default) or jsonl (NDJSON) [default: json] [possible values: json, jsonl]
      --cols <COLS>                    Optional comma-separated list of columns to display
  -k, --neighbors <K_NEIGHBORS>        Number of nearest vector neighbors to retrieve (rrf strategy) [default: 100]
      --weight-fts <WEIGHT_FTS>        Weight assigned to FTS5 rank in RRF fusion (rrf strategy) [default: 0.5]
      --weight-semantic <WEIGHT_SEMANTIC>  Weight assigned to semantic vector rank in RRF fusion (rrf strategy) [default: 0.5]
  -h, --help                           Print help
```

## Examples

```bash
# Ingest a CSV/JSON/JSONL file or directory (auto-detects searchable fields, FTS5 only by default)
gulfi ingest ./path/to/data.csv

# Explicitly select searchable fields and build both FTS5 and vector indexes (requires an embedding_provider in config)
gulfi ingest ./path/to/data.csv --search-fields title,body --strategy all

# Search an ingested dataset from the CLI (FTS5, JSON to stdout, limit 20 by default)
gulfi search "rust sqlite"

# Run a hybrid FTS5 + vector search (RRF)
gulfi search "rust sqlite" --strategy rrf

# Filter, stream as JSONL, or remove the row limit
gulfi search "rust" --doc data -f "city=Cordoba" --format jsonl --no-limit

# Start the local server and open the embedded Web UI
gulfi serve --open

# Create a consistent online SQLite backup while Gulfi is running
gulfi backup ./gulfi-backup.db

# Delete an ingested dataset
gulfi delete data
```

## Environment Variable Overrides

Any YAML setting can be overridden via `GULFI_*` environment variables using `__` as the nested section separator (ideal for `systemd` `EnvironmentFile=`):

- `GULFI_APP_SETTINGS__HOST=0.0.0.0`, `GULFI_APP_SETTINGS__PORT=443`
- `GULFI_APP_SETTINGS__LOG_FILE=""` (disables file logging for `journald`), `GULFI_APP_SETTINGS__LOG_FORMAT=json`
- `GULFI_DB_SETTINGS__PATH=/var/lib/gulfi/gulfi.db`
- `GULFI_EMBEDDING_PROVIDER__AUTH_TOKEN=sk-...`
- `GULFI_AUTH_SETTINGS__PASSWORD=...`, `GULFI_AUTH_SETTINGS__API_TOKEN=...`
- `GULFI_TLS_SETTINGS__CERT_PATH=...`, `GULFI_TLS_SETTINGS__KEY_PATH=...`, `GULFI_TLS_SETTINGS__REDIRECT_HTTP_PORT=80`

> Binding a non-loopback address requires `auth_settings.password` or `auth_settings.api_token` unless `auth_settings.allow_unauthenticated_remote: true` is explicitly set.

## Deploying

On non-NixOS Linux servers, you can deploy the static `musl` binary (`nix build .#static` or find it on gitHub Releases) directly under `systemd` with `gulfi --config /etc/gulfi/config.yml serve --no-log-file --log-format json` and an `EnvironmentFile=` for secrets.

For NixOS servers, I offer a typed NixOS module (`nixosModules.default` / `nixosModules.gulfi`) with systemd service, look at it in `nix/module.nix`.

## Build 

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

## License

GPL-3.0 — see [LICENSE](LICENSE).
