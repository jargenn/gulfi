use std::fs::OpenOptions;
use std::io::{self, IsTerminal, Write};
use std::path::Path;
use std::sync::Mutex;

use tracing::Subscriber;
use tracing_error::ErrorLayer;
use tracing_log::LogTracer;
use tracing_subscriber::{EnvFilter, Layer, Registry, fmt::format::FmtSpan, layer::SubscriberExt};

use crate::server::configuration::LogFormat;

/// Returns `true` when `stdout` is an interactive terminal and `NO_COLOR` is not set.
#[must_use]
pub fn stdout_supports_ansi() -> bool {
    if !std::io::stdout().is_terminal() {
        return false;
    }
    if let Ok(val) = std::env::var("NO_COLOR")
        && !val.trim().is_empty()
    {
        return false;
    }
    true
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum AnsiState {
    #[default]
    Normal,
    Esc,
    Csi,
    Osc,
    OscEsc,
}

/// Streaming writer wrapper that strips ANSI terminal escape sequences (CSI/OSC)
/// before forwarding bytes to the underlying writer (e.g. a plain-text log file).
struct StripAnsiWriter<W> {
    inner: W,
    state: AnsiState,
}

impl<W> StripAnsiWriter<W> {
    fn new(inner: W) -> Self {
        Self { inner, state: AnsiState::Normal }
    }
}

impl<W: Write> Write for StripAnsiWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut clean = Vec::with_capacity(buf.len());
        for &byte in buf {
            match self.state {
                AnsiState::Normal => {
                    if byte == 0x1b {
                        self.state = AnsiState::Esc;
                    } else {
                        clean.push(byte);
                    }
                }
                AnsiState::Esc => match byte {
                    b'[' => self.state = AnsiState::Csi,
                    b']' => self.state = AnsiState::Osc,
                    _ => self.state = AnsiState::Normal,
                },
                AnsiState::Csi => {
                    if (0x40..=0x7e).contains(&byte) {
                        self.state = AnsiState::Normal;
                    }
                }
                AnsiState::Osc => match byte {
                    0x07 => self.state = AnsiState::Normal,
                    0x1b => self.state = AnsiState::OscEsc,
                    _ => {}
                },
                AnsiState::OscEsc => {
                    if byte == b'\\' {
                        self.state = AnsiState::Normal;
                    } else {
                        self.state = AnsiState::Osc;
                    }
                }
            }
        }
        if !clean.is_empty() {
            self.inner.write_all(&clean)?;
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

// gulfi[impl deploy.logging.journald-and-json]
pub fn get_subscriber(
    env_filter: &str,
    log_file: Option<&Path>,
    log_format: LogFormat,
    ansi: bool,
) -> impl Subscriber + Send + Sync {
    let console_filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(env_filter));
    let file_filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(env_filter));

    let console_layer = match log_format {
        LogFormat::Json => tracing_subscriber::fmt::layer()
            .json()
            .with_ansi(false)
            .with_current_span(true)
            .with_span_list(false)
            .with_filter(console_filter)
            .boxed(),
        LogFormat::Compact => tracing_subscriber::fmt::layer()
            .compact()
            .with_ansi(ansi)
            .with_target(false)
            .with_span_events(FmtSpan::NONE)
            .with_line_number(false)
            .with_file(false)
            .without_time()
            .with_filter(console_filter)
            .boxed(),
    };

    let file_layer = log_file.and_then(|path| {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            let _ = std::fs::create_dir_all(parent);
        }
        OpenOptions::new().create(true).append(true).open(path).ok().map(|file| {
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_target(true)
                .with_span_events(FmtSpan::NONE)
                .with_writer(Mutex::new(StripAnsiWriter::new(file)))
                .with_filter(file_filter)
        })
    });

    Registry::default().with(console_layer).with(file_layer).with(ErrorLayer::default())
}

pub fn init_subscriber(subscriber: impl Subscriber + Send + Sync) {
    let _ = tracing::subscriber::set_global_default(subscriber);
    let _ = LogTracer::init();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_ansi_color_sequences_and_preserves_utf8() -> Result<(), Box<dyn std::error::Error>> {
        let mut out = Vec::new();
        {
            let mut writer = StripAnsiWriter::new(&mut out);
            let line = "INFO web_client{\x1b[3mmethod\x1b[0m\x1b[2m=\x1b[0m\x1b[1m\x1b[34mGET\x1b[39m\x1b[0m}: status=\x1b[1m\x1b[92m200 OK\x1b[39m\x1b[0m latency=\x1b[1m\x1b[94m922.000 μs\x1b[39m\x1b[0m\n";
            writer.write_all(line.as_bytes())?;
            writer.flush()?;
        }
        assert_eq!(
            String::from_utf8(out)?,
            "INFO web_client{method=GET}: status=200 OK latency=922.000 μs\n"
        );
        Ok(())
    }

    #[test]
    fn strips_ansi_sequences_split_across_writes() -> Result<(), Box<dyn std::error::Error>> {
        let mut out = Vec::new();
        {
            let mut writer = StripAnsiWriter::new(&mut out);
            writer.write_all(b"status=\x1b[")?;
            writer.write_all(b"1;32m200 OK\x1b")?;
            writer.write_all(b"[0m")?;
        }
        assert_eq!(String::from_utf8(out)?, "status=200 OK");
        Ok(())
    }

    #[test]
    fn builds_subscribers_for_compact_and_json_without_log_file() {
        let _compact = get_subscriber("info", None, LogFormat::Compact, false);
        let _json = get_subscriber("info", None, LogFormat::Json, false);
    }
}
