pub mod clierror;
mod commands;
pub mod osc7501;
pub use clierror::*;
pub use commands::*;
pub use gulfi_server::configuration::get_configuration;
mod info;
pub use info::*;

use clap::{Parser, Subcommand, ValueEnum, crate_version};
use eyre::Result;
use gulfi_ingest::IngestStrategy;
use gulfi_server::configuration::Settings;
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
    #[arg(long = "level", default_value = "INFO")]
    pub loglevel: String,

    /// Path to the sqlite database
    #[arg(long = "database-path")]
    pub db: Option<PathBuf>,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand, Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// Starts the HTTP server.
    Serve {
        /// Sets the IP address for the HTTP server.
        #[clap(short = 'I', long)]
        interface: Option<IpAddr>,

        /// Sets the port for the HTTP server.
        #[clap(short = 'P', long)]
        port: Option<u16>,

        /// Number of sqlite connections in the pool.
        #[clap(long)]
        pool_size: Option<usize>,

        /// Opens the web interface in the default browser.
        #[arg(long, default_value = "false")]
        open: bool,

        /// Connects to an observability tool (just Honeycomb for now).
        #[arg(long, default_value = "false")]
        telemetry: bool,
    },
    /// Dynamically ingests a CSV/JSON file or directory into SQLite.
    Ingest {
        /// Path to a CSV/JSON file or a directory containing CSV/JSON files.
        path: PathBuf,

        /// Column names to combine and embed (comma-separated or repeated).
        #[arg(long, value_delimiter = ',', required = true)]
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

        /// Base delay (in seconds) for exponential backoff on OpenAI rate limits.
        #[arg(long, default_value_t = 2)]
        base_delay: u64,

        /// Number of rows per OpenAI embedding request.
        #[arg(long, default_value_t = 1024)]
        chunk_size: usize,

        /// Maximum number of concurrent OpenAI embedding requests.
        #[arg(long, default_value_t = 4)]
        concurrency: usize,
    },
    /// Lists all cataloged documents in the database.
    List {
        #[arg(long, value_enum, default_value_t = MessageFormat::PrettyText)]
        message_format: MessageFormat,
    },
    /// Prints useful information about the binary itself and the database.
    Info {
        /// Database from where to report data, defaults to the one defined in the config file.
        #[arg(default_value = None)]
        db_path: Option<PathBuf>,

        #[arg(long, value_enum, default_value_t = MessageFormat::PrettyText)]
        message_format: MessageFormat,
    },
    /// Deletes a document and its tables from the SQLite database.
    Delete { document: String },
}

impl Cli {
    pub fn merge_with_config(&mut self, config: &Settings) {
        self.db.get_or_insert_with(|| config.db_settings.path.clone());
    }

    pub fn check_config() -> Result<(), CliError> {
        crate::commands::configuration::create_config_template()
    }
}

#[derive(Debug, Clone, ValueEnum, PartialEq, Eq)]
pub enum MessageFormat {
    Json,
    PrettyText,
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
