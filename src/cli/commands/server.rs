use crate::server::{
    configuration::{Settings, get_configuration},
    startup::run_server_with_hook,
    telemetry::{get_subscriber, init_subscriber},
};
use std::{net::IpAddr, path::PathBuf, time::Instant};

use crate::cli::CliError;
use crate::cli::info::print_startup_info;
use crate::cli::osc7501::ProgramStatus;

pub struct ServerOverrides {
    interface: Option<IpAddr>,
    port: Option<u16>,
    db_path: Option<PathBuf>,
    pool_size: Option<usize>,
}

impl ServerOverrides {
    pub fn new(
        interface: Option<IpAddr>,
        port: Option<u16>,
        db_path: Option<PathBuf>,
        pool_size: Option<usize>,
    ) -> Self {
        Self { interface, port, db_path, pool_size }
    }

    pub fn apply_to_config(self, config: &mut Settings) {
        if let Some(pool_size) = self.pool_size {
            config.db_settings.pool_size = pool_size;
        }
        if let Some(db_path) = self.db_path {
            config.db_settings.path = db_path;
        }
        if let Some(interface) = self.interface {
            config.app_settings.host = interface;
        }
        if let Some(port) = self.port {
            config.app_settings.port = port;
        }
    }
}

pub fn start_server(overrides: ServerOverrides, open: bool) -> Result<(), CliError> {
    let start = Instant::now();

    let mut configuration = get_configuration()?;
    overrides.apply_to_config(&mut configuration);

    print_startup_info(Some(&configuration.db_settings.path));

    let subscriber = get_subscriber("info".into());
    init_subscriber(subscriber);
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;

    ProgramStatus::working("Starting server...").emit();

    let result = rt.block_on(run_server_with_hook(configuration, start, open, |url| {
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
