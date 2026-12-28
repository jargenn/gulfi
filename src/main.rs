use std::time::Instant;

use clap::Parser;
use gulfi::cli::get_configuration_from;
use gulfi::cli::server::{ServerOverrides, start_server};
use gulfi::cli::{Cli, CliError, Command, ExitOnError};
use gulfi::ingest::IngestOptions;
use gulfi::server::configuration::LogFormat;
use gulfi::server::telemetry::{get_subscriber, init_subscriber, stdout_supports_ansi};
use tracing::info;

fn main() -> eyre::Result<()> {
    color_eyre::install()?;
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();

    if let Err(e) = run_cli(Cli::parse()) {
        e.exit_with_tips();
    }

    Ok(())
}

fn run_cli(mut cli: Cli) -> Result<(), CliError> {
    if let Command::Openapi { output } = cli.command {
        let spec = gulfi::server::openapi::openapi_json()
            .map_err(|e| eyre::eyre!("Failed to serialize OpenAPI specification: {e}"))?;
        if let Some(path) = output {
            if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
                std::fs::create_dir_all(parent).map_err(eyre::Report::from)?;
            }
            std::fs::write(&path, spec).map_err(eyre::Report::from)?;
        } else {
            print!("{spec}");
        }
        return Ok(());
    }

    let config = get_configuration_from(cli.config.as_deref())?;
    cli.merge_with_config(&config);

    let ansi = config.app_settings.log_format == LogFormat::Compact && stdout_supports_ansi();

    match cli.command {
        Command::Delete { document } => {
            let subscriber = get_subscriber(
                &config.app_settings.log_level,
                config.app_settings.log_file.as_deref(),
                config.app_settings.log_format,
                ansi,
            );
            init_subscriber(subscriber);
            let db_path = cli.db.as_ref().expect("db file missing");
            gulfi::cli::documents::delete_document(db_path, &document).or_exit();
        }
        Command::Serve { interface, port, open, no_log_file, log_format } => {
            let db_path = cli.db.clone();
            let config_path =
                gulfi::server::configuration::resolve_config_path(cli.config.as_deref());
            let overrides = ServerOverrides::new(
                interface,
                port,
                db_path,
                cli.loglevel,
                open,
                no_log_file,
                log_format,
            );
            start_server(config, config_path, overrides)?;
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
            let log_level = cli.loglevel.as_deref().unwrap_or(&config.app_settings.log_level);
            let subscriber = get_subscriber(
                log_level,
                config.app_settings.log_file.as_deref(),
                config.app_settings.log_format,
                ansi,
            );
            init_subscriber(subscriber);
            let db_path = cli.db.as_ref().expect("db file missing");
            let start = Instant::now();

            let base_delay_secs = base_delay.unwrap_or(config.embedding_provider.base_delay_secs);
            let options = IngestOptions {
                name,
                embed_cols,
                unique_cols,
                include_cols: Vec::new(),
                force,
                strategy: strategy.into(),
                base_delay_ms: base_delay_secs * 1000,
                chunk_size: chunk_size.unwrap_or(config.embedding_provider.chunk_size),
                concurrency: concurrency.unwrap_or(config.embedding_provider.concurrency),
            };

            gulfi::cli::ingest::handle(db_path, &path, &options, &config.embedding_provider)?;

            info!(elapsed_ms = start.elapsed().as_millis(), "Ingestion finished");
        }
        Command::Search {
            query,
            doc,
            strategy,
            filters,
            limit,
            no_limit,
            format,
            cols,
            k_neighbors,
            weight_fts,
            weight_semantic,
        } => {
            let db_path = cli.db.as_ref().expect("db file missing");
            let options = gulfi::cli::search::SearchCliOptions {
                query,
                doc,
                strategy: strategy.into(),
                filters,
                limit: if no_limit { None } else { Some(limit) },
                format,
                cols,
                k_neighbors,
                weight_fts,
                weight_semantic,
            };

            gulfi::cli::search::handle(db_path, &options, &config.embedding_provider)?;
        }
        Command::Backup { output, overwrite } => {
            let log_level = cli.loglevel.as_deref().unwrap_or(&config.app_settings.log_level);
            let subscriber = get_subscriber(
                log_level,
                config.app_settings.log_file.as_deref(),
                config.app_settings.log_format,
                ansi,
            );
            init_subscriber(subscriber);
            let db_path = cli.db.as_ref().expect("db file missing");
            let start = Instant::now();

            gulfi::ingest::backup_database(db_path, &output, overwrite)?;

            info!(
                source = %db_path.display(),
                output = %output.display(),
                elapsed_ms = start.elapsed().as_millis(),
                "Database backup completed"
            );
        }
        Command::Openapi { .. } => unreachable!("handled before loading config"),
    }

    Ok(())
}
