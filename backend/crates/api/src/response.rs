//! Standard response envelopes and `X-Request-Id` generation/extraction.

use axum::extract::Request as AxumRequest;
use axum::http::{HeaderMap, HeaderName, HeaderValue, Request};
use axum::middleware::Next;
use axum::response::Response;
use serde::{Deserialize, Serialize};
use tower_http::request_id::{MakeRequestId, RequestId as TowerRequestId};
use utoipa::ToSchema;
use uuid::Uuid;

pub static X_REQUEST_ID: HeaderName = HeaderName::from_static("x-request-id");
const MAX_REQUEST_ID_LEN: usize = 128;

/// Returns `true` only for bounded (1..=128) printable non-whitespace ASCII request IDs.
#[must_use]
pub fn is_valid_request_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_REQUEST_ID_LEN
        && value.bytes().all(|b| b.is_ascii_graphic())
}

/// Returns the single validated `X-Request-Id` value if and only if the header appears
/// exactly once and passes `is_valid_request_id`.
///
/// WHY (Poka-Yoke Single Source of Truth): Sharing one strict validator across
/// `sanitize_request_id_middleware`, `extract_request_id`, and `make_http_request_span`
/// ensures ambiguous duplicate or malformed headers can never diverge between response headers,
/// JSON `meta.request_id`, and tracing/OpenTelemetry spans.
#[must_use]
pub fn validated_request_id(headers: &HeaderMap) -> Option<&str> {
    let mut values = headers.get_all(&X_REQUEST_ID).iter();
    match (values.next(), values.next()) {
        (Some(hv), None) => hv.to_str().ok().filter(|s| is_valid_request_id(s)),
        _ => None,
    }
}

/// Strips blank, oversized, non-printable, non-UTF8, or duplicate client-supplied `X-Request-Id`
/// headers before `SetRequestIdLayer` runs so response header, JSON `meta.request_id`, and
/// tracing spans ALWAYS agree on a single validated request ID.
pub async fn sanitize_request_id_middleware(mut req: AxumRequest, next: Next) -> Response {
    if req.headers().contains_key(&X_REQUEST_ID) && validated_request_id(req.headers()).is_none() {
        req.headers_mut().remove(&X_REQUEST_ID);
    }

    next.run(req).await
}

/// Generates UUIDv7 request identifiers for end-to-end trace correlation.
#[derive(Clone, Copy, Default)]
pub struct MakeRequestUuidV7;

impl MakeRequestId for MakeRequestUuidV7 {
    fn make_request_id<B>(&mut self, _request: &Request<B>) -> Option<TowerRequestId> {
        let id = Uuid::now_v7().to_string();
        HeaderValue::from_str(&id).ok().map(TowerRequestId::new)
    }
}

/// Extracts the single validated `X-Request-Id` from request headers, falling back to a fresh UUIDv7.
#[must_use]
pub fn extract_request_id(headers: &HeaderMap) -> String {
    validated_request_id(headers).map_or_else(|| Uuid::now_v7().to_string(), ToOwned::to_owned)
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ResponseMeta {
    pub request_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
}

/// Standard API success envelope aligned with `docs/api/05-api-and-event-contracts.md`.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ApiSuccess<T> {
    pub data: T,
    pub meta: ResponseMeta,
}

impl<T> ApiSuccess<T> {
    #[must_use]
    pub const fn new(data: T, request_id: String) -> Self {
        Self {
            data,
            meta: ResponseMeta {
                request_id,
                next_cursor: None,
            },
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ApiErrorBody {
    pub code: String,
    pub message: String,
    pub request_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<serde_json::Value>,
}

/// Standard RFC 7807-aligned error envelope.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ApiErrorEnvelope {
    pub error: ApiErrorBody,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validated_and_extract_request_id_reject_duplicates_and_non_utf8()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut dup_headers = HeaderMap::new();
        dup_headers.append(&X_REQUEST_ID, HeaderValue::from_static("dup-1"));
        dup_headers.append(&X_REQUEST_ID, HeaderValue::from_static("dup-2"));
        assert_eq!(validated_request_id(&dup_headers), None);
        let fallback = extract_request_id(&dup_headers);
        assert_ne!(fallback, "dup-1");
        assert_ne!(fallback, "dup-2");
        assert!(Uuid::parse_str(&fallback).is_ok());

        let mut raw_headers = HeaderMap::new();
        raw_headers.insert(&X_REQUEST_ID, HeaderValue::from_bytes(&[0xff, 0xfe])?);
        assert_eq!(validated_request_id(&raw_headers), None);
        assert!(Uuid::parse_str(&extract_request_id(&raw_headers)).is_ok());

        let mut ok_headers = HeaderMap::new();
        ok_headers.insert(&X_REQUEST_ID, HeaderValue::from_static("valid-id-01"));
        assert_eq!(validated_request_id(&ok_headers), Some("valid-id-01"));
        assert_eq!(extract_request_id(&ok_headers), "valid-id-01");
        Ok(())
    }
}
