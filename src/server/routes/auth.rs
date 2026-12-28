use std::time::{SystemTime, UNIX_EPOCH};

use argon2::{
    Argon2,
    password_hash::{PasswordHasher, PasswordVerifier, phc::PasswordHash},
};
use axum::{
    Json,
    body::Body,
    extract::State,
    http::{HeaderMap, HeaderValue, Request, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use eyre::{Result, eyre};
use rand::Rng;
use rusqlite::params;
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tracing::warn;

use crate::server::{
    configuration::AuthSettings, extractors::AppJson, into_http::HttpError, startup::ServerState,
};

pub const SESSION_COOKIE_NAME: &str = "gulfi_session";

#[derive(Debug, Clone)]
pub struct AuthRuntime {
    enabled: bool,
    password_hash: Option<String>,
    api_token: Option<SecretString>,
    session_ttl_secs: i64,
}

impl Default for AuthRuntime {
    fn default() -> Self {
        Self { enabled: false, password_hash: None, api_token: None, session_ttl_secs: 168 * 3600 }
    }
}

impl AuthRuntime {
    pub fn from_settings(settings: &AuthSettings) -> Result<Self> {
        let password_hash = match settings
            .password
            .as_ref()
            .map(|s| s.expose_secret().trim())
            .filter(|s| !s.is_empty())
        {
            Some(raw) if raw.starts_with("$argon2") => {
                PasswordHash::new(raw)
                    .map_err(|err| eyre!("Invalid Argon2 password hash in auth_settings: {err}"))?;
                Some(raw.to_owned())
            }
            Some(raw) => {
                let hash = Argon2::default()
                    .hash_password(raw.as_bytes())
                    .map_err(|err| eyre!("Failed to hash configured admin password: {err}"))?
                    .to_string();
                Some(hash)
            }
            None => None,
        };

        let api_token = settings
            .api_token
            .as_ref()
            .map(|s| s.expose_secret().trim().to_owned())
            .filter(|s| !s.is_empty())
            .map(SecretString::from);

        let enabled = password_hash.is_some() || api_token.is_some();
        let ttl_hours = settings.session_ttl_hours.max(1);
        let session_ttl_secs = i64::try_from(ttl_hours.saturating_mul(3600)).unwrap_or(i64::MAX);

        Ok(Self { enabled, password_hash, api_token, session_ttl_secs })
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn verify_api_token(&self, candidate: &str) -> bool {
        self.api_token.as_ref().is_some_and(|expected| {
            constant_time_eq(expected.expose_secret().as_bytes(), candidate.as_bytes())
        })
    }

    pub fn verify_login_secret(&self, candidate: &str) -> bool {
        if let Some(hash_str) = &self.password_hash {
            if let Ok(parsed) = PasswordHash::new(hash_str) {
                return Argon2::default().verify_password(candidate.as_bytes(), &parsed).is_ok();
            }
            return false;
        }
        self.verify_api_token(candidate)
    }

    pub fn session_ttl_secs(&self) -> i64 {
        self.session_ttl_secs
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn now_unix_secs() -> i64 {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    i64::try_from(secs).unwrap_or(i64::MAX)
}

fn generate_session_token() -> String {
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

fn extract_bearer_token(headers: &HeaderMap) -> Option<&str> {
    let raw = headers.get(header::AUTHORIZATION)?.to_str().ok()?.trim();
    if raw.len() > 7 && raw[..7].eq_ignore_ascii_case("bearer ") {
        let token = raw[7..].trim();
        if !token.is_empty() {
            return Some(token);
        }
    }
    None
}

fn extract_session_cookie(headers: &HeaderMap) -> Option<String> {
    for val in headers.get_all(header::COOKIE) {
        let Ok(cookie_str) = val.to_str() else {
            continue;
        };
        for part in cookie_str.split(';') {
            let trimmed = part.trim();
            if let Some((name, value)) = trimmed.split_once('=')
                && name.trim() == SESSION_COOKIE_NAME
            {
                let token = value.trim();
                if !token.is_empty() {
                    return Some(token.to_owned());
                }
            }
        }
    }
    None
}

fn is_https_request(app: &ServerState, headers: &HeaderMap) -> bool {
    app.tls_enabled
        || headers
            .get("x-forwarded-proto")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.eq_ignore_ascii_case("https"))
}

fn build_session_cookie(token: &str, max_age_secs: i64, secure: bool) -> String {
    let mut cookie = format!(
        "{SESSION_COOKIE_NAME}={token}; HttpOnly; SameSite=Lax; Path=/; Max-Age={max_age_secs}"
    );
    if secure {
        cookie.push_str("; Secure");
    }
    cookie
}

async fn is_request_authenticated(
    app: &ServerState,
    headers: &HeaderMap,
) -> Result<bool, HttpError> {
    if !app.auth.is_enabled() {
        return Ok(true);
    }

    if let Some(bearer) = extract_bearer_token(headers)
        && app.auth.verify_api_token(bearer)
    {
        return Ok(true);
    }

    let Some(session_token) = extract_session_cookie(headers) else {
        return Ok(false);
    };

    let now = now_unix_secs();
    let valid = app
        .with_db(move |conn| {
            let expires_at: Option<i64> = conn
                .query_row(
                    "SELECT expires_at FROM auth_sessions WHERE token = ?1",
                    params![session_token],
                    |row| row.get(0),
                )
                .ok();

            match expires_at {
                Some(exp) if exp > now => Ok(true),
                Some(_) => {
                    let _ = conn.execute(
                        "DELETE FROM auth_sessions WHERE token = ?1",
                        params![session_token],
                    );
                    Ok(false)
                }
                None => Ok(false),
            }
        })
        .await?;

    Ok(valid)
}

// gulfi[impl deploy.auth.full-gate-and-sessions]
pub async fn require_auth(
    State(app): State<ServerState>,
    req: Request<Body>,
    next: Next,
) -> Response {
    if !app.auth.is_enabled() {
        return next.run(req).await;
    }

    match is_request_authenticated(&app, req.headers()).await {
        Ok(true) => next.run(req).await,
        Ok(false) => (
            StatusCode::UNAUTHORIZED,
            Json(json!({
                "code": "auth_error",
                "err": "Authentication required"
            })),
        )
            .into_response(),
        Err(err) => err.into_response(),
    }
}

#[derive(Debug, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AuthStatusResponse {
    pub enabled: bool,
    pub authenticated: bool,
    pub app_name: String,
}

fn current_app_name(app: &ServerState) -> String {
    app.settings
        .read()
        .ok()
        .map(|s| s.app_settings.name.trim().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "Gulfi".to_owned())
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
pub struct LoginRequest {
    pub password: String,
}

/// `GET /api/auth/status`
#[utoipa::path(
    get,
    path = "/api/auth/status",
    tag = "auth",
    responses(
        (status = 200, description = "Current authentication state", body = AuthStatusResponse)
    )
)]
pub async fn auth_status(
    State(app): State<ServerState>,
    headers: HeaderMap,
) -> Result<Json<AuthStatusResponse>, HttpError> {
    let enabled = app.auth.is_enabled();
    let authenticated =
        if enabled { is_request_authenticated(&app, &headers).await? } else { true };
    let app_name = current_app_name(&app);
    Ok(Json(AuthStatusResponse { enabled, authenticated, app_name }))
}

/// `POST /api/auth/login`
#[utoipa::path(
    post,
    path = "/api/auth/login",
    tag = "auth",
    request_body = LoginRequest,
    responses(
        (status = 200, description = "Authenticated and session cookie issued", body = AuthStatusResponse),
        (status = 401, description = "Invalid credentials", body = crate::server::into_http::ApiErrorResponse),
        (status = 429, description = "Rate limit exceeded", body = crate::server::into_http::ApiErrorResponse)
    )
)]
#[tracing::instrument(skip(app, headers, payload), name = "auth.login")]
pub async fn auth_login(
    State(app): State<ServerState>,
    headers: HeaderMap,
    AppJson(payload): AppJson<LoginRequest>,
) -> Result<Response, HttpError> {
    let app_name = current_app_name(&app);
    if !app.auth.is_enabled() {
        return Ok((
            StatusCode::OK,
            Json(AuthStatusResponse { enabled: false, authenticated: true, app_name }),
        )
            .into_response());
    }

    let auth = app.auth.clone();
    let candidate = payload.password;
    let verified = tokio::task::spawn_blocking(move || auth.verify_login_secret(&candidate))
        .await
        .map_err(|e| HttpError::Internal { err: format!("Auth verification task failed: {e}") })?;

    if !verified {
        warn!("Failed login attempt");
        return Ok((
            StatusCode::UNAUTHORIZED,
            Json(json!({
                "code": "auth_error",
                "err": "Invalid credentials"
            })),
        )
            .into_response());
    }

    let token = generate_session_token();
    let now = now_unix_secs();
    let ttl = app.auth.session_ttl_secs();
    let expires_at = now.saturating_add(ttl);
    let token_for_db = token.clone();

    app.with_db(move |conn| {
        let _ = conn.execute("DELETE FROM auth_sessions WHERE expires_at <= ?1", params![now]);
        conn.execute(
            "INSERT INTO auth_sessions (token, expires_at, created_at) VALUES (?1, ?2, ?3)",
            params![token_for_db, expires_at, now],
        )?;
        Ok(())
    })
    .await?;

    let cookie = build_session_cookie(&token, ttl, is_https_request(&app, &headers));
    let mut response =
        (StatusCode::OK, Json(AuthStatusResponse { enabled: true, authenticated: true, app_name }))
            .into_response();
    if let Ok(val) = HeaderValue::from_str(&cookie) {
        response.headers_mut().insert(header::SET_COOKIE, val);
    }

    Ok(response)
}

/// `POST /api/auth/logout`
#[utoipa::path(
    post,
    path = "/api/auth/logout",
    tag = "auth",
    responses(
        (status = 204, description = "Session invalidated and cookie cleared")
    )
)]
#[tracing::instrument(skip(app, headers), name = "auth.logout")]
pub async fn auth_logout(
    State(app): State<ServerState>,
    headers: HeaderMap,
) -> Result<Response, HttpError> {
    if let Some(session_token) = extract_session_cookie(&headers) {
        let _ = app
            .with_db(move |conn| {
                conn.execute("DELETE FROM auth_sessions WHERE token = ?1", params![session_token])?;
                Ok(())
            })
            .await;
    }

    let cookie = build_session_cookie("", 0, is_https_request(&app, &headers));
    let mut response = StatusCode::NO_CONTENT.into_response();
    if let Ok(val) = HeaderValue::from_str(&cookie) {
        response.headers_mut().insert(header::SET_COOKIE, val);
    }

    Ok(response)
}
