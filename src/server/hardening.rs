use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::{
    Json,
    body::Body,
    extract::{ConnectInfo, State},
    http::{HeaderValue, Request, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use moka::future::Cache;
use serde_json::json;

pub const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
pub const DEFAULT_HTTP1_HEADER_READ_TIMEOUT: Duration = Duration::from_secs(10);
pub const DEFAULT_MAX_IN_FLIGHT_REQUESTS: usize = 256;
pub const DEFAULT_MAX_CONCURRENT_INGESTS: usize = 2;

const CONTENT_SECURITY_POLICY: &str = "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; font-src 'self'; connect-src 'self'; frame-ancestors 'none'; base-uri 'self'";
const HSTS_HEADER_VALUE: &str = "max-age=31536000; includeSubDomains";

#[derive(Debug)]
struct TokenBucket {
    tokens: f64,
    last_refill: Instant,
}

impl TokenBucket {
    fn new(capacity: f64, now: Instant) -> Self {
        Self { tokens: capacity, last_refill: now }
    }

    fn take(&mut self, capacity: f64, refill_per_sec: f64, now: Instant) -> Result<(), u64> {
        let elapsed = now.saturating_duration_since(self.last_refill).as_secs_f64();
        self.tokens = elapsed.mul_add(refill_per_sec, self.tokens).min(capacity);
        self.last_refill = now;

        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            Ok(())
        } else {
            let needed = 1.0 - self.tokens;
            let wait_secs = if refill_per_sec > 0.0 {
                (needed / refill_per_sec).ceil().max(1.0) as u64
            } else {
                60
            };
            Err(wait_secs)
        }
    }
}

/// Per-IP token-bucket rate limiter backed by a bounded, idle-evicting `moka` cache.
#[derive(Clone, Debug)]
pub struct IpRateLimiter {
    buckets: Cache<IpAddr, Arc<Mutex<TokenBucket>>>,
    capacity: f64,
    refill_per_sec: f64,
}

impl IpRateLimiter {
    pub fn new(requests_per_minute: u32, burst: u32) -> Self {
        let capacity = f64::from(burst.max(1));
        let refill_per_sec = f64::from(requests_per_minute.max(1)) / 60.0;
        let buckets =
            Cache::builder().max_capacity(10_000).time_to_idle(Duration::from_secs(600)).build();
        Self { buckets, capacity, refill_per_sec }
    }

    /// Strict limiter for `POST /api/auth/login` (10 req/min, burst 5).
    pub fn login() -> Self {
        Self::new(10, 5)
    }

    /// Moderate limiter for `/api/ingest*` endpoints (10 req/min, burst 3).
    pub fn ingest() -> Self {
        Self::new(10, 3)
    }

    /// General limiter for `/api/*` endpoints (120 req/min, burst 30).
    pub fn api() -> Self {
        Self::new(120, 30)
    }

    /// Attempts to consume one token for `ip`. Returns `Err(retry_after_secs)` if rate-limited.
    pub async fn check(&self, ip: IpAddr) -> Result<(), u64> {
        let now = Instant::now();
        let capacity = self.capacity;
        let bucket = self
            .buckets
            .get_with(ip, async move { Arc::new(Mutex::new(TokenBucket::new(capacity, now))) })
            .await;

        let mut guard = bucket.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.take(self.capacity, self.refill_per_sec, now)
    }
}

/// Axum middleware enforcing per-IP token-bucket rate limits.
///
/// Extracts peer IP from [`ConnectInfo<SocketAddr>`] when present, falling back to `127.0.0.1`
/// for in-process router tests without a TCP socket.
// gulfi[impl deploy.hardening.rate-limiting]
pub async fn rate_limit_middleware(
    State(limiter): State<IpRateLimiter>,
    request: Request<Body>,
    next: Next,
) -> Response {
    let ip = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map_or(IpAddr::V4(Ipv4Addr::LOCALHOST), |ci| ci.0.ip());

    if let Err(retry_after) = limiter.check(ip).await {
        let mut resp = (
            StatusCode::TOO_MANY_REQUESTS,
            Json(json!({
                "code": "rate_limited",
                "err": "Too many requests. Please try again later.",
            })),
        )
            .into_response();
        if let Ok(val) = HeaderValue::from_str(&retry_after.to_string()) {
            resp.headers_mut().insert(header::RETRY_AFTER, val);
        }
        return resp;
    }

    next.run(request).await
}

/// Axum middleware adding standard HTTP security response headers.
///
/// Emits `Strict-Transport-Security` only when `tls_enabled` is `true`.
// gulfi[impl deploy.hardening.security-headers]
pub async fn security_headers_middleware(
    State(tls_enabled): State<bool>,
    request: Request<Body>,
    next: Next,
) -> Response {
    let mut response = next.run(request).await;
    let headers = response.headers_mut();

    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    headers
        .insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(CONTENT_SECURITY_POLICY));

    if tls_enabled {
        headers
            .insert(header::STRICT_TRANSPORT_SECURITY, HeaderValue::from_static(HSTS_HEADER_VALUE));
    }

    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn token_bucket_enforces_burst_and_isolates_ips() {
        let limiter = IpRateLimiter::new(6, 2);
        let ip_a = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1));
        let ip_b = IpAddr::V4(Ipv4Addr::new(10, 0, 0, 2));

        assert!(limiter.check(ip_a).await.is_ok());
        assert!(limiter.check(ip_a).await.is_ok());
        assert!(limiter.check(ip_a).await.is_err());

        // Different IP has its own independent bucket.
        assert!(limiter.check(ip_b).await.is_ok());
    }
}
