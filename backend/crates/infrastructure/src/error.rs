//! Infrastructure error types with zero secret leakage.

use domain::DomainError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum InfraError {
    #[error("configuration error: {0}")]
    Config(String),

    #[error("database error: {0}")]
    Database(String),

    #[error("redis error: {0}")]
    Redis(String),

    #[error("object storage error: {0}")]
    Storage(String),

    #[error("telemetry initialization error: {0}")]
    Telemetry(String),
}

impl From<InfraError> for DomainError {
    fn from(value: InfraError) -> Self {
        match value {
            InfraError::Redis(_) => Self::ServiceUnavailableFailClosed,
            InfraError::Config(msg)
            | InfraError::Database(msg)
            | InfraError::Storage(msg)
            | InfraError::Telemetry(msg) => Self::Internal(msg),
        }
    }
}
