use std::{fmt, time::Duration};

use color_eyre::owo_colors::OwoColorize;
use tower_http::trace::OnResponse;
use tracing::Level;

use crate::server::telemetry::stdout_supports_ansi;

#[derive(Clone)]
pub struct ColoredOnResponse {
    level: Level,
    include_headers: bool,
    ansi: bool,
}

impl Default for ColoredOnResponse {
    fn default() -> Self {
        Self::new()
    }
}

impl ColoredOnResponse {
    pub fn new() -> Self {
        Self { level: Level::INFO, include_headers: false, ansi: stdout_supports_ansi() }
    }

    pub fn level(mut self, level: Level) -> Self {
        self.level = level;
        self
    }

    pub fn include_headers(mut self, include: bool) -> Self {
        self.include_headers = include;
        self
    }

    // gulfi[impl deploy.logging.journald-and-json]
    pub fn with_ansi(mut self, ansi: bool) -> Self {
        self.ansi = ansi;
        self
    }

    fn format_status(&self, status: http::StatusCode) -> String {
        if !self.ansi {
            return status.to_string();
        }
        if status.is_success() {
            format!("{}", status.bright_green().bold())
        } else if status.is_client_error() {
            format!("{}", status.bright_yellow().bold())
        } else if status.is_server_error() {
            format!("{}", status.bright_red().bold())
        } else {
            format!("{}", status.bright_cyan().bold())
        }
    }

    fn format_latency(&self, latency: &Latency) -> String {
        if self.ansi { format!("{}", latency.bright_blue().bold()) } else { latency.to_string() }
    }
}

struct Latency {
    duration: Duration,
}

impl Latency {
    fn new(duration: Duration) -> Self {
        Self { duration }
    }

    fn best_unit_and_value(&self) -> (f64, &'static str) {
        let nanos = self.duration.as_nanos();

        if nanos >= 1_000_000_000 {
            (self.duration.as_secs_f64(), "s")
        } else if nanos >= 1_000_000 {
            (self.duration.as_millis() as f64, "ms")
        } else if nanos >= 1_000 {
            (self.duration.as_micros() as f64, "μs")
        } else {
            (nanos as f64, "ns")
        }
    }
}

impl fmt::Display for Latency {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (value, unit) = self.best_unit_and_value();

        write!(f, "{value:.3} {unit}")
    }
}

macro_rules! event_dynamic_lvl {
    ( $(target: $target:expr,)? $(parent: $parent:expr,)? $lvl:expr, $($tt:tt)* ) => {
        match $lvl {
            tracing::Level::ERROR => {
                tracing::event!(
                    $(target: $target,)?
                    $(parent: $parent,)?
                    tracing::Level::ERROR,
                    $($tt)*
                );
            }
            tracing::Level::WARN => {
                tracing::event!(
                    $(target: $target,)?
                    $(parent: $parent,)?
                    tracing::Level::WARN,
                    $($tt)*
                );
            }
            tracing::Level::INFO => {
                tracing::event!(
                    $(target: $target,)?
                    $(parent: $parent,)?
                    tracing::Level::INFO,
                    $($tt)*
                );
            }
            tracing::Level::DEBUG => {
                tracing::event!(
                    $(target: $target,)?
                    $(parent: $parent,)?
                    tracing::Level::DEBUG,
                    $($tt)*
                );
            }
            tracing::Level::TRACE => {
                tracing::event!(
                    $(target: $target,)?
                    $(parent: $parent,)?
                    tracing::Level::TRACE,
                    $($tt)*
                );
            }
        }
    };
}

impl<B> OnResponse<B> for ColoredOnResponse {
    fn on_response(self, response: &http::Response<B>, latency: Duration, _: &tracing::Span) {
        let latency = Latency::new(latency);
        let status = self.format_status(response.status());
        let latency_str = self.format_latency(&latency);

        event_dynamic_lvl!(
            self.level,
            status = %status,
            latency = %latency_str,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_ansi_response_formatting_contains_no_escape_codes() {
        let formatter = ColoredOnResponse::new().with_ansi(false);
        let status = formatter.format_status(http::StatusCode::OK);
        let latency = formatter.format_latency(&Latency::new(Duration::from_micros(500)));

        assert_eq!(status, "200 OK");
        assert_eq!(latency, "500.000 μs");
        assert!(!status.contains('\x1b'));
        assert!(!latency.contains('\x1b'));
    }
}
