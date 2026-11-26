use std::fmt;

/// Errors carry the CLI exit code they map to: 1 check failed, 2 usage,
/// 3 environment problem.
#[derive(Debug)]
pub enum Error {
    /// Bad input from the caller (invalid record, unknown flag).
    Usage(String),
    /// The environment is not usable (no repo, unreadable files).
    Env(String),
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn usage(m: impl Into<String>) -> Self {
        Error::Usage(m.into())
    }
    pub fn env(m: impl Into<String>) -> Self {
        Error::Env(m.into())
    }
    pub fn exit_code(&self) -> u8 {
        match self {
            Error::Usage(_) => 2,
            Error::Env(_) => 3,
        }
    }
    pub fn msg(&self) -> &str {
        match self {
            Error::Usage(m) | Error::Env(m) => m,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.msg())
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Env(e.to_string())
    }
}
