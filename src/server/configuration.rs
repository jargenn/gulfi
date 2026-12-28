use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use std::{
    collections::HashMap,
    fs::{DirBuilder, OpenOptions, read_to_string},
    io::Write as _,
    net::{IpAddr, Ipv4Addr},
    path::{Path, PathBuf},
};

fn deserialize_null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    T: Default + Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Ok(Option::deserialize(deserializer)?.unwrap_or_default())
}

fn deserialize_optional_path<'de, D>(deserializer: D) -> Result<Option<PathBuf>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let opt = Option::<String>::deserialize(deserializer)?;
    Ok(opt.and_then(|s| {
        let trimmed = s.trim();
        if trimmed.is_empty() { None } else { Some(PathBuf::from(trimmed)) }
    }))
}

#[derive(Deserialize, Debug, Clone, Copy, Default, PartialEq, Eq, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum LogFormat {
    #[default]
    Compact,
    Json,
}

impl std::fmt::Display for LogFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LogFormat::Compact => f.write_str("compact"),
            LogFormat::Json => f.write_str("json"),
        }
    }
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(default)]
pub struct Settings {
    pub app_settings: ApplicationSettings,
    pub embedding_provider: EmbeddingProviderSettings,
    pub db_settings: DatabaseSettings,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub auth_settings: AuthSettings,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub tls_settings: TlsSettings,
    #[serde(deserialize_with = "deserialize_null_default")]
    pub branding_settings: BrandingSettings,
}

#[derive(Deserialize, Debug, Clone, Default, PartialEq, Eq)]
#[serde(default)]
pub struct BrandingSettings {
    #[serde(deserialize_with = "deserialize_optional_path")]
    pub logo_path: Option<PathBuf>,
    #[serde(deserialize_with = "deserialize_optional_path")]
    pub login_image_path: Option<PathBuf>,
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(default)]
pub struct TlsSettings {
    pub cert_path: Option<PathBuf>,
    pub key_path: Option<PathBuf>,
    pub redirect_http_port: Option<u16>,
}

impl TlsSettings {
    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.cert_path.is_some() && self.key_path.is_some()
    }

    pub fn validate(&self) -> Result<(), String> {
        match (&self.cert_path, &self.key_path) {
            (Some(_), None) => {
                Err("tls_settings.cert_path is set without tls_settings.key_path".to_owned())
            }
            (None, Some(_)) => {
                Err("tls_settings.key_path is set without tls_settings.cert_path".to_owned())
            }
            (None, None) if self.redirect_http_port.is_some() => {
                Err("tls_settings.redirect_http_port requires both cert_path and key_path"
                    .to_owned())
            }
            _ => Ok(()),
        }
    }
}

#[derive(Deserialize, Debug, Clone)]
#[serde(default)]
pub struct AuthSettings {
    pub password: Option<SecretString>,
    pub api_token: Option<SecretString>,
    pub session_ttl_hours: u64,
    pub allow_unauthenticated_remote: bool,
}

impl Default for AuthSettings {
    fn default() -> Self {
        Self {
            password: None,
            api_token: None,
            session_ttl_hours: 168,
            allow_unauthenticated_remote: false,
        }
    }
}

impl AuthSettings {
    #[must_use]
    pub fn has_password(&self) -> bool {
        self.password.as_ref().is_some_and(|s| !s.expose_secret().trim().is_empty())
    }

    #[must_use]
    pub fn has_api_token(&self) -> bool {
        self.api_token.as_ref().is_some_and(|s| !s.expose_secret().trim().is_empty())
    }

    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.has_password() || self.has_api_token()
    }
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
    #[serde(deserialize_with = "deserialize_optional_path")]
    pub log_file: Option<PathBuf>,
    pub log_format: LogFormat,
    pub open_browser: bool,
}

impl Default for ApplicationSettings {
    fn default() -> Self {
        Self {
            name: "gulfi".to_owned(),
            port: 3000,
            host: IpAddr::V4(Ipv4Addr::LOCALHOST),
            log_level: "info".to_owned(),
            log_file: Some(PathBuf::from("./gulfi.log")),
            log_format: LogFormat::Compact,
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

/// Resolves the configuration path from an optional CLI override, falling back to
/// [`default_config_path()`].
#[must_use]
pub fn resolve_config_path(config_path: Option<&Path>) -> PathBuf {
    match config_path {
        Some(custom) => custom.to_path_buf(),
        None => default_config_path(),
    }
}

fn yaml_quote(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 2);
    out.push('"');
    for ch in raw.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

/// Renders a YAML configuration file representing `settings`.
#[must_use]
pub fn render_config_yaml(settings: &Settings) -> String {
    let log_file_line = match &settings.app_settings.log_file {
        Some(p) => format!("  log_file: {}", yaml_quote(&p.display().to_string())),
        None => "  log_file: null".to_owned(),
    };
    let auth_line = match &settings.embedding_provider.auth_token {
        Some(token) if !token.expose_secret().trim().is_empty() => {
            format!("  auth_token: {}", yaml_quote(token.expose_secret()))
        }
        _ => "  # auth_token: \"your-secret-token-here\"".to_owned(),
    };
    let dimensions_line = match settings.embedding_provider.dimensions {
        Some(dim) => format!("  dimensions: {dim}"),
        None => "  # dimensions: 1536".to_owned(),
    };
    let encoding_line = match &settings.embedding_provider.encoding_format {
        Some(fmt) if !fmt.trim().is_empty() => {
            format!("  encoding_format: {}", yaml_quote(fmt))
        }
        _ => "  # encoding_format: \"float\"".to_owned(),
    };
    let password_line = match &settings.auth_settings.password {
        Some(pw) if !pw.expose_secret().trim().is_empty() => {
            format!("  password: {}", yaml_quote(pw.expose_secret()))
        }
        _ => "  # password: \"your-admin-password-or-argon2-hash\"".to_owned(),
    };
    let api_token_line = match &settings.auth_settings.api_token {
        Some(tok) if !tok.expose_secret().trim().is_empty() => {
            format!("  api_token: {}", yaml_quote(tok.expose_secret()))
        }
        _ => "  # api_token: \"your-static-bearer-token\"".to_owned(),
    };
    let cert_line = match &settings.tls_settings.cert_path {
        Some(p) => format!("  cert_path: {}", yaml_quote(&p.display().to_string())),
        None => "  # cert_path: \"/etc/letsencrypt/live/example.com/fullchain.pem\"".to_owned(),
    };
    let key_line = match &settings.tls_settings.key_path {
        Some(p) => format!("  key_path: {}", yaml_quote(&p.display().to_string())),
        None => "  # key_path: \"/etc/letsencrypt/live/example.com/privkey.pem\"".to_owned(),
    };
    let redirect_line = match settings.tls_settings.redirect_http_port {
        Some(port) => format!("  redirect_http_port: {port}"),
        None => "  # redirect_http_port: 80".to_owned(),
    };
    let logo_line = match &settings.branding_settings.logo_path {
        Some(p) => format!("  logo_path: {}", yaml_quote(&p.display().to_string())),
        None => "  # logo_path: \"/path/to/logo.png\"".to_owned(),
    };
    let login_image_line = match &settings.branding_settings.login_image_path {
        Some(p) => format!("  login_image_path: {}", yaml_quote(&p.display().to_string())),
        None => "  # login_image_path: \"/path/to/login-image.png\"".to_owned(),
    };

    format!(
        "# Gulfi Configuration
app_settings:
  name: {}
  port: {}
  host: {}
  log_level: {}
{}
  log_format: {}
  open_browser: {}
embedding_provider:
  endpoint_url: {}
{}
  model: {}
{}
{}
  chunk_size: {}
  concurrency: {}
  base_delay_secs: {}
db_settings:
  path: {}
auth_settings:
{}
{}
  session_ttl_hours: {}
  allow_unauthenticated_remote: {}
tls_settings:
{}
{}
{}
branding_settings:
{}
{}
",
        yaml_quote(&settings.app_settings.name),
        settings.app_settings.port,
        yaml_quote(&settings.app_settings.host.to_string()),
        yaml_quote(&settings.app_settings.log_level),
        log_file_line,
        yaml_quote(&settings.app_settings.log_format.to_string()),
        settings.app_settings.open_browser,
        yaml_quote(&settings.embedding_provider.endpoint_url),
        auth_line,
        yaml_quote(&settings.embedding_provider.model),
        dimensions_line,
        encoding_line,
        settings.embedding_provider.chunk_size,
        settings.embedding_provider.concurrency,
        settings.embedding_provider.base_delay_secs,
        yaml_quote(&settings.db_settings.path.display().to_string()),
        password_line,
        api_token_line,
        settings.auth_settings.session_ttl_hours,
        settings.auth_settings.allow_unauthenticated_remote,
        cert_line,
        key_line,
        redirect_line,
        logo_line,
        login_image_line,
    )
}

/// Renders a YAML configuration file matching [`Settings::default()`].
#[must_use]
pub fn render_default_config_yaml(settings: &Settings) -> String {
    render_config_yaml(settings)
}

/// Persists `settings` to `path` as YAML, creating parent directories if necessary.
pub fn write_config_file(path: &Path, settings: &Settings) -> std::io::Result<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        DirBuilder::new().recursive(true).create(parent)?;
    }

    let yaml = render_config_yaml(settings);
    let mut file = OpenOptions::new().write(true).create(true).truncate(true).open(path)?;
    file.write_all(yaml.as_bytes())?;
    Ok(())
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

    let defaults = Settings::default();
    write_config_file(path, &defaults)?;
    Ok(true)
}

/// Loads configuration from `config_path` if provided, or from [`default_config_path()`],
/// applying `GULFI_*` environment variable overrides (using `__` for nested fields).
///
/// When `config_path` is `None` and the default XDG config file does not exist yet, Gulfi
/// writes [`Settings::default()`] to that path and returns the default settings.
pub fn get_configuration_from(config_path: Option<&Path>) -> Result<Settings, config::ConfigError> {
    get_configuration_from_with_env(config_path, None)
}

/// Loads configuration with an optional explicit environment map (primarily for deterministic tests).
// gulfi[impl deploy.config.env-overrides]
pub fn get_configuration_from_with_env(
    config_path: Option<&Path>,
    env_override: Option<HashMap<String, String>>,
) -> Result<Settings, config::ConfigError> {
    let path = if let Some(custom) = config_path {
        custom.to_path_buf()
    } else {
        let default_path = default_config_path();
        ensure_default_config_file(&default_path).map_err(|err| {
            config::ConfigError::Message(format!(
                "Failed to create default config file at '{}': {err}",
                default_path.display()
            ))
        })?;
        default_path
    };

    let mut env = config::Environment::with_prefix("GULFI")
        .prefix_separator("_")
        .separator("__")
        .try_parsing(true)
        .ignore_empty(false);
    if let Some(map) = env_override {
        env = env.source(Some(map));
    }

    let settings = config::Config::builder()
        .add_source(config::File::from(path).required(true))
        .add_source(env)
        .build()?;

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

    #[test]
    fn env_overrides_take_precedence_over_yaml_file() {
        let dir = unique_temp_dir("cfg_env_override");
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let cfg_path = dir.join("config.yml");
        ensure_default_config_file(&cfg_path).expect("write default config");

        let env = HashMap::from([
            ("GULFI_APP_SETTINGS__HOST".to_owned(), "0.0.0.0".to_owned()),
            ("GULFI_APP_SETTINGS__PORT".to_owned(), "443".to_owned()),
            ("GULFI_APP_SETTINGS__LOG_FILE".to_owned(), String::new()),
            ("GULFI_APP_SETTINGS__LOG_FORMAT".to_owned(), "json".to_owned()),
            ("GULFI_DB_SETTINGS__PATH".to_owned(), "/var/lib/gulfi/gulfi.db".to_owned()),
            ("GULFI_EMBEDDING_PROVIDER__AUTH_TOKEN".to_owned(), "sk-env-secret".to_owned()),
            ("GULFI_AUTH_SETTINGS__PASSWORD".to_owned(), "admin-env-pass".to_owned()),
            ("GULFI_AUTH_SETTINGS__ALLOW_UNAUTHENTICATED_REMOTE".to_owned(), "true".to_owned()),
            ("GULFI_TLS_SETTINGS__CERT_PATH".to_owned(), "/etc/gulfi/fullchain.pem".to_owned()),
            ("GULFI_TLS_SETTINGS__KEY_PATH".to_owned(), "/etc/gulfi/privkey.pem".to_owned()),
            ("GULFI_TLS_SETTINGS__REDIRECT_HTTP_PORT".to_owned(), "80".to_owned()),
            ("GULFI_BRANDING_SETTINGS__LOGO_PATH".to_owned(), "/etc/gulfi/logo.png".to_owned()),
            (
                "GULFI_BRANDING_SETTINGS__LOGIN_IMAGE_PATH".to_owned(),
                "/etc/gulfi/login.webp".to_owned(),
            ),
        ]);

        let loaded = get_configuration_from_with_env(Some(&cfg_path), Some(env))
            .expect("load config with env overrides");
        assert_eq!(loaded.app_settings.host, IpAddr::V4(Ipv4Addr::UNSPECIFIED));
        assert_eq!(loaded.app_settings.port, 443);
        assert_eq!(loaded.app_settings.log_file, None);
        assert_eq!(loaded.app_settings.log_format, LogFormat::Json);
        assert_eq!(loaded.db_settings.path, PathBuf::from("/var/lib/gulfi/gulfi.db"));
        assert_eq!(
            loaded.embedding_provider.auth_token.as_ref().map(ExposeSecret::expose_secret),
            Some("sk-env-secret")
        );
        assert_eq!(
            loaded.auth_settings.password.as_ref().map(ExposeSecret::expose_secret),
            Some("admin-env-pass")
        );
        assert!(loaded.auth_settings.allow_unauthenticated_remote);
        assert_eq!(loaded.tls_settings.cert_path, Some(PathBuf::from("/etc/gulfi/fullchain.pem")));
        assert_eq!(loaded.tls_settings.key_path, Some(PathBuf::from("/etc/gulfi/privkey.pem")));
        assert_eq!(loaded.tls_settings.redirect_http_port, Some(80));
        assert_eq!(loaded.branding_settings.logo_path, Some(PathBuf::from("/etc/gulfi/logo.png")));
        assert_eq!(
            loaded.branding_settings.login_image_path,
            Some(PathBuf::from("/etc/gulfi/login.webp"))
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn render_config_yaml_roundtrips_disabled_log_file_and_json_format() {
        let dir = unique_temp_dir("cfg_roundtrip_journald");
        let cfg_path = dir.join("config.yml");
        let mut settings = Settings::default();
        settings.app_settings.log_file = None;
        settings.app_settings.log_format = LogFormat::Json;
        settings.branding_settings.logo_path = Some(PathBuf::from("/etc/gulfi/logo.svg"));
        settings.branding_settings.login_image_path = Some(PathBuf::from("/etc/gulfi/hero.png"));

        write_config_file(&cfg_path, &settings).expect("write yaml");
        let loaded = get_configuration_from_with_env(Some(&cfg_path), Some(HashMap::new()))
            .expect("reload yaml");
        assert_eq!(loaded.app_settings.log_file, None);
        assert_eq!(loaded.app_settings.log_format, LogFormat::Json);
        assert_eq!(loaded.branding_settings.logo_path, Some(PathBuf::from("/etc/gulfi/logo.svg")));
        assert_eq!(
            loaded.branding_settings.login_image_path,
            Some(PathBuf::from("/etc/gulfi/hero.png"))
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
