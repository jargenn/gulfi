use secrecy::SecretString;
use serde::Deserialize;
use std::{
    fs::{DirBuilder, OpenOptions, read_to_string},
    io::Write as _,
    net::{IpAddr, Ipv4Addr},
    path::{Path, PathBuf},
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

fn deserialize_u16_from_str_or_num<'de, D>(deserializer: D) -> Result<u16, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum StringOrU16 {
        Num(u16),
        Str(String),
    }

    match StringOrU16::deserialize(deserializer)? {
        StringOrU16::Num(n) => Ok(n),
        StringOrU16::Str(s) => s.trim().parse::<u16>().map_err(serde::de::Error::custom),
    }
}

#[derive(Deserialize, Debug, Clone)]
#[serde(default)]
pub struct ApplicationSettings {
    pub name: String,
    #[serde(deserialize_with = "deserialize_u16_from_str_or_num")]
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

/// Resolves the default configuration file path using XDG conventions
/// (`$XDG_CONFIG_HOME/gulfi/config.yml`, falling back to `$HOME/.config/gulfi/config.yml`).
#[must_use]
pub fn default_config_path() -> PathBuf {
    let xdg = std::env::var("XDG_CONFIG_HOME").ok();
    let home = std::env::var("HOME").ok();
    default_config_path_with(xdg.as_deref(), home.as_deref())
}

/// Pure helper for [`default_config_path`], suitable for deterministic testing.
#[must_use]
pub fn default_config_path_with(xdg_config_home: Option<&str>, home: Option<&str>) -> PathBuf {
    if let Some(xdg) = xdg_config_home.map(str::trim).filter(|s| !s.is_empty()) {
        return PathBuf::from(xdg).join("gulfi").join("config.yml");
    }
    if let Some(home) = home.map(str::trim).filter(|s| !s.is_empty()) {
        return PathBuf::from(home).join(".config").join("gulfi").join("config.yml");
    }
    PathBuf::from("configuration").join("config.yml")
}

/// Renders a YAML configuration file matching [`Settings::default()`].
#[must_use]
pub fn render_default_config_yaml(settings: &Settings) -> String {
    format!(
        r#"# Gulfi Configuration
app_settings:
  name: "{}"
  port: {}
  host: "{}"
  log_level: "{}"
  log_file: "{}"
  open_browser: {}
embedding_provider:
  endpoint_url: "{}"
  # auth_token: "your-secret-token-here"
  model: "{}"
  # dimensions: 1536
  # encoding_format: "float"
  chunk_size: {}
  concurrency: {}
  base_delay_secs: {}
db_settings:
  path: "{}"
"#,
        settings.app_settings.name,
        settings.app_settings.port,
        settings.app_settings.host,
        settings.app_settings.log_level,
        settings.app_settings.log_file.display(),
        settings.app_settings.open_browser,
        settings.embedding_provider.endpoint_url,
        settings.embedding_provider.model,
        settings.embedding_provider.chunk_size,
        settings.embedding_provider.concurrency,
        settings.embedding_provider.base_delay_secs,
        settings.db_settings.path.display(),
    )
}

/// Ensures a configuration file exists at `path`, creating parent directories and writing
/// [`Settings::default()`] as YAML if the file is missing or empty.
///
/// Returns `Ok(true)` if the file was created/populated, or `Ok(false)` if a non-empty file
/// already existed.
pub fn ensure_default_config_file(path: &Path) -> std::io::Result<bool> {
    if path.exists() {
        let contents = read_to_string(path)?;
        if !contents.trim().is_empty() {
            return Ok(false);
        }
    }

    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        DirBuilder::new().recursive(true).create(parent)?;
    }

    let defaults = Settings::default();
    let yaml = render_default_config_yaml(&defaults);
    let mut file = OpenOptions::new().write(true).create(true).truncate(true).open(path)?;
    file.write_all(yaml.as_bytes())?;
    Ok(true)
}

/// Loads configuration from `config_path` if provided, or from [`default_config_path()`].
///
/// When `config_path` is `None` and the default XDG config file does not exist yet, Gulfi
/// writes [`Settings::default()`] to that path and returns the default settings.
pub fn get_configuration_from(config_path: Option<&Path>) -> Result<Settings, config::ConfigError> {
    let path = match config_path {
        Some(custom) => custom.to_path_buf(),
        None => {
            let default_path = default_config_path();
            ensure_default_config_file(&default_path).map_err(|err| {
                config::ConfigError::Message(format!(
                    "Failed to create default config file at '{}': {err}",
                    default_path.display()
                ))
            })?;
            default_path
        }
    };

    let settings =
        config::Config::builder().add_source(config::File::from(path).required(true)).build()?;

    settings.try_deserialize()
}

pub fn get_configuration() -> Result<Settings, config::ConfigError> {
    get_configuration_from(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(prefix: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock should be after UNIX_EPOCH")
            .as_nanos();
        std::env::temp_dir().join(format!("gulfi_{prefix}_{nanos}"))
    }

    #[test]
    fn default_config_path_prefers_xdg_config_home() {
        let path = default_config_path_with(Some("/custom/xdg"), Some("/home/alice"));
        assert_eq!(path, PathBuf::from("/custom/xdg/gulfi/config.yml"));
    }

    #[test]
    fn default_config_path_falls_back_to_home_dot_config() {
        let path = default_config_path_with(None, Some("/home/alice"));
        assert_eq!(path, PathBuf::from("/home/alice/.config/gulfi/config.yml"));

        let empty_xdg = default_config_path_with(Some("  "), Some("/home/alice"));
        assert_eq!(empty_xdg, PathBuf::from("/home/alice/.config/gulfi/config.yml"));
    }

    #[test]
    fn ensure_default_config_writes_and_roundtrips_defaults() {
        let dir = unique_temp_dir("cfg_default");
        let cfg_path = dir.join("gulfi").join("config.yml");

        let created = ensure_default_config_file(&cfg_path).expect("should create default config");
        assert!(created);
        assert!(cfg_path.exists());

        let created_again =
            ensure_default_config_file(&cfg_path).expect("second call should be a no-op");
        assert!(!created_again);

        let loaded = get_configuration_from(Some(&cfg_path)).expect("should load written config");
        let defaults = Settings::default();
        assert_eq!(loaded.app_settings.name, defaults.app_settings.name);
        assert_eq!(loaded.app_settings.port, defaults.app_settings.port);
        assert_eq!(loaded.app_settings.host, defaults.app_settings.host);
        assert_eq!(loaded.app_settings.log_level, defaults.app_settings.log_level);
        assert_eq!(loaded.app_settings.log_file, defaults.app_settings.log_file);
        assert_eq!(loaded.app_settings.open_browser, defaults.app_settings.open_browser);
        assert_eq!(
            loaded.embedding_provider.endpoint_url,
            defaults.embedding_provider.endpoint_url
        );
        assert!(loaded.embedding_provider.auth_token.is_none());
        assert_eq!(loaded.embedding_provider.model, defaults.embedding_provider.model);
        assert_eq!(loaded.embedding_provider.chunk_size, defaults.embedding_provider.chunk_size);
        assert_eq!(loaded.embedding_provider.concurrency, defaults.embedding_provider.concurrency);
        assert_eq!(
            loaded.embedding_provider.base_delay_secs,
            defaults.embedding_provider.base_delay_secs
        );
        assert_eq!(loaded.db_settings.path, defaults.db_settings.path);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn custom_config_path_loads_overrides_and_errors_when_missing() {
        let dir = unique_temp_dir("cfg_custom");
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let custom_path = dir.join("alt.yml");
        std::fs::write(
            &custom_path,
            "app_settings:\n  port: 4545\ndb_settings:\n  path: \"/tmp/custom.db\"\n",
        )
        .expect("write custom config");

        let loaded = get_configuration_from(Some(&custom_path)).expect("load custom config");
        assert_eq!(loaded.app_settings.port, 4545);
        assert_eq!(loaded.db_settings.path, PathBuf::from("/tmp/custom.db"));
        // Unspecified fields retain defaults via #[serde(default)].
        assert_eq!(loaded.app_settings.name, "gulfi");

        let missing = dir.join("does-not-exist.yml");
        assert!(get_configuration_from(Some(&missing)).is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
