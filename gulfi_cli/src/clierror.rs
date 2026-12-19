use thiserror::Error;

#[derive(Error, Debug)]
pub enum CliError {
    #[error("JSON serialization/deserialization error: {0}")]
    JsonError(#[from] serde_json::Error),
    #[error("I/O error: {0}")]
    IoError(#[from] std::io::Error),
    #[error("SQLite error: {0}")]
    SqliteError(#[from] rusqlite::Error),
    #[error("Config error: {0}")]
    ConfigError(#[from] config::ConfigError),
    #[error("Other: {0}")]
    Other(#[from] eyre::Report),
    #[error("Password hashing failed: {0}")]
    HashingError(password_hash::Error),
}

impl CliError {
    pub fn format_tip(&self) -> String {
        use std::fmt::Write as _;
        let mut out = String::new();
        match self {
            CliError::JsonError(error) => {
                let _ = writeln!(out, "💡 JSON error:");
                if error.is_syntax() {
                    let _ = writeln!(
                        out,
                        "   • JSON syntax error at line {}, column {}",
                        error.line(),
                        error.column()
                    );
                } else {
                    let _ = writeln!(out, "   • {error}");
                }
            }
            CliError::IoError(error) => {
                let _ = writeln!(out, "💡 I/O error: {error}");
            }
            CliError::SqliteError(error) => {
                let _ = writeln!(out, "💡 SQLite database error:");
                match error {
                    rusqlite::Error::SqliteFailure(code, msg) => match code.code {
                        rusqlite::ErrorCode::DatabaseBusy => {
                            let _ = writeln!(out, "   • Database is locked by another process");
                        }
                        rusqlite::ErrorCode::DatabaseLocked => {
                            let _ = writeln!(out, "   • Database is locked");
                        }
                        rusqlite::ErrorCode::ReadOnly => {
                            let _ = writeln!(out, "   • Database is read-only");
                        }
                        rusqlite::ErrorCode::DatabaseCorrupt => {
                            let _ = writeln!(out, "   • Database file is corrupted");
                        }
                        rusqlite::ErrorCode::ConstraintViolation => {
                            let _ = writeln!(out, "   • Database constraint violation");
                        }
                        rusqlite::ErrorCode::NotADatabase => {
                            let _ = writeln!(out, "   • File is not a valid SQLite database");
                        }
                        rusqlite::ErrorCode::CannotOpen => {
                            let _ = writeln!(out, "   • Cannot open database file");
                        }
                        _ => {
                            let _ = writeln!(
                                out,
                                "   • SQLite error ({}): {}",
                                code.code as u32,
                                msg.as_deref().unwrap_or("No additional details")
                            );
                        }
                    },
                    _ => {
                        let _ = writeln!(out, "   • Database error: {error}");
                    }
                }
            }
            CliError::HashingError(error) => {
                let _ = writeln!(out, "💡 Password hashing failed: {error:?}");
            }
            CliError::ConfigError(error) => {
                let _ = writeln!(out, "⚙️  Configuration error occurred:");
                let _ = writeln!(out, "   • Error details: {error}");
                let _ = writeln!(out, "   • Check if your config.yml file exists and is valid");
            }
            CliError::Other(error) => {
                let _ = writeln!(out, "💡 Error details: {error}");
            }
        }
        out
    }

    pub fn print_tip(&self) {
        eprint!("{}", self.format_tip());
    }

    pub fn exit_code(&self) -> i32 {
        match self {
            CliError::JsonError(_) | CliError::HashingError(_) | CliError::ConfigError(_) => 10,
            CliError::IoError(_) => 11,
            CliError::SqliteError(_) => 12,
            CliError::Other(_) => 99,
        }
    }

    pub fn exit_with_tips(self) -> ! {
        eprintln!("❌ {self}");
        self.print_tip();
        std::process::exit(self.exit_code());
    }
}

pub trait ExitOnError<T> {
    fn or_exit(self) -> T;
}

impl<T> ExitOnError<T> for Result<T, CliError> {
    fn or_exit(self) -> T {
        self.unwrap_or_else(|err| err.exit_with_tips())
    }
}

impl From<password_hash::Error> for CliError {
    fn from(err: password_hash::Error) -> Self {
        CliError::HashingError(err)
    }
}
