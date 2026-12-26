use thiserror::Error;

/// Unified error type for all core launcher operations.
#[derive(Debug, Error)]
pub enum LauncherError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Database error: {0}")]
    Database(#[from] rusqlite::Error),

    #[error("Serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    #[error("HTTP request error: {0}")]
    Http(#[from] reqwest::Error),

    #[error("Archive extraction error: {0}")]
    Archive(#[from] zip::result::ZipError),

    #[error("Background task join error: {0}")]
    TaskJoin(#[from] tokio::task::JoinError),

    #[error("Invalid configuration or input: {0}")]
    Validation(String),

    #[error("Requested resource was not found: {0}")]
    NotFound(String),

    #[error("Checksum mismatch for {path}: expected {expected}, got {actual}")]
    ChecksumMismatch {
        path: String,
        expected: String,
        actual: String,
    },

    #[error("Operation cancelled")]
    Cancelled,

    #[error("Process launch error: {0}")]
    Process(String),

    #[error("Authentication error: {0}")]
    Auth(String),

    #[error("Feature is planned for a future phase: {0}")]
    NotImplemented(&'static str),
}

/// Convenience result type used throughout `launcher-core`.
pub type Result<T> = std::result::Result<T, LauncherError>;
