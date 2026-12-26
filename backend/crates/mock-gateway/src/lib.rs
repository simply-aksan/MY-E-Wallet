//! Built-in Mock Payment & Card-Network Simulator (`crates/mock-gateway`).

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented
)]

use axum::http::Request;
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use tower_http::trace::{DefaultOnResponse, TraceLayer};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SimulatorHealth {
    pub status: String,
    pub service: String,
    pub version: String,
}

async fn health_handler() -> Json<SimulatorHealth> {
    Json(SimulatorHealth {
        status: "ok".to_owned(),
        service: "aurelia-mock-gateway".to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
    })
}

/// Creates the per-request tracing span with HTTP method and URL path only, stripping raw
/// query strings so simulated webhook/payment parameters never leak into structured logs.
fn make_http_request_span<B>(req: &Request<B>) -> tracing::Span {
    tracing::info_span!(
        "http_request",
        method = %req.method(),
        path = %req.uri().path(),
    )
}

pub fn build_router() -> Router {
    Router::new().route("/health", get(health_handler)).layer(
        TraceLayer::new_for_http()
            .make_span_with(make_http_request_span)
            .on_response(DefaultOnResponse::new().level(tracing::Level::INFO)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use std::io::Write;
    use std::sync::{Arc, Mutex};
    use tower::ServiceExt;
    use tracing_subscriber::layer::SubscriberExt;

    #[derive(Clone, Default)]
    struct SharedBuf(Arc<Mutex<Vec<u8>>>);

    struct BufWriter(Arc<Mutex<Vec<u8>>>);

    impl Write for BufWriter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            let mut guard = self
                .0
                .lock()
                .map_err(|_| std::io::Error::other("buffer lock poisoned"))?;
            guard.extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for SharedBuf {
        type Writer = BufWriter;

        fn make_writer(&'a self) -> Self::Writer {
            BufWriter(Arc::clone(&self.0))
        }
    }

    #[tokio::test]
    async fn mock_gateway_health_returns_200_and_strips_query_strings_from_trace()
    -> Result<(), Box<dyn std::error::Error>> {
        let buf = SharedBuf::default();
        let subscriber = tracing_subscriber::registry()
            .with(tracing_subscriber::EnvFilter::new("debug,tower_http=debug"))
            .with(
                tracing_subscriber::fmt::layer()
                    .json()
                    .with_current_span(true)
                    .with_span_list(false)
                    .with_writer(buf.clone()),
            );
        let _ = tracing::subscriber::set_global_default(subscriber);

        let app = build_router();
        let res = app
            .oneshot(
                Request::builder()
                    .uri("/health?api_key=MOCK_SECRET_999")
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(res.status(), StatusCode::OK);

        let raw = {
            let guard = buf.0.lock().map_err(|_| "buffer lock poisoned")?;
            String::from_utf8(guard.clone())?
        };
        assert!(!raw.contains("MOCK_SECRET_999"));
        assert!(!raw.contains('?'));
        assert!(raw.contains("\"path\":\"/health\""));
        Ok(())
    }
}
