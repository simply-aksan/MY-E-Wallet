//! HTTP routes, DTOs, and middleware for Phase 01 system & bootstrap endpoints.

use crate::response::{
    ApiSuccess, MakeRequestUuidV7, X_REQUEST_ID, extract_request_id,
    sanitize_request_id_middleware, validated_request_id,
};
use crate::state::AppState;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, Request, StatusCode, header};
use axum::middleware;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use domain::{DependencyCheck, DependencyHealth};
use serde::{Deserialize, Serialize};
use tower::ServiceBuilder;
use tower_http::limit::RequestBodyLimitLayer;
use tower_http::request_id::{PropagateRequestIdLayer, SetRequestIdLayer};
use tower_http::trace::{DefaultOnResponse, TraceLayer};
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct HealthResponse {
    pub status: String,
    pub service: String,
    pub version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum DependencyStatusDto {
    Up,
    Down,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct DependencyCheckDto {
    pub status: DependencyStatusDto,
    pub latency_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl From<DependencyCheck> for DependencyCheckDto {
    fn from(value: DependencyCheck) -> Self {
        Self {
            status: match value.status {
                DependencyHealth::Up => DependencyStatusDto::Up,
                DependencyHealth::Down => DependencyStatusDto::Down,
            },
            latency_ms: value.latency_ms,
            error: value.error,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ReadinessDependenciesDto {
    pub postgres: DependencyCheckDto,
    pub redis: DependencyCheckDto,
    pub minio: DependencyCheckDto,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ReadinessResponse {
    pub status: String,
    pub dependencies: ReadinessDependenciesDto,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct MinAppVersionsDto {
    pub ios: String,
    pub android: String,
    pub web: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct MaintenanceDto {
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct FeatureFlagsDto {
    pub virtual_cards: bool,
    pub split_bills: bool,
    pub scheduled_transfers: bool,
    pub qr_pay: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct AppConfigResponse {
    pub min_versions: MinAppVersionsDto,
    pub maintenance: MaintenanceDto,
    pub feature_flags: FeatureFlagsDto,
    pub supported_currencies: Vec<String>,
}

/// Liveness probe confirming the HTTP edge process is running.
#[utoipa::path(
    get,
    path = "/health",
    tag = "System",
    responses(
        (status = 200, description = "Service is alive", body = ApiSuccess<HealthResponse>)
    )
)]
pub async fn health_handler(headers: HeaderMap) -> Json<ApiSuccess<HealthResponse>> {
    metrics::counter!("aurelia_http_requests_total", "route" => "/health").increment(1);
    let request_id = extract_request_id(&headers);
    Json(ApiSuccess::new(
        HealthResponse {
            status: "ok".to_owned(),
            service: "aurelia-api".to_owned(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
        },
        request_id,
    ))
}

/// Readiness probe verifying live connectivity to PostgreSQL, Redis, and MinIO (`kyc-vault`).
#[utoipa::path(
    get,
    path = "/ready",
    tag = "System",
    responses(
        (status = 200, description = "All dependencies are reachable", body = ApiSuccess<ReadinessResponse>),
        (status = 503, description = "One or more dependencies are unavailable", body = ApiSuccess<ReadinessResponse>)
    )
)]
pub async fn ready_handler(State(state): State<AppState>, headers: HeaderMap) -> Response {
    metrics::counter!("aurelia_http_requests_total", "route" => "/ready").increment(1);
    let request_id = extract_request_id(&headers);
    let report = state.readiness.execute().await;

    let status_code = if report.ready {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };

    let payload = ReadinessResponse {
        status: if report.ready {
            "ready".to_owned()
        } else {
            "degraded".to_owned()
        },
        dependencies: ReadinessDependenciesDto {
            postgres: report.postgres.into(),
            redis: report.redis.into(),
            minio: report.minio.into(),
        },
    };

    (status_code, Json(ApiSuccess::new(payload, request_id))).into_response()
}

/// Prometheus metrics scrape endpoint in OpenMetrics/Prometheus text exposition format.
#[utoipa::path(
    get,
    path = "/metrics",
    tag = "System",
    responses(
        (status = 200, description = "Prometheus metrics exposition text", content_type = "text/plain; version=0.0.4; charset=utf-8", body = String)
    )
)]
pub async fn metrics_handler(State(state): State<AppState>) -> Response {
    let body = (state.metrics_renderer)();
    let mut response = (StatusCode::OK, body).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/plain; version=0.0.4; charset=utf-8"),
    );
    response
}

/// Public client bootstrap configuration (minimum app versions, maintenance flags, feature flags).
#[utoipa::path(
    get,
    path = "/api/v1/app/config",
    tag = "System",
    responses(
        (status = 200, description = "Runtime application configuration", body = ApiSuccess<AppConfigResponse>)
    )
)]
pub async fn app_config_handler(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Json<ApiSuccess<AppConfigResponse>> {
    metrics::counter!("aurelia_http_requests_total", "route" => "/api/v1/app/config").increment(1);
    let request_id = extract_request_id(&headers);
    let cfg = state.app_config.get_config();

    let payload = AppConfigResponse {
        min_versions: MinAppVersionsDto {
            ios: cfg.min_versions.ios,
            android: cfg.min_versions.android,
            web: cfg.min_versions.web,
        },
        maintenance: MaintenanceDto {
            enabled: cfg.maintenance.enabled,
            message: cfg.maintenance.message,
        },
        feature_flags: FeatureFlagsDto {
            virtual_cards: cfg.feature_flags.virtual_cards,
            split_bills: cfg.feature_flags.split_bills,
            scheduled_transfers: cfg.feature_flags.scheduled_transfers,
            qr_pay: cfg.feature_flags.qr_pay,
        },
        supported_currencies: cfg
            .supported_currencies
            .into_iter()
            .map(|c| c.as_str().to_owned())
            .collect(),
    };

    Json(ApiSuccess::new(payload, request_id))
}

const DEFAULT_REQUEST_BODY_LIMIT_BYTES: usize = 1024 * 1024; // 1 MiB safe default cap

/// Builds the per-request tracing span with the sanitized `X-Request-Id`, HTTP method, and URL
/// path (deliberately omitting raw query strings so tokens/PII in query parameters never enter
/// structured JSON logs or OpenTelemetry/Tempo traces).
fn make_http_request_span<B>(req: &Request<B>) -> tracing::Span {
    let request_id = validated_request_id(req.headers()).unwrap_or("unknown");

    tracing::info_span!(
        "http_request",
        request_id = %request_id,
        method = %req.method(),
        path = %req.uri().path(),
    )
}

/// Constructs the complete Axum router with sanitized `X-Request-Id` propagation,
/// structured HTTP tracing carrying `request_id`/`method`/`path`, and bounded request body limits.
pub fn build_router(state: AppState) -> Router {
    let middleware = ServiceBuilder::new()
        .layer(middleware::from_fn(sanitize_request_id_middleware))
        .layer(SetRequestIdLayer::new(
            X_REQUEST_ID.clone(),
            MakeRequestUuidV7,
        ))
        .layer(PropagateRequestIdLayer::new(X_REQUEST_ID.clone()))
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(make_http_request_span)
                .on_response(DefaultOnResponse::new().level(tracing::Level::INFO)),
        )
        .layer(RequestBodyLimitLayer::new(DEFAULT_REQUEST_BODY_LIMIT_BYTES));

    Router::new()
        .route("/health", get(health_handler))
        .route("/ready", get(ready_handler))
        .route("/metrics", get(metrics_handler))
        .route("/api/v1/app/config", get(app_config_handler))
        .layer(middleware)
        .with_state(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use application::{
        AppConfigSnapshot, AppConfigUseCase, FeatureFlags, MaintenanceState, MinAppVersions,
        ReadinessUseCase,
    };
    use async_trait::async_trait;
    use axum::body::Body;
    use domain::{Currency, HealthCheckPort, SystemHealthReport};
    use std::sync::Arc;
    use tower::ServiceExt;

    struct StubHealthPort {
        report: SystemHealthReport,
    }

    #[async_trait]
    impl HealthCheckPort for StubHealthPort {
        async fn check_readiness(&self) -> SystemHealthReport {
            self.report.clone()
        }
    }

    fn make_state(report: SystemHealthReport) -> AppState {
        let app_cfg = AppConfigSnapshot {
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
        };

        AppState::new(
            ReadinessUseCase::new(Arc::new(StubHealthPort { report })),
            AppConfigUseCase::new(app_cfg),
            Arc::new(|| "# TYPE aurelia_up gauge\naurelia_up 1\n".to_owned()),
        )
    }

    fn ok_check() -> DependencyCheck {
        DependencyCheck {
            status: DependencyHealth::Up,
            latency_ms: 1,
            error: None,
        }
    }

    fn down_check(msg: &str) -> DependencyCheck {
        DependencyCheck {
            status: DependencyHealth::Down,
            latency_ms: 5,
            error: Some(msg.to_owned()),
        }
    }

    #[tokio::test]
    async fn health_metrics_and_app_config_return_200_with_request_id()
    -> Result<(), Box<dyn std::error::Error>> {
        let router = build_router(make_state(SystemHealthReport {
            ready: true,
            postgres: ok_check(),
            redis: ok_check(),
            minio: ok_check(),
        }));

        let health_res = router
            .clone()
            .oneshot(Request::builder().uri("/health").body(Body::empty())?)
            .await?;
        assert_eq!(health_res.status(), StatusCode::OK);
        assert!(health_res.headers().contains_key(&X_REQUEST_ID));

        let metrics_res = router
            .clone()
            .oneshot(Request::builder().uri("/metrics").body(Body::empty())?)
            .await?;
        assert_eq!(metrics_res.status(), StatusCode::OK);

        let cfg_res = router
            .oneshot(
                Request::builder()
                    .uri("/api/v1/app/config")
                    .body(Body::empty())?,
            )
            .await?;
        assert_eq!(cfg_res.status(), StatusCode::OK);
        assert!(cfg_res.headers().contains_key(&X_REQUEST_ID));

        Ok(())
    }

    #[tokio::test]
    async fn ready_returns_200_when_all_up_and_503_when_any_down()
    -> Result<(), Box<dyn std::error::Error>> {
        let ready_router = build_router(make_state(SystemHealthReport {
            ready: true,
            postgres: ok_check(),
            redis: ok_check(),
            minio: ok_check(),
        }));
        let ok_res = ready_router
            .oneshot(Request::builder().uri("/ready").body(Body::empty())?)
            .await?;
        assert_eq!(ok_res.status(), StatusCode::OK);

        let degraded_router = build_router(make_state(SystemHealthReport {
            ready: false,
            postgres: ok_check(),
            redis: down_check("redis connectivity check failed"),
            minio: ok_check(),
        }));
        let fail_res = degraded_router
            .oneshot(Request::builder().uri("/ready").body(Body::empty())?)
            .await?;
        assert_eq!(fail_res.status(), StatusCode::SERVICE_UNAVAILABLE);

        Ok(())
    }

    #[tokio::test]
    async fn request_id_sanitization_keeps_header_and_meta_identical()
    -> Result<(), Box<dyn std::error::Error>> {
        let router = build_router(make_state(SystemHealthReport {
            ready: true,
            postgres: ok_check(),
            redis: ok_check(),
            minio: ok_check(),
        }));

        // Whitespace-only X-Request-Id MUST be replaced by a single fresh UUIDv7 in both header & body
        let ws_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/health")
                    .header("x-request-id", "   ")
                    .body(Body::empty())?,
            )
            .await?;
        let ws_header = ws_res
            .headers()
            .get(&X_REQUEST_ID)
            .and_then(|v| v.to_str().ok())
            .ok_or("missing x-request-id header")?
            .to_owned();
        let ws_bytes = axum::body::to_bytes(ws_res.into_body(), 64 * 1024).await?;
        let ws_json: serde_json::Value = serde_json::from_slice(&ws_bytes)?;
        assert_eq!(ws_json["meta"]["request_id"], ws_header);
        assert!(uuid::Uuid::parse_str(&ws_header).is_ok());

        // Oversized (>128 chars) X-Request-Id MUST be replaced
        let huge = "a".repeat(200);
        let huge_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/health")
                    .header("x-request-id", &huge)
                    .body(Body::empty())?,
            )
            .await?;
        let huge_header = huge_res
            .headers()
            .get(&X_REQUEST_ID)
            .and_then(|v| v.to_str().ok())
            .ok_or("missing x-request-id header")?
            .to_owned();
        assert_ne!(huge_header, huge);
        let huge_bytes = axum::body::to_bytes(huge_res.into_body(), 64 * 1024).await?;
        let huge_json: serde_json::Value = serde_json::from_slice(&huge_bytes)?;
        assert_eq!(huge_json["meta"]["request_id"], huge_header);

        // Valid client X-Request-Id MUST be preserved identically in header and body
        let valid = "client-trace-2026.01_ok";
        let ok_res = router
            .oneshot(
                Request::builder()
                    .uri("/health")
                    .header("x-request-id", valid)
                    .body(Body::empty())?,
            )
            .await?;
        let ok_header = ok_res
            .headers()
            .get(&X_REQUEST_ID)
            .and_then(|v| v.to_str().ok())
            .ok_or("missing x-request-id header")?
            .to_owned();
        let ok_bytes = axum::body::to_bytes(ok_res.into_body(), 64 * 1024).await?;
        let ok_json: serde_json::Value = serde_json::from_slice(&ok_bytes)?;
        assert_eq!(ok_header, valid);
        assert_eq!(ok_json["meta"]["request_id"], valid);

        // Duplicate ambiguous X-Request-Id headers MUST be replaced by a single fresh UUIDv7
        let dup_res = build_router(make_state(SystemHealthReport {
            ready: true,
            postgres: ok_check(),
            redis: ok_check(),
            minio: ok_check(),
        }))
        .oneshot(
            Request::builder()
                .uri("/health")
                .header("x-request-id", "dup-first")
                .header("x-request-id", "dup-second")
                .body(Body::empty())?,
        )
        .await?;
        let dup_header = dup_res
            .headers()
            .get(&X_REQUEST_ID)
            .and_then(|v| v.to_str().ok())
            .ok_or("missing x-request-id header")?
            .to_owned();
        assert_ne!(dup_header, "dup-first");
        assert_ne!(dup_header, "dup-second");
        assert!(uuid::Uuid::parse_str(&dup_header).is_ok());
        let dup_bytes = axum::body::to_bytes(dup_res.into_body(), 64 * 1024).await?;
        let dup_json: serde_json::Value = serde_json::from_slice(&dup_bytes)?;
        assert_eq!(dup_json["meta"]["request_id"], dup_header);

        Ok(())
    }
}
