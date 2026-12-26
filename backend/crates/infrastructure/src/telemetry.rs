//! Structured JSON tracing, optional OpenTelemetry OTLP export, and Prometheus metrics setup.

use crate::config::{LogFormat, TelemetryConfig};
use crate::error::InfraError;
use metrics_exporter_prometheus::{PrometheusBuilder, PrometheusHandle};
use opentelemetry::KeyValue;
use opentelemetry::trace::TracerProvider as _;
use opentelemetry_otlp::WithExportConfig;
use opentelemetry_sdk::Resource;
use opentelemetry_sdk::trace::SdkTracerProvider;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

/// Holds the OpenTelemetry tracer provider so spans flush cleanly on graceful shutdown.
pub struct TelemetryGuard {
    tracer_provider: Option<SdkTracerProvider>,
}

impl TelemetryGuard {
    /// Synchronously flushes and shuts down the OTLP tracer provider (used as a fallback in `Drop`).
    pub fn shutdown(&mut self) {
        if let Some(provider) = self.tracer_provider.take() {
            let _ = provider.shutdown();
        }
    }

    /// Asynchronously flushes and shuts down the OTLP tracer provider on Tokio's blocking pool
    /// so synchronous channel waits inside `SdkTracerProvider::shutdown` never stall async workers.
    pub async fn shutdown_async(&mut self) {
        if let Some(provider) = self.tracer_provider.take() {
            let _ = tokio::task::spawn_blocking(move || {
                let _ = provider.shutdown();
            })
            .await;
        }
    }
}

impl Drop for TelemetryGuard {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Initializes structured JSON (or pretty) tracing with optional OTLP export to Tempo.
pub fn init_telemetry(cfg: &TelemetryConfig) -> Result<TelemetryGuard, InfraError> {
    let env_filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,sqlx=warn,tower_http=info"));

    let tracer_provider = if let Some(endpoint) = &cfg.otlp_endpoint {
        let exporter = opentelemetry_otlp::SpanExporter::builder()
            .with_tonic()
            .with_endpoint(endpoint.clone())
            .build()
            .map_err(|e| InfraError::Telemetry(format!("failed to build OTLP exporter: {e}")))?;

        let resource = Resource::builder()
            .with_attribute(KeyValue::new("service.name", cfg.service_name.clone()))
            .build();

        let provider = SdkTracerProvider::builder()
            .with_resource(resource)
            .with_batch_exporter(exporter)
            .build();

        Some(provider)
    } else {
        None
    };

    let result = match cfg.log_format {
        LogFormat::Json => {
            let otel_layer = tracer_provider.as_ref().map(|provider| {
                tracing_opentelemetry::layer().with_tracer(provider.tracer("aurelia-pay"))
            });
            tracing_subscriber::registry()
                .with(env_filter)
                .with(otel_layer)
                .with(
                    tracing_subscriber::fmt::layer()
                        .json()
                        .with_current_span(true)
                        .with_span_list(false)
                        .with_target(true),
                )
                .try_init()
        }
        LogFormat::Pretty => {
            let otel_layer = tracer_provider.as_ref().map(|provider| {
                tracing_opentelemetry::layer().with_tracer(provider.tracer("aurelia-pay"))
            });
            tracing_subscriber::registry()
                .with(env_filter)
                .with(otel_layer)
                .with(tracing_subscriber::fmt::layer().pretty())
                .try_init()
        }
    };

    if let Err(err) = result {
        // Ignore already-initialized errors in multi-test binaries, surface anything else.
        tracing::debug!("tracing subscriber already initialized: {err}");
    }

    Ok(TelemetryGuard { tracer_provider })
}

/// Installs the global Prometheus metrics recorder and returns a scrape handle for `/metrics`.
pub fn init_prometheus_metrics() -> Result<PrometheusHandle, InfraError> {
    PrometheusBuilder::new()
        .install_recorder()
        .map_err(|e| InfraError::Telemetry(format!("failed to install Prometheus recorder: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn otlp_telemetry_initializes_and_shuts_down_cleanly_inside_tokio()
    -> Result<(), InfraError> {
        let cfg = TelemetryConfig {
            service_name: "aurelia-telemetry-test".to_owned(),
            log_format: LogFormat::Json,
            otlp_endpoint: Some("http://127.0.0.1:19999".to_owned()),
        };

        let mut guard = init_telemetry(&cfg)?;
        guard.shutdown_async().await;
        Ok(())
    }
}
