use std::fmt::Write as _;
use std::path::Path;

use crate::ingest::spawn_vec_connection;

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
    pub sqlite_vec_version: Option<String>,
    pub db_path: Option<String>,
}

impl StartupInfo {
    pub fn collect(db_path: Option<&Path>) -> Self {
        let (sqlite_version, sqlite_vec_version) = db_path
            .and_then(|p| spawn_vec_connection(p).ok())
            .and_then(|conn| {
                conn.query_row("SELECT sqlite_version(), vec_version()", [], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })
                .ok()
            })
            .map_or((None, None), |(s, v)| (Some(s), Some(v)));

        Self {
            version: env!("CARGO_PKG_VERSION"),
            profile: env!("BUILD_PROFILE"),
            target: env!("BUILD_TARGET"),
            git_commit: option_env!("GIT_COMMIT"),
            rustc: option_env!("RUSTC_VERSION"),
            cc: env!("BUILD_CC"),
            linker: env!("BUILD_LINKER"),
            sqlite_version,
            sqlite_vec_version,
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

        if let (Some(sqlite), Some(vec)) = (&self.sqlite_version, &self.sqlite_vec_version) {
            let _ = writeln!(out, "  sqlite: v{sqlite} (sqlite-vec {vec})");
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
