use crate::server::{
    configuration::{LogFormat, Settings},
    startup::run_server_with_hook,
    telemetry::{get_subscriber, init_subscriber, stdout_supports_ansi},
};
use std::{net::IpAddr, path::PathBuf, time::Instant};

use crate::cli::CliError;
use crate::cli::info::print_startup_info;
use crate::cli::osc7501::ProgramStatus;

pub struct ServerOverrides {
    interface: Option<IpAddr>,
    port: Option<u16>,
    db_path: Option<PathBuf>,
    log_level: Option<String>,
    open_browser: bool,
    no_log_file: bool,
    log_format: Option<LogFormat>,
}

impl ServerOverrides {
    pub fn new(
        interface: Option<IpAddr>,
        port: Option<u16>,
        db_path: Option<PathBuf>,
        log_level: Option<String>,
        open_browser: bool,
        no_log_file: bool,
        log_format: Option<LogFormat>,
    ) -> Self {
        Self { interface, port, db_path, log_level, open_browser, no_log_file, log_format }
    }

    pub fn apply_to_config(self, config: &mut Settings) {
        if let Some(db_path) = self.db_path {
            config.db_settings.path = db_path;
        }
        if let Some(interface) = self.interface {
            config.app_settings.host = interface;
        }
        if let Some(port) = self.port {
            config.app_settings.port = port;
        }
        if let Some(log_level) = self.log_level {
            config.app_settings.log_level = log_level;
        }
        if self.open_browser {
            config.app_settings.open_browser = true;
        }
        if self.no_log_file {
            config.app_settings.log_file = None;
        }
        if let Some(log_format) = self.log_format {
            config.app_settings.log_format = log_format;
        }
    }
}

pub fn start_server(
    mut configuration: Settings,
    config_path: PathBuf,
    overrides: ServerOverrides,
) -> Result<(), CliError> {
    let start = Instant::now();

    overrides.apply_to_config(&mut configuration);

    print_startup_info(Some(&configuration.db_settings.path));

    let ansi =
        configuration.app_settings.log_format == LogFormat::Compact && stdout_supports_ansi();
    let subscriber = get_subscriber(
        &configuration.app_settings.log_level,
        configuration.app_settings.log_file.as_deref(),
        configuration.app_settings.log_format,
        ansi,
    );
    init_subscriber(subscriber);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;

    ProgramStatus::working("Starting server...").emit();

    let open = configuration.app_settings.open_browser;
    let result =
        rt.block_on(run_server_with_hook(configuration, config_path, start, open, |url| {
            let msg = format!("Serving at {url}");
            ProgramStatus::idle(&msg).emit();
        }));

    match result {
        Ok(()) => {
            ProgramStatus::clear().emit();
            Ok(())
        }
        Err(err) => {
            let msg = format!("Server failed: {err}");
            ProgramStatus::error(&msg).emit();
            Err(err.into())
        }
    }
}
