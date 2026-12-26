//! HTTP error conversion from `DomainError` and `InfraError` without leaking internal details.

use crate::response::{ApiErrorBody, ApiErrorEnvelope};
use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use domain::DomainError;
use infrastructure::InfraError;

#[derive(Debug)]
pub struct ApiError {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
    pub request_id: String,
    pub details: Option<serde_json::Value>,
}

impl ApiError {
    #[must_use]
    pub fn from_domain(err: DomainError, request_id: String) -> Self {
        let code = err.error_code();
        let status = StatusCode::from_u16(err.http_status_code())
            .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);

        let (message, details) = match &err {
            DomainError::InsufficientFunds {
                required_minor,
                available_minor,
                currency,
            } => (
                "Insufficient available balance to complete this transaction.".to_owned(),
                Some(serde_json::json!({
                    "required_minor": required_minor,
                    "available_minor": available_minor,
                    "currency": currency.as_str(),
                })),
            ),
            DomainError::LimitExceeded { reason } => (
                "Transaction limit exceeded.".to_owned(),
                Some(serde_json::json!({
                    "reason": reason,
                })),
            ),
            DomainError::Internal(internal_msg) => {
                tracing::error!(request_id = %request_id, error = %internal_msg, "internal domain error");
                ("An unexpected internal error occurred.".to_owned(), None)
            }
            _ => (err.to_string(), None),
        };

        Self {
            status,
            code,
            message,
            request_id,
            details,
        }
    }

    #[must_use]
    pub fn from_infra(err: InfraError, request_id: String) -> Self {
        tracing::error!(request_id = %request_id, error = %err, "infrastructure error");
        match err {
            InfraError::Redis(_) => {
                Self::from_domain(DomainError::ServiceUnavailableFailClosed, request_id)
            }
            InfraError::Config(_)
            | InfraError::Database(_)
            | InfraError::Storage(_)
            | InfraError::Telemetry(_) => Self {
                status: StatusCode::INTERNAL_SERVER_ERROR,
                code: "INTERNAL_ERROR",
                message: "An unexpected internal error occurred.".to_owned(),
                request_id,
                details: None,
            },
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = ApiErrorEnvelope {
            error: ApiErrorBody {
                code: self.code.to_owned(),
                message: self.message,
                request_id: self.request_id,
                details: self.details,
            },
        };
        (self.status, Json(body)).into_response()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;

    #[tokio::test]
    async fn api_error_preserves_limit_details_and_redacts_internal_infra_errors()
    -> Result<(), Box<dyn std::error::Error>> {
        let limit_err = ApiError::from_domain(
            DomainError::LimitExceeded {
                reason: "daily_outflow_limit_minor exceeded".to_owned(),
            },
            "req-1".to_owned(),
        );
        let res = limit_err.into_response();
        assert_eq!(res.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let bytes = to_bytes(res.into_body(), 16 * 1024).await?;
        let json: serde_json::Value = serde_json::from_slice(&bytes)?;
        assert_eq!(json["error"]["code"], "LIMIT_EXCEEDED");
        assert_eq!(
            json["error"]["details"]["reason"],
            "daily_outflow_limit_minor exceeded"
        );

        let infra_err = ApiError::from_infra(
            InfraError::Database("internal postgres details SECRET_TOKEN_123".to_owned()),
            "req-2".to_owned(),
        );
        let res2 = infra_err.into_response();
        assert_eq!(res2.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let bytes2 = to_bytes(res2.into_body(), 16 * 1024).await?;
        let text2 = String::from_utf8_lossy(&bytes2);
        assert!(!text2.contains("SECRET_TOKEN_123"));
        let json2: serde_json::Value = serde_json::from_slice(&bytes2)?;
        assert_eq!(json2["error"]["code"], "INTERNAL_ERROR");

        let redis_err = ApiError::from_infra(
            InfraError::Redis("connection refused".to_owned()),
            "req-3".to_owned(),
        );
        let res3 = redis_err.into_response();
        assert_eq!(res3.status(), StatusCode::SERVICE_UNAVAILABLE);
        let bytes3 = to_bytes(res3.into_body(), 16 * 1024).await?;
        let json3: serde_json::Value = serde_json::from_slice(&bytes3)?;
        assert_eq!(json3["error"]["code"], "SERVICE_UNAVAILABLE_FAIL_CLOSED");

        Ok(())
    }
}
