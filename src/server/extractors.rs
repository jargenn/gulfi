use crate::server::into_http::HttpError;
use axum::{
    async_trait,
    body::Bytes,
    extract::{FromRequest, FromRequestParts, Request},
};
use http::{Uri, header, request::Parts};
use serde::de::DeserializeOwned;
use serde_json::json;

pub struct SearchExtractor<T>(pub T);

impl<T> SearchExtractor<T>
where
    T: DeserializeOwned,
{
    // gulfi[impl api.search.invalid-filters-path]
    pub fn try_from_uri(value: &Uri) -> Result<Self, HttpError> {
        let query = value.query().unwrap_or_default();
        let params = serde_urlencoded::from_str(query).map_err(|e| {
            HttpError::invalid_input(format!("Invalid search query parameters: {e}"))
        })?;
        Ok(SearchExtractor(params))
    }
}

#[async_trait]
impl<T, S> FromRequestParts<S> for SearchExtractor<T>
where
    T: DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = HttpError;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        Self::try_from_uri(&parts.uri)
    }
}

/// JSON request body extractor that uses `serde_path_to_error` and returns structured
/// `HttpError::InvalidJson` responses (`{ code: "invalid_json", params, err, date }`)
/// instead of Axum's default plain-text rejections.
pub struct AppJson<T>(pub T);

fn has_json_content_type(headers: &http::HeaderMap) -> bool {
    let Some(content_type) = headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()) else {
        return false;
    };
    let mime = content_type.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    mime == "application/json" || mime.ends_with("+json")
}

#[async_trait]
impl<T, S> FromRequest<S> for AppJson<T>
where
    T: DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = HttpError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        if !has_json_content_type(req.headers()) {
            return Err(HttpError::invalid_json(
                "Expected request with 'Content-Type: application/json'",
                None,
            ));
        }

        let bytes = Bytes::from_request(req, state).await.map_err(|err| {
            HttpError::invalid_json(format!("Failed to read JSON request body: {err}"), None)
        })?;

        let mut de = serde_json::Deserializer::from_slice(&bytes);
        let value = serde_path_to_error::deserialize(&mut de).map_err(|err| {
            let raw_path = err.path().to_string();
            let path = (!raw_path.is_empty() && raw_path != ".").then_some(raw_path);
            let inner = err.into_inner();
            let line = inner.line();
            let column = inner.column();
            let at_path = path.as_deref().map_or_else(String::new, |p| format!(" at '{p}'"));
            HttpError::invalid_json(
                format!(
                    "Invalid JSON request body{at_path} (line {line}, column {column}): {inner}"
                ),
                Some(json!({
                    "path": path,
                    "line": line,
                    "column": column,
                })),
            )
        })?;

        Ok(AppJson(value))
    }
}
