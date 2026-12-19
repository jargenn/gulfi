use std::time::Instant;

use clap::Parser;
use gulfi::cli::get_configuration;
use gulfi::cli::server::ServerOverrides;
use gulfi::cli::{Cli, CliError, Command, ExitOnError};
use gulfi::ingest::IngestOptions;

fn main() -> eyre::Result<()> {
    color_eyre::install()?;

    Cli::check_config()?;

    if let Err(e) = run_cli(Cli::parse()) {
        e.exit_with_tips();
    }

    Ok(())
}

fn run_cli(mut cli: Cli) -> Result<(), CliError> {
    cli.merge_with_config(&get_configuration()?);

    match cli.command {
        Command::List { message_format } => {
            let db_path = cli.db.as_ref().expect("db file missing");
            gulfi::cli::list::handle(db_path, message_format).or_exit();
        }
        Command::Delete { document } => {
            let db_path = cli.db.as_ref().expect("db file missing");
            gulfi::cli::documents::delete_document(db_path, &document).or_exit();
        }
        Command::Serve { interface, port, open, pool_size } => {
            let db_path = cli.db.clone();
            let overrides = ServerOverrides::new(interface, port, db_path, pool_size);
            gulfi::cli::server::start_server(overrides, open)?;
        }
        Command::Ingest {
            path,
            embed_cols,
            name,
            unique_cols,
            force,
            strategy,
            base_delay,
            chunk_size,
            concurrency,
        } => {
            let db_path = cli.db.as_ref().expect("db file missing");
            let start = Instant::now();

            let options = IngestOptions {
                name,
                embed_cols,
                unique_cols,
                force,
                strategy: strategy.into(),
                base_delay_ms: base_delay * 1000,
                chunk_size,
                concurrency,
            };

            gulfi::cli::ingest::handle(db_path, &path, &options)?;

            eprintln!("\n🎉 Ingestion finished! took {} ms.\n", start.elapsed().as_millis());
        }
    }

    Ok(())
}
