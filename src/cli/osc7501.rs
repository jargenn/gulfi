use std::fmt::Write as _;
use std::io::{IsTerminal, Write};

use base64::{Engine as _, engine::general_purpose::STANDARD};

const DEFAULT_APP: &str = "gulfi";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgramState {
    Idle,
    Working,
    Blocked,
    Done,
    Error,
    Clear,
}

impl ProgramState {
    pub const fn as_str(self) -> &'static str {
        match self {
            ProgramState::Idle => "idle",
            ProgramState::Working => "working",
            ProgramState::Blocked => "blocked",
            ProgramState::Done => "done",
            ProgramState::Error => "error",
            ProgramState::Clear => "clear",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockedKind {
    Permission,
    Question,
    Auth,
}

impl BlockedKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            BlockedKind::Permission => "permission",
            BlockedKind::Question => "question",
            BlockedKind::Auth => "auth",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgramStatus<'a> {
    pub state: ProgramState,
    pub app: Option<&'a str>,
    pub id: Option<&'a str>,
    pub kind: Option<BlockedKind>,
    pub progress: Option<u8>,
    pub msg: Option<&'a str>,
}

impl<'a> ProgramStatus<'a> {
    pub const fn new(state: ProgramState) -> Self {
        Self {
            state,
            app: Some(DEFAULT_APP),
            id: None,
            kind: None,
            progress: None,
            msg: None,
        }
    }

    pub const fn idle(msg: &'a str) -> Self {
        Self {
            msg: Some(msg),
            ..Self::new(ProgramState::Idle)
        }
    }

    pub const fn working(msg: &'a str) -> Self {
        Self {
            msg: Some(msg),
            ..Self::new(ProgramState::Working)
        }
    }

    pub const fn blocked(kind: BlockedKind, msg: &'a str) -> Self {
        Self {
            kind: Some(kind),
            msg: Some(msg),
            ..Self::new(ProgramState::Blocked)
        }
    }

    pub const fn done(msg: &'a str) -> Self {
        Self {
            msg: Some(msg),
            ..Self::new(ProgramState::Done)
        }
    }

    pub const fn error(msg: &'a str) -> Self {
        Self {
            msg: Some(msg),
            ..Self::new(ProgramState::Error)
        }
    }

    pub const fn clear() -> Self {
        Self::new(ProgramState::Clear)
    }

    pub const fn with_app(mut self, app: &'a str) -> Self {
        self.app = Some(app);
        self
    }

    pub const fn with_id(mut self, id: &'a str) -> Self {
        self.id = Some(id);
        self
    }

    pub fn with_progress(mut self, progress: u8) -> Self {
        self.progress = Some(progress.min(100));
        self
    }

    /// Formats the OSC 7501 escape sequence (`ESC ] 7501 ; ... ESC \`).
    // gulfi[impl cli.osc7501.progress-sequences]
    pub fn format_sequence(&self) -> String {
        let mut out = String::from("\x1b]7501;state=");
        out.push_str(self.state.as_str());

        if let Some(kind) = self.kind {
            let _ = write!(out, ":kind={}", kind.as_str());
        }
        if let Some(app) = self.app.filter(|s| !s.is_empty()) {
            let _ = write!(out, ":app={app}");
        }
        if let Some(id) = self.id.filter(|s| !s.is_empty()) {
            let _ = write!(out, ":id={id}");
        }
        if let Some(progress) = self.progress {
            let _ = write!(out, ":progress={}", progress.min(100));
        }
        if let Some(msg) = self.msg.filter(|s| !s.is_empty()) {
            let _ = write!(out, ":msg={}", STANDARD.encode(msg.as_bytes()));
        }

        out.push_str("\x1b\\");
        out
    }

    /// Emits the OSC 7501 sequence to `stderr` if it is attached to an interactive TTY
    /// and OSC 7501 output is not disabled (`NO_OSC7501` / `TERM=dumb`).
    pub fn emit(&self) {
        if !should_emit() {
            return;
        }
        let seq = self.format_sequence();
        let mut stderr = std::io::stderr().lock();
        let _ = stderr.write_all(seq.as_bytes());
        let _ = stderr.flush();
    }
}

fn should_emit() -> bool {
    if !std::io::stderr().is_terminal() {
        return false;
    }
    if matches!(std::env::var("TERM").as_deref(), Ok("dumb")) {
        return false;
    }
    if let Ok(val) = std::env::var("NO_OSC7501")
        && !val.trim().is_empty()
        && !matches!(val.trim().to_ascii_lowercase().as_str(), "0" | "false" | "no")
    {
        return false;
    }
    true
}
