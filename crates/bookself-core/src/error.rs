//! Error types. Everything user-facing is a [`BookselfError`] with a message that
//! can be shown directly in the UI — no raw SQLite or IO errors leak to the user.

use std::fmt;

pub type Result<T> = std::result::Result<T, BookselfError>;

#[derive(Debug)]
pub enum BookselfError {
    /// A user-supplied amount could not be parsed.
    Amount(String),
    /// Input violates an accounting or data-integrity rule.
    Validation(String),
    /// A company, ledger, voucher or group was not found.
    NotFound(String),
    /// An entity with the same identity already exists.
    Duplicate(String),
    /// SQLite failure. The message is mapped to something readable where possible.
    Db(rusqlite::Error),
    /// Filesystem failure.
    Io(std::io::Error),
    /// Report serialisation failure (JSON export).
    Json(String),
}

impl fmt::Display for BookselfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Amount(m) => write!(f, "{m}"),
            Self::Validation(m) => write!(f, "{m}"),
            Self::NotFound(m) => write!(f, "{m}"),
            Self::Duplicate(m) => write!(f, "{m}"),
            Self::Db(e) => write!(f, "database error: {e}"),
            Self::Io(e) => write!(f, "file error: {e}"),
            Self::Json(m) => write!(f, "export error: {m}"),
        }
    }
}

impl std::error::Error for BookselfError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Db(e) => Some(e),
            Self::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<rusqlite::Error> for BookselfError {
    fn from(value: rusqlite::Error) -> Self {
        // UNIQUE constraints deserve a human message rather than SQL text.
        if let rusqlite::Error::SqliteFailure(err, ref msg) = value {
            if err.code == rusqlite::ErrorCode::ConstraintViolation {
                let detail = msg.clone().unwrap_or_else(|| "duplicate value".to_string());
                return Self::Duplicate(detail);
            }
        }
        Self::Db(value)
    }
}

impl From<std::io::Error> for BookselfError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}

// Convenience constructors keep call sites short and messages consistent.
impl BookselfError {
    pub fn validation(msg: impl Into<String>) -> Self {
        Self::Validation(msg.into())
    }

    pub fn not_found(msg: impl Into<String>) -> Self {
        Self::NotFound(msg.into())
    }

    pub fn json(msg: impl Into<String>) -> Self {
        Self::Json(msg.into())
    }
}
