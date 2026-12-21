use crate::cli::CliError;
use crate::server::configuration::{default_config_path, ensure_default_config_file};

pub fn create_config_template() -> Result<(), CliError> {
    let config_path = default_config_path();
    if ensure_default_config_file(&config_path)? {
        println!("✅ Default config created at {}", config_path.display());
    }
    Ok(())
}
