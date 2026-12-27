pub mod clierror;
mod commands;
pub mod osc7501;
pub use crate::server::configuration::{get_configuration, get_configuration_from};
pub use clierror::*;
pub use commands::*;
mod info;
pub use info::*;

use crate::ingest::IngestStrategy;
use crate::server::configuration::{LogFormat, Settings};
use crate::types::SearchStrategy;
use clap::{Parser, Subcommand, ValueEnum, crate_version};
use eyre::Result;
use std::{net::IpAddr, path::PathBuf};

#[derive(Parser)]
#[command(version, about, long_about = None, before_help = format!(r"
 _____       _  __ _ 
|  __ \     | |/ _(_)
| |  \/_   _| | |_ _ 
| | __| | | | |  _| |
| |_\ \ |_| | | | | |
 \____/\__,_|_|_| |_| {}

    @lauacosta/gulfi", crate_version!()
    ))
]
pub struct Cli {
    /// Path to the configuration file (defaults to $`XDG_CONFIG_HOME/gulfi/config.yml`).
    #[arg(short = 'c', long = "config", global = true)]
    pub config: Option<PathBuf>,

    /// Log level filter (overrides `app_settings.log_level` in config).
    #[arg(long = "level")]
    pub loglevel: Option<String>,

    /// Path to the sqlite database
    #[arg(long = "database-path")]
    pub db: Option<PathBuf>,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand, Clone, Debug, PartialEq)]
pub enum Command {
    /// Starts the HTTP server.
    Serve {
        /// Sets the IP address for the HTTP server.
        #[clap(short = 'I', long)]
        interface: Option<IpAddr>,

        /// Sets the port for the HTTP server.
        #[clap(short = 'P', long)]
        port: Option<u16>,

        /// Opens the web interface in the default browser.
        #[arg(long, default_value = "false")]
        open: bool,

        /// Disable writing logs to a file (useful under systemd/journald).
        #[arg(long, default_value = "false")]
        no_log_file: bool,

        /// Console log format (`compact` or `json`).
        #[arg(long, value_enum)]
        log_format: Option<LogFormat>,
    },
    /// Dynamically ingests a CSV/JSON file or directory into SQLite.
    Ingest {
        /// Path to a CSV/JSON file or a directory containing CSV/JSON files.
        path: PathBuf,

        /// Column names to index for FTS and vector search (comma-separated or repeated; defaults to 'auto').
        #[arg(
            long = "search-fields",
            visible_alias = "embed-cols",
            value_name = "SEARCH_FIELDS",
            value_delimiter = ',',
            default_value = "auto"
        )]
        embed_cols: Vec<String>,

        /// Optional document/table name (defaults to file stem or directory name).
        #[arg(long)]
        name: Option<String>,

        /// Optional column names with UNIQUE constraints (comma-separated or repeated).
        #[arg(long, value_delimiter = ',')]
        unique_cols: Vec<String>,

        /// Drop and recreate existing tables for this document before ingesting.
        #[arg(long, default_value = "false")]
        force: bool,

        /// Indexing strategy after loading rows: none, fts, vector, or all.
        #[arg(long, value_enum, default_value_t = UpdateStrategy::Fts)]
        strategy: UpdateStrategy,

        /// Base delay (in seconds) for exponential backoff on embedding rate limits (overrides config).
        #[arg(long)]
        base_delay: Option<u64>,

        /// Number of rows per embedding request (overrides config).
        #[arg(long)]
        chunk_size: Option<usize>,

        /// Maximum number of concurrent embedding requests (overrides config).
        #[arg(long)]
        concurrency: Option<usize>,
    },
    /// Searches an ingested dataset using FTS5 or hybrid (RRF) search.
    Search {
        /// Search query (supports quoted phrases and inline filters like "rust, city: Cordoba").
        query: String,

        /// Dataset/document name to search (optional if only one dataset exists in the database).
        #[arg(short = 'd', long = "doc", visible_alias = "document")]
        doc: Option<String>,

        /// Search strategy: fts (default, local SQLite FTS5) or rrf (hybrid FTS5 + vector).
        #[arg(short = 's', long, value_enum, default_value_t = CliSearchStrategy::Fts)]
        strategy: CliSearchStrategy,

        /// Filter expression using Gulfi operators (:, =, !=, >, >=, <, <=). Can be repeated.
        #[arg(short = 'f', long = "filter")]
        filters: Vec<String>,

        /// Maximum number of results to return.
        #[arg(short = 'n', long, default_value_t = 20, conflicts_with = "no_limit")]
        limit: u64,

        /// Return all matching results with no row limit.
        #[arg(long, default_value = "false")]
        no_limit: bool,

        /// Output format: json (default) or jsonl (NDJSON).
        #[arg(long, value_enum, default_value_t = SearchOutputFormat::Json)]
        format: SearchOutputFormat,

        /// Optional comma-separated list of columns to display.
        #[arg(long, value_delimiter = ',')]
        cols: Vec<String>,

        /// Number of nearest vector neighbors to retrieve (rrf strategy).
        #[arg(short = 'k', long = "neighbors", default_value_t = 100)]
        k_neighbors: u64,

        /// Weight assigned to FTS5 rank in RRF fusion (rrf strategy).
        #[arg(long, default_value_t = 0.5)]
        weight_fts: f32,

        /// Weight assigned to semantic vector rank in RRF fusion (rrf strategy).
        #[arg(long, default_value_t = 0.5)]
        weight_semantic: f32,
    },
    /// Deletes a document and its tables from the SQLite database.
    Delete { document: String },
    /// Creates a consistent online backup of the SQLite database using VACUUM INTO.
    Backup {
        /// Destination path for the compacted backup database file.
        output: PathBuf,

        /// Overwrite the destination file if it already exists.
        #[arg(long, default_value = "false")]
        overwrite: bool,
    },
    /// Exports Gulfi's `OpenAPI` 3.1 specification as JSON.
    Openapi {
        /// Write the JSON specification to this file instead of stdout.
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
}

impl Cli {
    pub fn merge_with_config(&mut self, config: &Settings) {
        self.db.get_or_insert_with(|| config.db_settings.path.clone());
    }

    pub fn check_config() -> Result<(), CliError> {
        crate::cli::commands::configuration::create_config_template()
    }
}

#[derive(Debug, Clone, Copy, ValueEnum, PartialEq, Eq)]
pub enum UpdateStrategy {
    None,
    Fts,
    Vector,
    All,
}

impl From<UpdateStrategy> for IngestStrategy {
    fn from(value: UpdateStrategy) -> Self {
        match value {
            UpdateStrategy::None => IngestStrategy::None,
            UpdateStrategy::Fts => IngestStrategy::Fts,
            UpdateStrategy::Vector => IngestStrategy::Vector,
            UpdateStrategy::All => IngestStrategy::All,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum, PartialEq, Eq)]
pub enum CliSearchStrategy {
    Fts,
    Rrf,
}

impl From<CliSearchStrategy> for SearchStrategy {
    fn from(value: CliSearchStrategy) -> Self {
        match value {
            CliSearchStrategy::Fts => SearchStrategy::Fts,
            CliSearchStrategy::Rrf => SearchStrategy::ReciprocalRankFusion,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum, PartialEq, Eq)]
pub enum SearchOutputFormat {
    Json,
    #[value(alias = "ndjson")]
    Jsonl,
}
