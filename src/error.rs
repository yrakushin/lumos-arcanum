use thiserror::Error;

#[derive(Debug, Error)]
#[error("{0}")]
pub struct LumosError(pub String);

impl LumosError {
    pub fn msg(text: impl Into<String>) -> Self {
        Self(text.into())
    }
}

impl From<std::io::Error> for LumosError {
    fn from(err: std::io::Error) -> Self {
        Self(err.to_string())
    }
}

impl From<serde_json::Error> for LumosError {
    fn from(err: serde_json::Error) -> Self {
        Self(err.to_string())
    }
}

pub type Result<T> = std::result::Result<T, LumosError>;
