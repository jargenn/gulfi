use std::io::Read;
use std::{
    sync::mpsc::Sender,
    time::{Duration, Instant},
};

use eyre::{Result, WrapErr, bail};
use rand::RngExt;
use reqwest::blocking::{Client, Response};
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use tracing::{debug, info, instrument, warn};

use crate::server::configuration::EmbeddingProviderSettings;
use crate::types::embedding_events::{EmbeddingEvent, EmbeddingEventKind};

const MAX_RETRIES: u32 = 5;

/// Generic client for any OpenAI-compatible `/v1/embeddings` HTTP endpoint
/// (`OpenAI`, Ollama, llama.cpp, LM Studio, vLLM, `OpenRouter`, Mistral, etc.).
#[derive(Debug, Clone)]
pub struct EmbeddingClient {
    pub endpoint_url: String,
    pub model: String,
    pub auth_token: Option<SecretString>,
    pub dimensions: Option<usize>,
    pub encoding_format: Option<String>,
}

type BatchEmbeddingResult = (Vec<(u64, Vec<f32>)>, u128);

impl EmbeddingClient {
    pub fn new(
        endpoint_url: String,
        model: String,
        auth_token: Option<SecretString>,
        dimensions: Option<usize>,
        encoding_format: Option<String>,
    ) -> Self {
        let auth_token = auth_token.filter(|s| !s.expose_secret().trim().is_empty());
        Self { endpoint_url, model, auth_token, dimensions, encoding_format }
    }

    pub fn from_settings(settings: &EmbeddingProviderSettings) -> Self {
        Self::new(
            settings.endpoint_url.clone(),
            settings.model.clone(),
            settings.auth_token.clone(),
            settings.dimensions,
            settings.encoding_format.clone(),
        )
    }

    /// Generates a single embedding vector synchronously (used by CLI `rrf` search).
    pub fn embed_one(&self, text: &str, client: &Client, base_delay: u64) -> Result<Vec<f32>> {
        let (tx, _rx) = std::sync::mpsc::channel();
        let (mut pairs, _) =
            self.embed_vector(vec![0], vec![text.to_owned()], client, 0, base_delay, &tx)?;
        pairs
            .pop()
            .map(|(_, emb)| emb)
            .ok_or_else(|| eyre::eyre!("Embedding provider returned no vectors for query"))
    }

    // https://community.openai.com/t/does-the-index-field-on-an-embedding-response-correlate-to-the-index-of-the-input-text-it-was-generated-from/526099
    pub fn embed_vector(
        &self,
        indices: Vec<u64>,
        input: Vec<String>,
        client: &Client,
        proc_id: usize,
        base_delay: u64,
        tx: &Sender<EmbeddingEvent>,
    ) -> Result<BatchEmbeddingResult> {
        let global_start = Instant::now();

        let _ = tx.send(EmbeddingEvent {
            proc_id,
            kind: EmbeddingEventKind::Preparing { count: input.len() },
        });

        let request = RequestBody {
            input,
            model: self.model.clone(),
            encoding_format: self.encoding_format.clone(),
            dimensions: self.dimensions,
        };

        let mut current_try = 0;
        let mut response = None;

        while current_try <= MAX_RETRIES {
            let req_start = Instant::now();
            let _ = tx.send(EmbeddingEvent {
                proc_id,
                kind: EmbeddingEventKind::SendingRequest {
                    attempt: (current_try + 1) as usize,
                    max_attempts: (MAX_RETRIES + 1) as usize,
                },
            });

            let call = EmbeddingCall {
                request: EmbeddingRequest {
                    client,
                    token: self.auth_token.as_ref(),
                    request: &request,
                    endpoint_url: &self.endpoint_url,
                },
                retry: RetryContext {
                    attempt: current_try,
                    max_retries: MAX_RETRIES,
                    time_backoff: base_delay,
                },
                proc_id,
            };

            match request_embeddings(call) {
                Ok(resp) => {
                    let elapsed = req_start.elapsed().as_millis();
                    let _ = tx.send(EmbeddingEvent {
                        proc_id,
                        kind: EmbeddingEventKind::RequestSuccessful { elapsed_ms: elapsed },
                    });
                    response = Some(resp);
                    break;
                }
                Err(EmbeddingError::RateLimit) => {
                    let _ = tx.send(EmbeddingEvent {
                        proc_id,
                        kind: EmbeddingEventKind::RateLimit {
                            attempt: (current_try + 1) as usize,
                            max_attempts: (MAX_RETRIES + 1) as usize,
                        },
                    });
                    current_try += 1;
                }
                Err(e) => {
                    let _ = tx.send(EmbeddingEvent {
                        proc_id,
                        kind: EmbeddingEventKind::Error { message: format!("{e}") },
                    });
                    return Err(e.into());
                }
            }
        }

        let Some(mut response) = response else {
            let _ =
                tx.send(EmbeddingEvent { proc_id, kind: EmbeddingEventKind::MaxRetriesExceeded });
            return Err(EmbeddingError::MaxRetriesExceeded.into());
        };

        let _ = tx.send(EmbeddingEvent { proc_id, kind: EmbeddingEventKind::ParsingResponse });
        let start = Instant::now();

        let capacity = response.content_length().unwrap_or(0) as usize;
        let mut payload = Vec::with_capacity(capacity);
        let mut buffer = [0; 8192];

        loop {
            match response.read(&mut buffer).wrap_err("Failed to read embedding response body")? {
                0 => break,
                n => payload.extend_from_slice(&buffer[..n]),
            }
        }

        let mut de = serde_json::Deserializer::from_slice(&payload);
        let mut response: ResponseBody =
            serde_path_to_error::deserialize(&mut de).map_err(|e| {
                eyre::eyre!("Failed to parse embeddings response at '{}': {}", e.path(), e.inner())
            })?;

        // Sort by `index` when provided so out-of-order responses still align with `indices`.
        if response.embeddings.iter().all(|obj| obj.index.is_some()) {
            response.embeddings.sort_by_key(|obj| obj.index.unwrap_or(usize::MAX));
        }

        let elapsed = start.elapsed().as_millis();
        let _ = tx.send(EmbeddingEvent {
            proc_id,
            kind: EmbeddingEventKind::ParsingComplete { elapsed_ms: elapsed },
        });

        let _ = tx.send(EmbeddingEvent { proc_id, kind: EmbeddingEventKind::ProcessingEmbeddings });
        let embedding: Vec<(u64, Vec<f32>)> =
            std::iter::zip(indices, EmbeddingObject::embeddings_iter(response.embeddings))
                .collect();

        let total_elapsed = global_start.elapsed().as_millis();
        let _ = tx.send(EmbeddingEvent {
            proc_id,
            kind: EmbeddingEventKind::Complete { total_elapsed_ms: total_elapsed },
        });

        Ok((embedding, total_elapsed))
    }

    #[instrument(
        name = "embed.request",
        skip(self, input, client),
        fields(url = %self.endpoint_url, model = %self.model, input_len = input.len())
    )]
    pub async fn embed_single(&self, input: &str, client: &reqwest::Client) -> Result<Vec<f32>> {
        let global_start = Instant::now();

        #[derive(Serialize)]
        struct SingleRequestBody<'a> {
            input: &'a str,
            model: &'a str,
            #[serde(skip_serializing_if = "Option::is_none")]
            encoding_format: Option<&'a str>,
            #[serde(skip_serializing_if = "Option::is_none")]
            dimensions: Option<usize>,
        }

        let request = SingleRequestBody {
            input,
            model: &self.model,
            encoding_format: self.encoding_format.as_deref(),
            dimensions: self.dimensions,
        };

        let req_start = Instant::now();
        info!("Sending embedding request to {}...", self.endpoint_url);
        let mut req_builder = client.post(&self.endpoint_url).json(&request);
        if let Some(token) = &self.auth_token {
            req_builder = req_builder.bearer_auth(token.expose_secret());
        }

        let response = req_builder.send().await.wrap_err_with(|| {
            format!("Failed to send embedding request to {}", self.endpoint_url)
        })?;

        let status = response.status();
        if !status.is_success() {
            let err_body = response.text().await.unwrap_or_else(|_| "No response body".to_owned());
            bail!("Embedding request to {} failed with {status}: {err_body}", self.endpoint_url);
        }
        info!("request took {} ms", req_start.elapsed().as_millis());

        let start = Instant::now();
        let payload = response.bytes().await.wrap_err("Failed to read embedding response bytes")?;
        let mut de = serde_json::Deserializer::from_slice(&payload);
        let response: ResponseBody = serde_path_to_error::deserialize(&mut de).map_err(|e| {
            eyre::eyre!("Failed to parse embeddings response at '{}': {}", e.path(), e.inner())
        })?;
        info!("Parsing the response took {} ms", start.elapsed().as_millis());

        let embedding = response
            .embeddings
            .into_iter()
            .next()
            .ok_or_else(|| eyre::eyre!("Embedding response contained no vectors"))?
            .embedding;

        info!("Embedding successfully generated! took {} ms", global_start.elapsed().as_millis());

        Ok(embedding)
    }
}

struct EmbeddingRequest<'a> {
    client: &'a Client,
    token: Option<&'a SecretString>,
    request: &'a RequestBody,
    endpoint_url: &'a str,
}

struct RetryContext {
    attempt: u32,
    max_retries: u32,
    time_backoff: u64,
}

struct EmbeddingCall<'a> {
    request: EmbeddingRequest<'a>,
    retry: RetryContext,
    proc_id: usize,
}

fn request_embeddings(call: EmbeddingCall<'_>) -> Result<Response, EmbeddingError> {
    let EmbeddingCall { request, retry, proc_id } = call;
    let EmbeddingRequest { client, token, request: body, endpoint_url } = request;
    let RetryContext { attempt, max_retries, time_backoff } = retry;

    if attempt > 0 {
        warn!("Try {attempt}/{max_retries} [{proc_id}]");

        let base_delay = time_backoff * 2u64.pow(attempt);
        let jittered_delay = rand::rng().random_range(0..=base_delay / 2);

        debug!(%time_backoff, %base_delay, %jittered_delay);
        std::thread::sleep(Duration::from_millis(base_delay + jittered_delay));
    }

    let mut req_builder = client.post(endpoint_url).json(body);
    if let Some(token) = token {
        req_builder = req_builder.bearer_auth(token.expose_secret());
    }

    let response = req_builder.send()?;
    let status = response.status();

    match status.as_u16() {
        200..299 => Ok(response),
        429 | 502 | 520 => {
            let retry_after = response
                .headers()
                .get("retry-after")
                .and_then(|h| h.to_str().ok())
                .and_then(|s| s.parse::<u64>().ok());

            if attempt >= max_retries {
                Err(EmbeddingError::MaxRetriesExceeded)
            } else {
                if let Some(retry_after) = retry_after {
                    std::thread::sleep(Duration::from_secs(retry_after));
                }
                Err(EmbeddingError::RateLimit)
            }
        }
        _ => {
            let error =
                response.error_for_status_ref().expect_err("non-2xx response must produce error");

            let err_body = response.text().unwrap_or_else(|_| "No response body".to_string());
            let error_msg = format!("{status} -> {err_body}");

            Err(EmbeddingError::RequestError(error, error_msg))
        }
    }
}

#[derive(Serialize, Deserialize, Debug)]
pub struct ResponseBody {
    #[serde(rename = "data")]
    pub embeddings: Vec<EmbeddingObject>,
}

#[derive(Serialize, Deserialize, Debug)]
pub struct EmbeddingObject {
    #[serde(default)]
    pub index: Option<usize>,
    pub embedding: Vec<f32>,
}

impl EmbeddingObject {
    pub fn embeddings_iter(
        objects: impl IntoIterator<Item = Self>,
    ) -> impl Iterator<Item = Vec<f32>> {
        objects.into_iter().map(|obj| obj.embedding)
    }
}

#[derive(Serialize, Deserialize)]
pub struct RequestBody {
    pub input: Vec<String>,
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encoding_format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dimensions: Option<usize>,
}

#[derive(Debug, thiserror::Error)]
pub enum EmbeddingError {
    #[error("Request failed: {0} {1}")]
    RequestError(reqwest::Error, String),
    #[error("Rate limit exceeded")]
    RateLimit,
    #[error("Max retries exceeded")]
    MaxRetriesExceeded,
}

impl From<reqwest::Error> for EmbeddingError {
    fn from(err: reqwest::Error) -> Self {
        EmbeddingError::RequestError(err, String::default())
    }
}
