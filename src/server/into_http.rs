use crate::ingest::JsonIngestError;
use crate::query::ParsingError;
use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use color_eyre::Report;
use serde_json::json;
use std::fmt;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use tracing::{error, warn};

use crate::server::startup::CacheError;

/// Standard JSON error payload returned by Gulfi HTTP endpoints.
#[derive(Debug, Clone, serde::Serialize, utoipa::ToSchema)]
#[allow(dead_code)]
pub struct ApiErrorResponse {
    pub code: String,
    pub err: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub msg: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<serde_json::Value>,
}

pub type SearchResult = Result<Response, HttpError>;

pub trait IntoHttp {
    fn into_http(self) -> SearchResult;
}

impl<T: IntoResponse> IntoHttp for T {
    fn into_http(self) -> SearchResult {
        Ok(self.into_response())
    }
}

#[derive(Debug)]
pub enum HttpError {
    AuthError { msg: String, err: String },
    MissingDocument { msg: String },
    InvalidInput { msg: String },
    StructuredInvalidInput { code: &'static str, msg: String, params: Option<serde_json::Value> },
    InvalidJson { msg: String, params: Option<serde_json::Value> },
    Conflict { code: &'static str, msg: String, params: Option<serde_json::Value> },
    ServiceUnavailable { msg: String },
    EmbeddingError { msg: String },
    Internal { err: String },
    BadRequest { message: String, valid_fields: Vec<String>, invalid_fields: Vec<String> },
    Parsing(ParsingError),
}

impl HttpError {
    pub fn from_report(err: &Report) -> Self {
        if let Some(rusqlite::Error::SqliteFailure(sqlite_err, detail)) =
            err.chain().find_map(|cause| cause.downcast_ref::<rusqlite::Error>())
        {
            error!(
                error = %err,
                root_cause = %err.root_cause(),
                sqlite_code = ?sqlite_err.code,
                sqlite_extended_code = sqlite_err.extended_code.get(),
                sqlite_detail = ?detail,
                chain = ?err,
                "HTTP handler SQLite error"
            );
        } else {
            error!(
                error = %err,
                root_cause = %err.root_cause(),
                chain = ?err,
                "HTTP handler error"
            );
        }

        if let Some(bt) =
            err.context().downcast_ref::<color_eyre::Handler>().and_then(|h| h.backtrace())
        {
            error!(backtrace = ?bt, "HTTP handler backtrace");
        }

        HttpError::Internal { err: err.to_string() }
    }

    pub fn bad_request(
        message: impl Into<String>,
        valid_fields: Vec<String>,
        invalid_fields: Vec<String>,
    ) -> Self {
        HttpError::BadRequest { message: message.into(), valid_fields, invalid_fields }
    }

    pub fn missing_document(message: impl Into<String>) -> Self {
        HttpError::MissingDocument { msg: message.into() }
    }

    pub fn invalid_input(message: impl Into<String>) -> Self {
        HttpError::InvalidInput { msg: message.into() }
    }

    pub fn structured_invalid_input(
        code: &'static str,
        message: impl Into<String>,
        params: Option<serde_json::Value>,
    ) -> Self {
        HttpError::StructuredInvalidInput { code, msg: message.into(), params }
    }

    pub fn invalid_json(message: impl Into<String>, params: Option<serde_json::Value>) -> Self {
        HttpError::InvalidJson { msg: message.into(), params }
    }

    /// Converts an ingestion `eyre::Report` into a structured `HttpError`, downcasting
    /// typed `JsonIngestError` variants into machine-readable `code` + `params` payloads.
    pub fn from_ingest_report(err: &eyre::Report) -> Self {
        if let Some(json_err) = err.chain().find_map(|c| c.downcast_ref::<JsonIngestError>()) {
            let msg = json_err.to_string();
            return match json_err {
                JsonIngestError::ObjectInsteadOfArray { label } => Self::structured_invalid_input(
                    "json_object_instead_of_array",
                    msg,
                    Some(json!({ "file": label })),
                ),
                JsonIngestError::ExpectedArray { label, .. }
                | JsonIngestError::NonObjectElement { label } => Self::structured_invalid_input(
                    "json_expected_array_of_objects",
                    msg,
                    Some(json!({ "file": label })),
                ),
                JsonIngestError::JsonSyntax { label, path, line, column, .. } => {
                    Self::structured_invalid_input(
                        "json_parse_error",
                        msg,
                        Some(json!({
                            "file": label,
                            "path": path,
                            "line": line,
                            "column": column,
                        })),
                    )
                }
                JsonIngestError::JsonlSyntax { label, line, path, column, .. } => {
                    Self::structured_invalid_input(
                        "jsonl_parse_error",
                        msg,
                        Some(json!({
                            "file": label,
                            "line": line,
                            "path": path,
                            "column": column,
                        })),
                    )
                }
                JsonIngestError::JsonlNonObject { label, line } => Self::structured_invalid_input(
                    "jsonl_expected_object",
                    msg,
                    Some(json!({
                        "file": label,
                        "line": line,
                    })),
                ),
            };
        }

        Self::invalid_input(format!("{err:#}"))
    }

    pub fn conflict(
        code: &'static str,
        message: impl Into<String>,
        params: Option<serde_json::Value>,
    ) -> Self {
        HttpError::Conflict { code, msg: message.into(), params }
    }

    pub fn service_unavailable(message: impl Into<String>) -> Self {
        HttpError::ServiceUnavailable { msg: message.into() }
    }

    pub fn client_message(&self) -> String {
        match self {
            HttpError::Internal { .. } => "Internal server error".to_owned(),
            HttpError::AuthError { msg, err } => format!("{msg}{err}"),
            HttpError::MissingDocument { msg }
            | HttpError::InvalidInput { msg }
            | HttpError::StructuredInvalidInput { msg, .. }
            | HttpError::InvalidJson { msg, .. }
            | HttpError::Conflict { msg, .. }
            | HttpError::ServiceUnavailable { msg }
            | HttpError::EmbeddingError { msg } => msg.clone(),
            HttpError::BadRequest { message, .. } => message.clone(),
            HttpError::Parsing(parsing_error) => parsing_error.to_string(),
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            HttpError::AuthError { .. } => "auth_error",
            HttpError::MissingDocument { .. } => "missing_document",
            HttpError::InvalidInput { .. } => "invalid_input",
            HttpError::StructuredInvalidInput { code, .. } | HttpError::Conflict { code, .. } => {
                code
            }
            HttpError::InvalidJson { .. } => "invalid_json",
            HttpError::ServiceUnavailable { .. } => "service_unavailable",
            HttpError::EmbeddingError { .. } => "embedding_error",
            HttpError::Internal { .. } => "internal_error",
            HttpError::BadRequest { .. } => "invalid_fields",
            HttpError::Parsing(ParsingError::InvalidToken(_)) => "invalid_token",
            HttpError::Parsing(ParsingError::MissingQuery) => "missing_query",
            HttpError::Parsing(ParsingError::EmptyInput) => "empty_input",
            HttpError::Parsing(ParsingError::MissingValue(_)) => "missing_value",
            HttpError::Parsing(ParsingError::MissingKey(_)) => "missing_key",
        }
    }

    pub fn error_params(&self) -> Option<serde_json::Value> {
        match self {
            HttpError::StructuredInvalidInput { params, .. }
            | HttpError::InvalidJson { params, .. }
            | HttpError::Conflict { params, .. } => params.clone(),
            HttpError::BadRequest { valid_fields, invalid_fields, .. } => Some(json!({
                "valid_fields": valid_fields,
                "invalid_fields": invalid_fields,
            })),
            HttpError::Parsing(ParsingError::InvalidToken(tok)) => Some(json!({ "token": tok })),
            HttpError::Parsing(ParsingError::MissingValue(c) | ParsingError::MissingKey(c)) => {
                Some(json!({ "token": c.to_string() }))
            }
            _ => None,
        }
    }
}

macro_rules! impl_from {
    ($from:ty) => {
        impl From<$from> for HttpError {
            fn from(err: $from) -> Self {
                let report = color_eyre::Report::from(err);
                Self::from_report(&report)
            }
        }
    };
}

impl_from!(std::io::Error);
impl_from!(serde_urlencoded::de::Error);
impl_from!(serde_json::Error);
impl_from!(rusqlite::Error);

impl From<CacheError> for HttpError {
    fn from(err: CacheError) -> Self {
        error!(error = %err, "Embedding generation error");
        HttpError::EmbeddingError { msg: err.to_string() }
    }
}

impl IntoResponse for HttpError {
    fn into_response(self) -> Response {
        let date = OffsetDateTime::now_utc().format(&Rfc3339).unwrap_or_default();
        let code = self.code();
        let params = self.error_params();
        match &self {
            HttpError::Internal { err } => {
                error!(status = 500, code, params = ?params, err = %err, "HTTP 500 error");
            }
            HttpError::Conflict { msg, .. } => {
                warn!(status = 409, code, params = ?params, err = %msg, "HTTP 409 conflict");
            }
            HttpError::ServiceUnavailable { msg } => {
                warn!(status = 503, code, err = %msg, "HTTP 503 service unavailable");
            }
            HttpError::EmbeddingError { msg } => {
                error!(status = 502, code, err = %msg, "HTTP 502 embedding provider error");
            }
            other => warn!(status = 400, code, params = ?params, err = %other, "HTTP 4xx error"),
        }
        match self {
            HttpError::MissingDocument { msg } => (
                StatusCode::BAD_REQUEST,
                Json(json!({ "code": code, "msg": msg, "err": msg, "date": date })),
            )
                .into_response(),
            HttpError::InvalidInput { msg } => {
                (StatusCode::BAD_REQUEST, Json(json!({ "code": code, "err": msg, "date": date })))
                    .into_response()
            }

            HttpError::StructuredInvalidInput { msg, params, .. }
            | HttpError::InvalidJson { msg, params } => (
                StatusCode::BAD_REQUEST,
                Json(json!({ "code": code, "err": msg, "params": params, "date": date })),
            )
                .into_response(),

            HttpError::Conflict { msg, params, .. } => (
                StatusCode::CONFLICT,
                Json(json!({ "code": code, "err": msg, "params": params, "date": date })),
            )
                .into_response(),

            HttpError::ServiceUnavailable { msg } => (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({ "code": code, "err": msg, "date": date })),
            )
                .into_response(),

            HttpError::EmbeddingError { msg } => {
                (StatusCode::BAD_GATEWAY, Json(json!({ "code": code, "err": msg, "date": date })))
                    .into_response()
            }

            HttpError::AuthError { msg, err } => (
                StatusCode::BAD_REQUEST,
                Json(json!({ "code": code, "msg": msg, "err": err, "date": date })),
            )
                .into_response(),

            // gulfi[impl deploy.hardening.sanitize-500]
            HttpError::Internal { .. } => (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "code": code, "err": "Internal server error", "date": date })),
            )
                .into_response(),
            HttpError::BadRequest { message, valid_fields, invalid_fields } => (
                StatusCode::BAD_REQUEST,
                Json(json!({
                    "code": code,
                    "params": params,
                    "err": message,
                    "type": "invalid_fields",
                    "valid_fields": valid_fields,
                    "invalid_fields": invalid_fields,
                    "date": date
                })),
            )
                .into_response(),
            HttpError::Parsing(e) => match e {
                ParsingError::InvalidToken(_) => (
                    StatusCode::BAD_REQUEST,
                    Json(json!({
                        "code": code,
                        "params": params,
                        "err": e.to_string(),
                        "type": "invalid_token",
                        "date": date
                    })),
                )
                    .into_response(),
                ParsingError::MissingQuery | ParsingError::EmptyInput => (
                    StatusCode::BAD_REQUEST,
                    Json(json!({
                        "code": code,
                        "err": e.to_string(),
                        "type": "parsing_error",
                        "date": date
                    })),
                )
                    .into_response(),

                ParsingError::MissingValue(c) | ParsingError::MissingKey(c) => (
                    StatusCode::BAD_REQUEST,
                    Json(json!({
                        "code": code,
                        "params": params,
                        "err": e.to_string(),
                        "type": "parsing_error",
                        "token": c.to_string(),
                        "date": date
                    })),
                )
                    .into_response(),
            },
        }
    }
}

impl From<ParsingError> for HttpError {
    fn from(e: ParsingError) -> Self {
        HttpError::Parsing(e)
    }
}
impl From<argon2::password_hash::Error> for HttpError {
    fn from(err: argon2::password_hash::Error) -> Self {
        Self::from_report(&eyre::eyre!("argon2 error: {err:?}"))
    }
}

impl std::error::Error for HttpError {}

impl fmt::Display for HttpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let msg = match self {
            HttpError::AuthError { msg, err } => format!("{msg}{err}"),
            HttpError::MissingDocument { msg }
            | HttpError::InvalidInput { msg }
            | HttpError::StructuredInvalidInput { msg, .. }
            | HttpError::InvalidJson { msg, .. }
            | HttpError::Conflict { msg, .. }
            | HttpError::ServiceUnavailable { msg }
            | HttpError::EmbeddingError { msg } => msg.to_owned(),
            HttpError::Internal { err } => err.to_owned(),
            HttpError::BadRequest { message, .. } => message.to_owned(),
            HttpError::Parsing(parsing_error) => parsing_error.to_string(),
        };
        write!(f, "HttpError: {msg}")
    }
}
