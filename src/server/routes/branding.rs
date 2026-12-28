use std::{fs, path::Path, sync::Arc};

use axum::{
    extract::State,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use mime_guess::from_path;
use tracing::warn;

use crate::server::{configuration::BrandingSettings, startup::ServerState};

const DEFAULT_LOGO_SVG: &[u8] = include_bytes!("../assets/default-logo.svg");
const DEFAULT_LOGIN_IMAGE_SVG: &[u8] = include_bytes!("../assets/default-login-image.svg");
const SVG_MIME: &str = "image/svg+xml";
const MAX_BRANDING_IMAGE_BYTES: usize = 10 * 1024 * 1024;

const ALLOWED_IMAGE_MIMES: &[&str] = &[
    "image/png",
    "image/jpeg",
    "image/webp",
    "image/gif",
    "image/svg+xml",
    "image/avif",
    "image/x-icon",
    "image/vnd.microsoft.icon",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrandingAsset {
    pub bytes: Arc<[u8]>,
    pub content_type: String,
    pub is_default: bool,
}

impl BrandingAsset {
    fn default_logo() -> Self {
        Self {
            bytes: Arc::from(DEFAULT_LOGO_SVG),
            content_type: SVG_MIME.to_owned(),
            is_default: true,
        }
    }

    fn default_login_image() -> Self {
        Self {
            bytes: Arc::from(DEFAULT_LOGIN_IMAGE_SVG),
            content_type: SVG_MIME.to_owned(),
            is_default: true,
        }
    }

    fn to_http_response(&self) -> Response {
        let mut headers = HeaderMap::new();
        if let Ok(val) = HeaderValue::from_str(&self.content_type) {
            headers.insert(header::CONTENT_TYPE, val);
        }
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
        (StatusCode::OK, headers, self.bytes.to_vec()).into_response()
    }
}

#[derive(Debug, Clone)]
pub struct BrandingRuntime {
    pub logo: BrandingAsset,
    pub login_image: BrandingAsset,
}

impl Default for BrandingRuntime {
    fn default() -> Self {
        Self {
            logo: BrandingAsset::default_logo(),
            login_image: BrandingAsset::default_login_image(),
        }
    }
}

impl BrandingRuntime {
    #[must_use]
    pub fn from_settings(settings: &BrandingSettings) -> Self {
        let logo = load_or_default(
            "branding_settings.logo_path",
            settings.logo_path.as_deref(),
            BrandingAsset::default_logo,
            MAX_BRANDING_IMAGE_BYTES,
        );
        let login_image = load_or_default(
            "branding_settings.login_image_path",
            settings.login_image_path.as_deref(),
            BrandingAsset::default_login_image,
            MAX_BRANDING_IMAGE_BYTES,
        );

        Self { logo, login_image }
    }
}

fn load_or_default<F>(
    setting_name: &str,
    path: Option<&Path>,
    fallback: F,
    max_bytes: usize,
) -> BrandingAsset
where
    F: FnOnce() -> BrandingAsset,
{
    let Some(path) = path else {
        return fallback();
    };

    let Some(mime) = from_path(path).first() else {
        warn!(
            setting = setting_name,
            path = %path.display(),
            "Could not infer image MIME type from file extension; falling back to default SVG"
        );
        return fallback();
    };

    let mime_str = mime.essence_str();
    if !ALLOWED_IMAGE_MIMES.contains(&mime_str) {
        warn!(
            setting = setting_name,
            path = %path.display(),
            mime = mime_str,
            "Unsupported branding image MIME type; falling back to default SVG"
        );
        return fallback();
    }

    let metadata = match fs::metadata(path) {
        Ok(meta) => meta,
        Err(err) => {
            warn!(
                setting = setting_name,
                path = %path.display(),
                error = %err,
                "Failed to read branding image metadata; falling back to default SVG"
            );
            return fallback();
        }
    };

    if metadata.len() == 0 {
        warn!(
            setting = setting_name,
            path = %path.display(),
            "Configured branding image file is empty; falling back to default SVG"
        );
        return fallback();
    }

    if metadata.len() > max_bytes as u64 {
        warn!(
            setting = setting_name,
            path = %path.display(),
            size_bytes = metadata.len(),
            max_bytes,
            "Configured branding image exceeds maximum allowed size; falling back to default SVG"
        );
        return fallback();
    }

    match fs::read(path) {
        Ok(bytes) if !bytes.is_empty() && bytes.len() <= max_bytes => BrandingAsset {
            bytes: Arc::from(bytes),
            content_type: mime_str.to_owned(),
            is_default: false,
        },
        Ok(_) => {
            warn!(
                setting = setting_name,
                path = %path.display(),
                "Configured branding image size was invalid after reading; falling back to default SVG"
            );
            fallback()
        }
        Err(err) => {
            warn!(
                setting = setting_name,
                path = %path.display(),
                error = %err,
                "Failed to read branding image file; falling back to default SVG"
            );
            fallback()
        }
    }
}

/// `GET /api/auth/branding/logo`
#[utoipa::path(
    get,
    path = "/api/auth/branding/logo",
    tag = "auth",
    responses(
        (status = 200, description = "Configured login logo image or embedded default SVG", content_type = "image/svg+xml")
    )
)]
pub async fn branding_logo(State(app): State<ServerState>) -> Response {
    app.branding.logo.to_http_response()
}

/// `GET /api/auth/branding/login-image`
#[utoipa::path(
    get,
    path = "/api/auth/branding/login-image",
    tag = "auth",
    responses(
        (status = 200, description = "Configured login right-panel image or embedded default SVG", content_type = "image/svg+xml")
    )
)]
pub async fn branding_login_image(State(app): State<ServerState>) -> Response {
    app.branding.login_image.to_http_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(prefix: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock should be after UNIX_EPOCH")
            .as_nanos();
        std::env::temp_dir().join(format!("gulfi_{prefix}_{nanos}"))
    }

    #[test]
    fn uses_embedded_defaults_when_paths_unset() {
        let runtime = BrandingRuntime::from_settings(&BrandingSettings::default());
        assert!(runtime.logo.is_default);
        assert_eq!(runtime.logo.content_type, "image/svg+xml");
        assert_eq!(runtime.logo.bytes.as_ref(), DEFAULT_LOGO_SVG);

        assert!(runtime.login_image.is_default);
        assert_eq!(runtime.login_image.content_type, "image/svg+xml");
        assert_eq!(runtime.login_image.bytes.as_ref(), DEFAULT_LOGIN_IMAGE_SVG);
    }

    #[test]
    fn loads_valid_custom_images_from_disk() {
        let dir = unique_temp_dir("branding_valid");
        fs::create_dir_all(&dir).expect("create temp dir");
        let logo_path = dir.join("custom-logo.png");
        let hero_path = dir.join("custom-hero.webp");
        let png_bytes = b"\x89PNG\r\n\x1a\nfake-png-payload";
        let webp_bytes = b"RIFF\x00\x00\x00\x00WEBPfake-webp-payload";
        fs::write(&logo_path, png_bytes).expect("write logo");
        fs::write(&hero_path, webp_bytes).expect("write hero");

        let runtime = BrandingRuntime::from_settings(&BrandingSettings {
            logo_path: Some(logo_path),
            login_image_path: Some(hero_path),
        });

        assert!(!runtime.logo.is_default);
        assert_eq!(runtime.logo.content_type, "image/png");
        assert_eq!(runtime.logo.bytes.as_ref(), png_bytes);

        assert!(!runtime.login_image.is_default);
        assert_eq!(runtime.login_image.content_type, "image/webp");
        assert_eq!(runtime.login_image.bytes.as_ref(), webp_bytes);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn falls_back_to_default_on_missing_empty_unsupported_or_oversized_files() {
        let dir = unique_temp_dir("branding_fallback");
        fs::create_dir_all(&dir).expect("create temp dir");

        let missing = dir.join("missing.png");
        let empty = dir.join("empty.png");
        let unsupported = dir.join("notes.txt");
        let oversized = dir.join("huge.png");

        fs::write(&empty, b"").expect("write empty");
        fs::write(&unsupported, b"not an image").expect("write txt");
        fs::write(&oversized, vec![0u8; 64]).expect("write oversized");

        let a = load_or_default("logo", Some(&missing), BrandingAsset::default_logo, 1024);
        assert!(a.is_default);

        let b = load_or_default("logo", Some(&empty), BrandingAsset::default_logo, 1024);
        assert!(b.is_default);

        let c = load_or_default("logo", Some(&unsupported), BrandingAsset::default_logo, 1024);
        assert!(c.is_default);

        let d = load_or_default("logo", Some(&oversized), BrandingAsset::default_logo, 32);
        assert!(d.is_default);

        let _ = fs::remove_dir_all(&dir);
    }
}
