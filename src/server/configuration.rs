use secrecy::SecretString;
use serde::Deserialize;
use serde_aux::field_attributes::deserialize_number_from_string;
use std::{
    net::{IpAddr, Ipv4Addr},
    path::PathBuf,
};

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(default)]
pub struct Settings {
    pub app_settings: ApplicationSettings,
    pub embedding_provider: EmbeddingProviderSettings,
    pub db_settings: DatabaseSettings,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(default)]
pub struct DatabaseSettings {
    pub path: PathBuf,
}

impl Default for DatabaseSettings {
    fn default() -> Self {
        Self { path: PathBuf::from("./gulfi.db") }
    }
}

#[derive(Deserialize, Debug, Clone)]
#[serde(default)]
pub struct EmbeddingProviderSettings {
    pub endpoint_url: String,
    pub auth_token: Option<SecretString>,
    pub model: String,
    pub dimensions: Option<usize>,
    pub encoding_format: Option<String>,
    pub chunk_size: usize,
    pub concurrency: usize,
    pub base_delay_secs: u64,
}

impl Default for EmbeddingProviderSettings {
    fn default() -> Self {
        Self {
            endpoint_url: "https://api.openai.com/v1/embeddings".to_owned(),
            auth_token: None,
            model: crate::ingest::DEFAULT_EMBEDDING_MODEL.to_owned(),
            dimensions: None,
            encoding_format: None,
            chunk_size: 512,
            concurrency: 4,
            base_delay_secs: 2,
        }
    }
}

#[derive(Deserialize, Debug, Clone)]
#[serde(default)]
pub struct ApplicationSettings {
    pub name: String,
    #[serde(deserialize_with = "deserialize_number_from_string")]
    pub port: u16,
    pub host: IpAddr,
    pub log_level: String,
    pub log_file: PathBuf,
    pub open_browser: bool,
}

impl Default for ApplicationSettings {
    fn default() -> Self {
        Self {
            name: "gulfi".to_owned(),
            port: 3000,
            host: IpAddr::V4(Ipv4Addr::LOCALHOST),
            log_level: "info".to_owned(),
            log_file: PathBuf::from("./gulfi.log"),
            open_browser: false,
        }
    }
}

impl ApplicationSettings {
    #[must_use]
    pub fn new(name: String, port: u16, host: IpAddr) -> Self {
        Self { name, port, host, ..Self::default() }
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
