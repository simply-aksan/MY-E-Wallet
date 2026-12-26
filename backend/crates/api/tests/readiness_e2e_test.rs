//! End-to-end HTTP readiness tests exercising real `InfraHealthChecker` against
//! live PostgreSQL plus real `deadpool-redis` and `aws-sdk-s3` clients.

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented
)]

use api::{AppState, build_router};
use application::{
    AppConfigSnapshot, AppConfigUseCase, FeatureFlags, MaintenanceState, MinAppVersions,
    ReadinessUseCase,
};
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use axum::routing::head;
use domain::Currency;
use infrastructure::{
    DatabaseConfig, InfraHealthChecker, ObjectStorageClient, RedisConfig, StorageConfig,
    create_pg_pool_lazy, create_redis_pool, init_prometheus_metrics,
};
use secrecy::SecretString;
use std::env;
use std::error::Error;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tower::ServiceExt;

fn sample_app_config() -> AppConfigSnapshot {
    AppConfigSnapshot {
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
    }
}

fn pg_config_from_env() -> Result<DatabaseConfig, Box<dyn Error>> {
    let _ = dotenvy::dotenv();
    let url = env::var("DATABASE_URL")
        .or_else(|_| env::var("DATABASE_MIGRATOR_URL"))
        .map_err(|_| "DATABASE_URL or DATABASE_MIGRATOR_URL must be set")?;
    Ok(DatabaseConfig {
        url: SecretString::from(url),
        migrator_url: None,
        max_connections: 4,
        min_connections: 1,
        acquire_timeout_secs: 3,
        lock_timeout_ms: 3_000,
        statement_timeout_ms: 10_000,
        idle_in_tx_timeout_ms: 30_000,
    })
}

/// Spawns a minimal Redis RESP2 responder supporting pipelined handshake commands
/// (`CLIENT SETINFO`, `SELECT`, `PING`) for wire-level testing of `deadpool-redis`
/// when a local Redis container is not running.
async fn spawn_resp_pong_listener() -> Result<(String, tokio::task::JoinHandle<()>), Box<dyn Error>>
{
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let handle = tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut pending = Vec::<u8>::new();
                let mut buf = [0u8; 1024];
                loop {
                    match socket.read(&mut buf).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            pending.extend_from_slice(&buf[..n]);
                            while let Some((cmd, consumed)) = parse_resp_command(&pending) {
                                pending.drain(..consumed);
                                let reply: &[u8] = if cmd.eq_ignore_ascii_case("PING") {
                                    b"+PONG\r\n"
                                } else if cmd.eq_ignore_ascii_case("HELLO") {
                                    b"-ERR unknown command\r\n"
                                } else {
                                    b"+OK\r\n"
                                };
                                if socket.write_all(reply).await.is_err() {
                                    return;
                                }
                            }
                        }
                    }
                }
            });
        }
    });
    Ok((format!("redis://127.0.0.1:{}/0", addr.port()), handle))
}

/// Parses one RESP2 array command (`*N\r\n$len\r\narg\r\n...`), returning `(command_name, bytes_consumed)`.
fn parse_resp_command(data: &[u8]) -> Option<(String, usize)> {
    if !data.starts_with(b"*") {
        return None;
    }
    let first_crlf = find_crlf(data)?;
    let arg_count: usize = std::str::from_utf8(&data[1..first_crlf])
        .ok()?
        .parse()
        .ok()?;
    let mut pos = first_crlf + 2;
    let mut cmd_name = String::new();

    for idx in 0..arg_count {
        if data.get(pos) != Some(&b'$') {
            return None;
        }
        let len_crlf = find_crlf(&data[pos..])?;
        let bulk_len: usize = std::str::from_utf8(&data[pos + 1..pos + len_crlf])
            .ok()?
            .parse()
            .ok()?;
        let body_start = pos + len_crlf + 2;
        let body_end = body_start + bulk_len;
        if data.len() < body_end + 2 {
            return None;
        }
        if idx == 0 {
            cmd_name = String::from_utf8_lossy(&data[body_start..body_end]).into_owned();
        }
        pos = body_end + 2;
    }

    Some((cmd_name, pos))
}

fn find_crlf(data: &[u8]) -> Option<usize> {
    data.windows(2).position(|w| w == b"\r\n")
}

/// Spawns a minimal S3-compatible HTTP responder serving `HEAD /kyc-vault -> 200 OK`
/// so real `aws-sdk-s3` request signing and `head_bucket` handling are exercised end-to-end.
async fn spawn_s3_head_bucket_listener(
    bucket_name: &'static str,
) -> Result<(String, tokio::task::JoinHandle<()>), Box<dyn Error>> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let route = format!("/{bucket_name}");
    let route_slash = format!("/{bucket_name}/");
    let ok_head = || async { (StatusCode::OK, [("x-amz-bucket-region", "us-east-1")]) };
    let app = axum::Router::new()
        .route(&route, head(ok_head))
        .route(&route_slash, head(ok_head));
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    Ok((format!("http://127.0.0.1:{}", addr.port()), handle))
}

#[tokio::test]
async fn ready_endpoint_verifies_real_postgres_redis_and_s3_clients() -> Result<(), Box<dyn Error>>
{
    let pg_pool = create_pg_pool_lazy(&pg_config_from_env()?)?;

    // If CI/local sets REAL_INFRA_READY_TEST=1, probe real REDIS_URL & S3_ENDPOINT directly;
    // otherwise exercise real `deadpool_redis` + `aws_sdk_s3` clients against wire responders + live PG.
    let (redis_url, redis_guard) = if env::var("REAL_INFRA_READY_TEST").ok().as_deref() == Some("1")
    {
        (
            env::var("REDIS_URL").unwrap_or_else(|_| "redis://127.0.0.1:6379/0".to_owned()),
            None,
        )
    } else {
        let (url, h) = spawn_resp_pong_listener().await?;
        (url, Some(h))
    };

    let (s3_endpoint, s3_guard) = if env::var("REAL_INFRA_READY_TEST").ok().as_deref() == Some("1")
    {
        (
            env::var("S3_ENDPOINT").unwrap_or_else(|_| "http://127.0.0.1:9000".to_owned()),
            None,
        )
    } else {
        let (url, h) = spawn_s3_head_bucket_listener("kyc-vault").await?;
        (url, Some(h))
    };

    let redis_pool = create_redis_pool(&RedisConfig {
        url: SecretString::from(redis_url),
        pool_max_size: 4,
    })?;

    let storage = ObjectStorageClient::new(&StorageConfig {
        endpoint: s3_endpoint,
        region: "us-east-1".to_owned(),
        bucket_kyc: "kyc-vault".to_owned(),
        access_key: SecretString::from(
            env::var("S3_ACCESS_KEY").unwrap_or_else(|_| "test_access_key".to_owned()),
        ),
        secret_key: SecretString::from(
            env::var("S3_SECRET_KEY").unwrap_or_else(|_| "test_secret_key".to_owned()),
        ),
        force_path_style: true,
    })
    .await?;

    let prom_handle = init_prometheus_metrics()?;
    let metrics_renderer = Arc::new(move || prom_handle.render());

    let checker = Arc::new(InfraHealthChecker::new(
        pg_pool.clone(),
        redis_pool,
        storage,
    ));
    let state = AppState::new(
        ReadinessUseCase::new(checker),
        AppConfigUseCase::new(sample_app_config()),
        metrics_renderer.clone(),
    );
    let router = build_router(state);

    let health_res = router
        .clone()
        .oneshot(Request::builder().uri("/health").body(Body::empty())?)
        .await?;
    assert_eq!(health_res.status(), StatusCode::OK);

    let res = router
        .clone()
        .oneshot(Request::builder().uri("/ready").body(Body::empty())?)
        .await?;
    let status = res.status();
    let body_bytes = to_bytes(res.into_body(), 1024 * 64).await?;
    let json: serde_json::Value = serde_json::from_slice(&body_bytes)?;
    assert_eq!(status, StatusCode::OK, "unexpected /ready payload: {json}");
    assert_eq!(json["data"]["status"], "ready");
    assert_eq!(json["data"]["dependencies"]["postgres"]["status"], "up");
    assert_eq!(json["data"]["dependencies"]["redis"]["status"], "up");
    assert_eq!(json["data"]["dependencies"]["minio"]["status"], "up");

    // Verify real Prometheus recorder captures counters emitted by /health and /ready.
    let metrics_res = router
        .oneshot(Request::builder().uri("/metrics").body(Body::empty())?)
        .await?;
    assert_eq!(metrics_res.status(), StatusCode::OK);
    let metrics_bytes = to_bytes(metrics_res.into_body(), 1024 * 64).await?;
    let metrics_text = String::from_utf8(metrics_bytes.to_vec())?;
    assert!(
        metrics_text.contains("aurelia_http_requests_total{route=\"/health\"} 1"),
        "expected /health counter in /metrics output: {metrics_text}"
    );
    assert!(
        metrics_text.contains("aurelia_http_requests_total{route=\"/ready\"} 1"),
        "expected /ready counter in /metrics output: {metrics_text}"
    );

    if let Some(h) = redis_guard {
        h.abort();
    }
    if let Some(h) = s3_guard {
        h.abort();
    }

    // Now test degraded readiness: live Postgres UP, unreachable Redis & MinIO -> 503 with zero secret leaks
    let secret_sentinel = "SECRET_REDIS_PASS_NEVER_LEAK";
    let closed_listener = TcpListener::bind("127.0.0.1:0").await?;
    let closed_port = closed_listener.local_addr()?.port();
    drop(closed_listener);

    let bad_redis = create_redis_pool(&RedisConfig {
        url: SecretString::from(format!(
            "redis://:{secret_sentinel}@127.0.0.1:{closed_port}/0"
        )),
        pool_max_size: 2,
    })?;
    let bad_storage = ObjectStorageClient::new(&StorageConfig {
        endpoint: format!("http://127.0.0.1:{closed_port}"),
        region: "us-east-1".to_owned(),
        bucket_kyc: "kyc-vault".to_owned(),
        access_key: SecretString::from(secret_sentinel.to_owned()),
        secret_key: SecretString::from(secret_sentinel.to_owned()),
        force_path_style: true,
    })
    .await?;

    let degraded_checker = Arc::new(InfraHealthChecker::new(pg_pool, bad_redis, bad_storage));
    let degraded_router = build_router(AppState::new(
        ReadinessUseCase::new(degraded_checker),
        AppConfigUseCase::new(sample_app_config()),
        Arc::new(String::new),
    ));

    let fail_res = degraded_router
        .oneshot(Request::builder().uri("/ready").body(Body::empty())?)
        .await?;
    assert_eq!(fail_res.status(), StatusCode::SERVICE_UNAVAILABLE);

    let fail_bytes = to_bytes(fail_res.into_body(), 1024 * 64).await?;
    let fail_text = String::from_utf8_lossy(&fail_bytes);
    assert!(!fail_text.contains(secret_sentinel));

    let fail_json: serde_json::Value = serde_json::from_slice(&fail_bytes)?;
    assert_eq!(fail_json["data"]["status"], "degraded");
    assert_eq!(
        fail_json["data"]["dependencies"]["postgres"]["status"],
        "up"
    );
    assert_eq!(fail_json["data"]["dependencies"]["redis"]["status"], "down");
    assert_eq!(fail_json["data"]["dependencies"]["minio"]["status"], "down");

    Ok(())
}
