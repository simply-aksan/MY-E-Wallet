//! Integration tests verifying structured JSON HTTP tracing spans carry the sanitized
//! `X-Request-Id`, HTTP `method`, and URL `path` while stripping raw query strings.
//!
//! WHY separate integration test binary: `tracing-core` caches callsite interest process-wide,
//! so installing the global JSON subscriber in a dedicated integration binary eliminates
//! cross-thread `NoSubscriber` races with unrelated unit tests.

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented
)]

use api::response::X_REQUEST_ID;
use api::{AppState, build_router};
use application::{
    AppConfigSnapshot, AppConfigUseCase, FeatureFlags, MaintenanceState, MinAppVersions,
    ReadinessUseCase,
};
use async_trait::async_trait;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderValue, Request, StatusCode, header};
use domain::{Currency, DependencyCheck, DependencyHealth, HealthCheckPort, SystemHealthReport};
use opentelemetry::trace::TracerProvider as _;
use opentelemetry_sdk::error::OTelSdkResult;
use opentelemetry_sdk::trace::{SdkTracerProvider, SpanData, SpanExporter};
use std::collections::HashMap;
use std::error::Error;
use std::io::Write;
use std::sync::{Arc, Mutex};
use tower::ServiceExt;
use tracing_subscriber::layer::SubscriberExt;

struct StaticHealthPort {
    ready: bool,
}

#[async_trait]
impl HealthCheckPort for StaticHealthPort {
    async fn check_readiness(&self) -> SystemHealthReport {
        let up = DependencyCheck {
            status: DependencyHealth::Up,
            latency_ms: 1,
            error: None,
        };
        let redis = if self.ready {
            up.clone()
        } else {
            DependencyCheck {
                status: DependencyHealth::Down,
                latency_ms: 2,
                error: Some("redis connectivity check failed".to_owned()),
            }
        };
        SystemHealthReport {
            ready: self.ready,
            postgres: up.clone(),
            redis,
            minio: up,
        }
    }
}

fn make_state(ready: bool) -> AppState {
    AppState::new(
        ReadinessUseCase::new(Arc::new(StaticHealthPort { ready })),
        AppConfigUseCase::new(AppConfigSnapshot {
            min_versions: MinAppVersions {
                ios: "1.0.0".to_owned(),
                android: "1.0.0".to_owned(),
                web: "1.0.0".to_owned(),
            },
            maintenance: MaintenanceState {
                enabled: false,
                message: None,
            },
            feature_flags: FeatureFlags {
                virtual_cards: true,
                split_bills: true,
                scheduled_transfers: true,
                qr_pay: true,
            },
            supported_currencies: vec![Currency::Idr],
        }),
        Arc::new(String::new),
    )
}

#[derive(Debug, Clone, Default)]
struct CapturingSpanExporter {
    spans: Arc<Mutex<Vec<SpanData>>>,
}

impl CapturingSpanExporter {
    fn take_spans(&self) -> Result<Vec<SpanData>, Box<dyn Error>> {
        let mut guard = self
            .spans
            .lock()
            .map_err(|_| "captured span buffer lock poisoned")?;
        Ok(std::mem::take(&mut *guard))
    }
}

impl SpanExporter for CapturingSpanExporter {
    async fn export(&self, batch: Vec<SpanData>) -> OTelSdkResult {
        if let Ok(mut guard) = self.spans.lock() {
            guard.extend(batch);
        }
        Ok(())
    }
}

fn assert_otel_span_matches(
    spans: &[SpanData],
    expected_request_id: &str,
    expected_method: &str,
    expected_path: &str,
    forbidden_substrings: &[&str],
) {
    let matched = spans.iter().find(|span| {
        if span.name.as_ref() != "http_request" {
            return false;
        }
        let attrs: HashMap<&str, String> = span
            .attributes
            .iter()
            .map(|kv| (kv.key.as_str(), kv.value.as_str().into_owned()))
            .collect();
        attrs.get("request_id").map(String::as_str) == Some(expected_request_id)
            && attrs.get("method").map(String::as_str) == Some(expected_method)
            && attrs.get("path").map(String::as_str) == Some(expected_path)
    });
    assert!(
        matched.is_some(),
        "expected OpenTelemetry http_request span with request_id={expected_request_id}, method={expected_method}, path={expected_path}"
    );

    for span in spans {
        for kv in &span.attributes {
            let val = kv.value.as_str();
            assert!(
                !val.contains('?'),
                "OTel attribute {} leaked query string: {}",
                kv.key,
                val
            );
            for secret in forbidden_substrings {
                assert!(
                    !val.contains(secret),
                    "OTel attribute {} leaked forbidden value '{}'",
                    kv.key,
                    secret
                );
            }
        }
    }
}

#[derive(Clone, Default)]
struct SharedLogBuffer(Arc<Mutex<Vec<u8>>>);

struct BufferWriter(Arc<Mutex<Vec<u8>>>);

impl Write for BufferWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let mut guard = self
            .0
            .lock()
            .map_err(|_| std::io::Error::other("log buffer lock poisoned"))?;
        guard.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for SharedLogBuffer {
    type Writer = BufferWriter;

    fn make_writer(&'a self) -> Self::Writer {
        BufferWriter(Arc::clone(&self.0))
    }
}

impl SharedLogBuffer {
    fn take_raw_and_parsed(&self) -> Result<(String, Vec<serde_json::Value>), Box<dyn Error>> {
        let bytes = {
            let mut guard = self.0.lock().map_err(|_| "log buffer lock poisoned")?;
            std::mem::take(&mut *guard)
        };
        let raw = String::from_utf8(bytes)?;
        let mut entries = Vec::new();
        for line in raw.lines().filter(|line| !line.trim().is_empty()) {
            entries.push(serde_json::from_str(line)?);
        }
        Ok((raw, entries))
    }
}

#[tokio::test]
async fn http_trace_spans_correlate_sanitized_request_id_and_strip_query_strings()
-> Result<(), Box<dyn Error>> {
    let buffer = SharedLogBuffer::default();
    let span_exporter = CapturingSpanExporter::default();
    let tracer_provider = SdkTracerProvider::builder()
        .with_simple_exporter(span_exporter.clone())
        .build();
    let otel_layer =
        tracing_opentelemetry::layer().with_tracer(tracer_provider.tracer("aurelia-pay"));

    // Use DEBUG verbosity (matching `.env.example` local debug level) to prove neither
    // `DefaultOnRequest`, `DefaultOnResponse`, `DefaultOnFailure`, nor OTel spans leak query strings.
    let subscriber = tracing_subscriber::registry()
        .with(tracing_subscriber::EnvFilter::new(
            "debug,sqlx=warn,tower_http=debug",
        ))
        .with(otel_layer)
        .with(
            tracing_subscriber::fmt::layer()
                .json()
                .with_current_span(true)
                .with_span_list(false)
                .with_writer(buffer.clone()),
        );
    tracing::subscriber::set_global_default(subscriber)?;

    let router = build_router(make_state(true));

    // 1. Valid client X-Request-Id + sensitive query string MUST correlate request_id
    //    across header, JSON meta, structured JSON logs, AND OpenTelemetry spans while stripping query strings.
    let valid_id = "trace-valid-99";
    let res = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/health?token=TOP_SECRET_QUERY_TOKEN&pin=123456")
                .header("x-request-id", valid_id)
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(res.status(), StatusCode::OK);
    let resp_id = res
        .headers()
        .get(&X_REQUEST_ID)
        .and_then(|v| v.to_str().ok())
        .ok_or("missing x-request-id header")?
        .to_owned();
    let body_bytes = to_bytes(res.into_body(), 64 * 1024).await?;
    let body_json: serde_json::Value = serde_json::from_slice(&body_bytes)?;
    assert_eq!(resp_id, valid_id);
    assert_eq!(body_json["meta"]["request_id"], valid_id);

    let (raw, entries) = buffer.take_raw_and_parsed()?;
    assert!(
        !entries.is_empty(),
        "expected structured JSON trace event for /health"
    );
    assert!(!raw.contains("TOP_SECRET_QUERY_TOKEN"));
    assert!(!raw.contains("123456"));
    assert!(!raw.contains('?'));
    assert!(entries.iter().any(|entry| {
        entry["span"]["name"] == "http_request"
            && entry["span"]["request_id"] == valid_id
            && entry["span"]["method"] == "GET"
            && entry["span"]["path"] == "/health"
    }));
    let otel_spans = span_exporter.take_spans()?;
    assert_otel_span_matches(
        &otel_spans,
        valid_id,
        "GET",
        "/health",
        &["TOP_SECRET_QUERY_TOKEN", "123456"],
    );

    // 2. Invalid whitespace X-Request-Id MUST be replaced by one fresh UUIDv7
    //    across response header, JSON meta.request_id, JSON logs, and OTel span.
    let ws_res = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/app/config?otp=998877")
                .header("x-request-id", "   ")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(ws_res.status(), StatusCode::OK);
    let ws_id = ws_res
        .headers()
        .get(&X_REQUEST_ID)
        .and_then(|v| v.to_str().ok())
        .ok_or("missing x-request-id header")?
        .to_owned();
    assert!(uuid::Uuid::parse_str(&ws_id).is_ok());
    let ws_bytes = to_bytes(ws_res.into_body(), 64 * 1024).await?;
    let ws_json: serde_json::Value = serde_json::from_slice(&ws_bytes)?;
    assert_eq!(ws_json["meta"]["request_id"], ws_id);

    let (ws_raw, ws_entries) = buffer.take_raw_and_parsed()?;
    assert!(!ws_raw.contains("998877"));
    assert!(!ws_raw.contains("\"unknown\""));
    assert!(ws_entries.iter().any(|entry| {
        entry["span"]["name"] == "http_request"
            && entry["span"]["request_id"] == ws_id
            && entry["span"]["method"] == "GET"
            && entry["span"]["path"] == "/api/v1/app/config"
    }));
    let ws_spans = span_exporter.take_spans()?;
    assert_otel_span_matches(&ws_spans, &ws_id, "GET", "/api/v1/app/config", &["998877"]);

    // 3. Ambiguous duplicate X-Request-Id headers MUST be replaced by a single UUIDv7.
    let dup_res = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/health")
                .header("x-request-id", "dup-first")
                .header("x-request-id", "dup-second")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(dup_res.status(), StatusCode::OK);
    let dup_id = dup_res
        .headers()
        .get(&X_REQUEST_ID)
        .and_then(|v| v.to_str().ok())
        .ok_or("missing x-request-id header")?
        .to_owned();
    assert_ne!(dup_id, "dup-first");
    assert_ne!(dup_id, "dup-second");
    assert!(uuid::Uuid::parse_str(&dup_id).is_ok());
    let dup_bytes = to_bytes(dup_res.into_body(), 64 * 1024).await?;
    let dup_json: serde_json::Value = serde_json::from_slice(&dup_bytes)?;
    assert_eq!(dup_json["meta"]["request_id"], dup_id);

    let (_, dup_entries) = buffer.take_raw_and_parsed()?;
    assert!(dup_entries.iter().any(|entry| {
        entry["span"]["name"] == "http_request"
            && entry["span"]["request_id"] == dup_id
            && entry["span"]["method"] == "GET"
            && entry["span"]["path"] == "/health"
    }));
    let dup_spans = span_exporter.take_spans()?;
    assert_otel_span_matches(
        &dup_spans,
        &dup_id,
        "GET",
        "/health",
        &["dup-first", "dup-second"],
    );

    // 4. Non-UTF8 raw bytes in X-Request-Id MUST be sanitized to a single UUIDv7.
    let non_utf8_res = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/health?raw=NON_UTF8_SECRET")
                .header("x-request-id", HeaderValue::from_bytes(&[0xff, 0xfe])?)
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(non_utf8_res.status(), StatusCode::OK);
    let non_utf8_id = non_utf8_res
        .headers()
        .get(&X_REQUEST_ID)
        .and_then(|v| v.to_str().ok())
        .ok_or("missing x-request-id header")?
        .to_owned();
    assert!(uuid::Uuid::parse_str(&non_utf8_id).is_ok());
    let non_utf8_bytes = to_bytes(non_utf8_res.into_body(), 64 * 1024).await?;
    let non_utf8_json: serde_json::Value = serde_json::from_slice(&non_utf8_bytes)?;
    assert_eq!(non_utf8_json["meta"]["request_id"], non_utf8_id);

    let (non_utf8_raw, non_utf8_entries) = buffer.take_raw_and_parsed()?;
    assert!(!non_utf8_raw.contains("NON_UTF8_SECRET"));
    assert!(non_utf8_entries.iter().any(|entry| {
        entry["span"]["name"] == "http_request"
            && entry["span"]["request_id"] == non_utf8_id
            && entry["span"]["method"] == "GET"
            && entry["span"]["path"] == "/health"
    }));
    let non_utf8_spans = span_exporter.take_spans()?;
    assert_otel_span_matches(
        &non_utf8_spans,
        &non_utf8_id,
        "GET",
        "/health",
        &["NON_UTF8_SECRET"],
    );

    // 5. Missing X-Request-Id MUST generate a UUIDv7 correlated in header, body, JSON logs, & OTel span.
    let missing_res = router
        .clone()
        .oneshot(Request::builder().uri("/health").body(Body::empty())?)
        .await?;
    assert_eq!(missing_res.status(), StatusCode::OK);
    let missing_id = missing_res
        .headers()
        .get(&X_REQUEST_ID)
        .and_then(|v| v.to_str().ok())
        .ok_or("missing x-request-id header")?
        .to_owned();
    assert!(uuid::Uuid::parse_str(&missing_id).is_ok());
    let missing_bytes = to_bytes(missing_res.into_body(), 64 * 1024).await?;
    let missing_json: serde_json::Value = serde_json::from_slice(&missing_bytes)?;
    assert_eq!(missing_json["meta"]["request_id"], missing_id);

    let (_, missing_entries) = buffer.take_raw_and_parsed()?;
    assert!(missing_entries.iter().any(|entry| {
        entry["span"]["name"] == "http_request"
            && entry["span"]["request_id"] == missing_id
            && entry["span"]["method"] == "GET"
            && entry["span"]["path"] == "/health"
    }));
    let missing_spans = span_exporter.take_spans()?;
    assert_otel_span_matches(&missing_spans, &missing_id, "GET", "/health", &[]);

    // 6. Oversized request rejected by RequestBodyLimitLayer (413) MUST still carry
    //    X-Request-Id and emit traced JSON + OTel spans without query strings.
    let big_res = router
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/health?secret=DO_NOT_LEAK_413")
                .header("x-request-id", "trace-413")
                .header(header::CONTENT_LENGTH, "2097152")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(big_res.status(), StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(
        big_res
            .headers()
            .get(&X_REQUEST_ID)
            .and_then(|v| v.to_str().ok()),
        Some("trace-413")
    );
    // Drain/drop response body so `TraceLayer`'s `ResponseBody` finishes and closes the OTel span
    // (mirroring Hyper completing the HTTP response stream on the wire).
    let _ = to_bytes(big_res.into_body(), 64 * 1024).await?;

    let (big_raw, big_entries) = buffer.take_raw_and_parsed()?;
    assert!(!big_raw.contains("DO_NOT_LEAK_413"));
    assert!(big_entries.iter().any(|entry| {
        entry["span"]["name"] == "http_request"
            && entry["span"]["request_id"] == "trace-413"
            && entry["span"]["method"] == "POST"
            && entry["span"]["path"] == "/health"
    }));
    let big_spans = span_exporter.take_spans()?;
    assert_otel_span_matches(
        &big_spans,
        "trace-413",
        "POST",
        "/health",
        &["DO_NOT_LEAK_413"],
    );

    // 7. Unknown route (404) MUST propagate X-Request-Id and strip query strings.
    let not_found_res = router
        .oneshot(
            Request::builder()
                .uri("/no-such-route?token=DO_NOT_LEAK_404")
                .header("x-request-id", "trace-404")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(not_found_res.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        not_found_res
            .headers()
            .get(&X_REQUEST_ID)
            .and_then(|v| v.to_str().ok()),
        Some("trace-404")
    );
    let _ = to_bytes(not_found_res.into_body(), 64 * 1024).await?;
    let (nf_raw, nf_entries) = buffer.take_raw_and_parsed()?;
    assert!(!nf_raw.contains("DO_NOT_LEAK_404"));
    assert!(nf_entries.iter().any(|entry| {
        entry["span"]["name"] == "http_request"
            && entry["span"]["request_id"] == "trace-404"
            && entry["span"]["method"] == "GET"
            && entry["span"]["path"] == "/no-such-route"
    }));
    let nf_spans = span_exporter.take_spans()?;
    assert_otel_span_matches(
        &nf_spans,
        "trace-404",
        "GET",
        "/no-such-route",
        &["DO_NOT_LEAK_404"],
    );

    // 8. Degraded 503 response on /ready MUST correlate request_id in JSON logs (including
    //    DefaultOnFailure) and OTel spans without leaking query parameters.
    let degraded_router = build_router(make_state(false));
    let degraded_res = degraded_router
        .oneshot(
            Request::builder()
                .uri("/ready?secret=DO_NOT_LEAK_503")
                .header("x-request-id", "trace-503")
                .body(Body::empty())?,
        )
        .await?;
    assert_eq!(degraded_res.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        degraded_res
            .headers()
            .get(&X_REQUEST_ID)
            .and_then(|v| v.to_str().ok()),
        Some("trace-503")
    );
    let _ = to_bytes(degraded_res.into_body(), 64 * 1024).await?;
    let (deg_raw, deg_entries) = buffer.take_raw_and_parsed()?;
    assert!(!deg_raw.contains("DO_NOT_LEAK_503"));
    assert!(deg_entries.iter().any(|entry| {
        entry["span"]["name"] == "http_request"
            && entry["span"]["request_id"] == "trace-503"
            && entry["span"]["method"] == "GET"
            && entry["span"]["path"] == "/ready"
    }));
    let deg_spans = span_exporter.take_spans()?;
    assert_otel_span_matches(
        &deg_spans,
        "trace-503",
        "GET",
        "/ready",
        &["DO_NOT_LEAK_503"],
    );

    let _ = tracer_provider.shutdown();
    Ok(())
}
