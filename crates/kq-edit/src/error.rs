use thiserror::Error;

/// Errors raised while parsing, editing, encoding, or installing resources.
#[derive(Debug, Error)]
pub enum EditError {
    #[error(
        "format `{ext}` is not supported for writing yet (tracked in the parity roadmap issue)"
    )]
    Unsupported { ext: String },

    #[error("invalid path `{path}`: {message}")]
    InvalidPath { path: String, message: String },

    #[error("path `{path}` not found")]
    NotFound { path: String },

    #[error("field `{path}` does not exist; pass --type to create it")]
    MissingFieldNeedsType { path: String },

    #[error("invalid value for `{path}` (expected {expected_type})")]
    InvalidValue { path: String, expected_type: String },

    #[error("type mismatch at `{path}`: {message}")]
    TypeMismatch { path: String, message: String },

    #[error("typed JSON schema error: {0}")]
    Schema(String),

    #[error("format error: {0}")]
    Format(String),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("{0}")]
    Other(#[from] anyhow::Error),
}

pub type Result<T> = std::result::Result<T, EditError>;

impl From<odyssey_formats::error::PatchError> for EditError {
    fn from(err: odyssey_formats::error::PatchError) -> Self {
        Self::Format(err.to_string())
    }
}
