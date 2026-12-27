# Gulfi

[![CI](https://github.com/jargenn/gulfi/actions/workflows/ci.yml/badge.svg)](https://github.com/jargenn/gulfi/actions/workflows/ci.yml)
[![Release](https://github.com/jargenn/gulfi/actions/workflows/release.yml/badge.svg)](https://github.com/jargenn/gulfi/actions/workflows/release.yml)
[![Rust](https://img.shields.io/badge/Rust-1.99.1-orange?logo=rust)](rust-toolchain.toml)

Gulfi is a tool for doing hybrid search over arbitrary shaped CSV and JSON datasets. It uses SQLite as a storage engine and search engine for full text searches ([`FTS5`](https://sqlite.org/fts5.html)) and, for now, uses a pure rust implementation for cosine similarity between vector embeddings. For it's use, it offers HTTP API and a zero setup, embedded web frontend, to know more got to [usage]().

## Why

This project was built to solve the need of a client that add different datasets of different fields, many which are collected from free-response fields, and was tired of spending time normalizing or searching for the same keywords in different columns and was also in need of being freed from the limitations of searching for exact words, that's why I chosed vector search as an answer to it.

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
 \____/\__,_|_|_| |_| 1.3.0

    @lauacosta/gulfi


Usage: gulfi [OPTIONS] <COMMAND>

Commands:
  serve    Starts the HTTP server
  ingest   Dynamically ingests a CSV/JSON file or directory into SQLite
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

The only interface right now to search using Gulfi is by launching the UI by running `gulfi serve --open`, which starts the HTTP server listening on the specified host and port in the config (placed by default on `XDG_CONFIG_HOME/gulfi/config.yml`) and loads the embedded Svelte UI.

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

Ingesting and deleting datasets, creating a backup of the database and modifying the configuration also can be done via the UI.


## Examples

```bash
# Ingest a CSV/JSON/JSONL file or directory (auto-detects searchable fields, FTS5 only by default)
gulfi ingest ./path/to/data.csv

# Explicitly select searchable fields and build both FTS5 and vector indexes (requires an embedding_provider in config)
gulfi ingest ./path/to/data.csv --search-fields title,body --strategy all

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

I offer a typed NixOS module (`nixosModules.default` / `nixosModules.gulfi`) with systemd service:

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
