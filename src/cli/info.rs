use std::fmt::Write as _;
use std::path::Path;

use crate::ingest::open_connection;

#[derive(Debug, Clone)]
pub struct StartupInfo {
    pub version: &'static str,
    pub profile: &'static str,
    pub target: &'static str,
    pub git_commit: Option<&'static str>,
    pub rustc: Option<&'static str>,
    pub cc: &'static str,
    pub linker: &'static str,
    pub sqlite_version: Option<String>,
    pub vector_engine: &'static str,
    pub db_path: Option<String>,
}

impl StartupInfo {
    pub fn collect(db_path: Option<&Path>) -> Self {
        let sqlite_version = db_path
            .and_then(|p| open_connection(p).ok())
            .and_then(|conn| {
                conn.query_row("SELECT sqlite_version()", [], |row| row.get::<_, String>(0)).ok()
            });

        Self {
            version: env!("CARGO_PKG_VERSION"),
            profile: env!("BUILD_PROFILE"),
            target: env!("BUILD_TARGET"),
            git_commit: option_env!("GIT_COMMIT"),
            rustc: option_env!("RUSTC_VERSION"),
            cc: env!("BUILD_CC"),
            linker: env!("BUILD_LINKER"),
            sqlite_version,
            vector_engine: "pure-rust cosine",
            db_path: db_path.map(|p| p.display().to_string()),
        }
    }

    pub fn format(&self) -> String {
        let mut out = String::new();
        match self.git_commit {
            Some(commit) => {
                let _ = writeln!(
                    out,
                    "gulfi v{} ({}, {}, {})",
                    self.version, self.profile, self.target, commit
                );
            }
            None => {
                let _ = writeln!(out, "gulfi v{} ({}, {})", self.version, self.profile, self.target);
            }
        }

        if let Some(rustc) = self.rustc {
            let _ = writeln!(out, "  rustc:  {rustc}");
        }
        let _ = writeln!(out, "  cc:     {}", self.cc);
        let _ = writeln!(out, "  linker: {}", self.linker);

        if let Some(sqlite) = &self.sqlite_version {
            let _ = writeln!(out, "  sqlite: v{sqlite} (vector: {})", self.vector_engine);
        }
        if let Some(db_path) = &self.db_path {
            let _ = writeln!(out, "  db:     {db_path}");
        }

        out
    }
}

pub fn print_startup_info(db_path: Option<&Path>) {
    let info = StartupInfo::collect(db_path);
    eprint!("{}", info.format());
}
