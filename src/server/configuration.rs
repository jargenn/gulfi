use secrecy::SecretString;
use serde::Deserialize;
use serde_aux::field_attributes::deserialize_number_from_string;
use std::{net::IpAddr, path::PathBuf};

#[derive(Deserialize, Debug, Clone)]
pub struct Settings {
    pub app_settings: ApplicationSettings,
    pub embedding_provider: EmbeddingProviderSettings,
    pub db_settings: DatabaseSettings,
}

#[derive(Deserialize, Debug, Clone)]
pub struct DatabaseSettings {
    pub path: PathBuf,
}

fn default_embedding_model() -> String {
    crate::ingest::DEFAULT_EMBEDDING_MODEL.to_owned()
}

#[derive(Deserialize, Debug, Clone)]
pub struct EmbeddingProviderSettings {
    pub endpoint_url: String,
    #[serde(default)]
    pub auth_token: Option<SecretString>,
    #[serde(default = "default_embedding_model")]
    pub model: String,
    #[serde(default)]
    pub dimensions: Option<usize>,
    #[serde(default)]
    pub encoding_format: Option<String>,
}

#[derive(Deserialize, Debug, Clone)]
pub struct ApplicationSettings {
    pub name: String,
    #[serde(deserialize_with = "deserialize_number_from_string")]
    pub port: u16,
    pub host: IpAddr,
}

impl ApplicationSettings {
    #[must_use]
    pub fn new(name: String, port: u16, host: IpAddr) -> Self {
        Self { name, port, host }
    }
}

pub fn get_configuration() -> Result<Settings, config::ConfigError> {
    let base_path = std::env::current_dir().expect("Failed to determine the current directory");
    let config_dir = base_path.join("configuration");
    // let env: Environment = std::env::var("APP_ENVIRONMENT")
    //     .unwrap_or_else(|_| "local".into())
    //     .try_into()
    //     .expect("Failed to parse APP_ENVIRONMENT.");

    let settings = config::Config::builder()
        .add_source(config::File::from(config_dir.join("config")).required(true))
        // .add_source(config::File::from(config_dir.join(env.as_str())).required(true))
        // .add_source(config::Environment::with_prefix("app").separator("__"))
        .build()
        .expect("Failed to read config file");

    let settings: Settings =
        settings.try_deserialize().expect("Failed to deserialize the config into Settings struct");

    Ok(settings)
}
