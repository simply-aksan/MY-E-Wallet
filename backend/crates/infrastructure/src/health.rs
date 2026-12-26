//! Live dependency readiness checker implementing `domain::HealthCheckPort`.

use crate::db::ping_postgres;
use crate::redis::ping_redis;
use crate::storage::ObjectStorageClient;
use async_trait::async_trait;
use deadpool_redis::Pool as RedisPool;
use domain::{DependencyCheck, DependencyHealth, HealthCheckPort, SystemHealthReport};
use sqlx::PgPool;
use std::future::Future;
use std::time::{Duration, Instant};

const PROBE_TIMEOUT: Duration = Duration::from_secs(3);

/// Probes live PostgreSQL, Redis, and MinIO (`kyc-vault`) connectivity concurrently.
#[derive(Clone)]
pub struct InfraHealthChecker {
    pg_pool: PgPool,
    redis_pool: RedisPool,
    storage: ObjectStorageClient,
}

impl InfraHealthChecker {
    #[must_use]
    pub const fn new(pg_pool: PgPool, redis_pool: RedisPool, storage: ObjectStorageClient) -> Self {
        Self {
            pg_pool,
            redis_pool,
            storage,
        }
    }
}

async fn run_probe<F, E>(label: &'static str, fut: F) -> DependencyCheck
where
    F: Future<Output = Result<(), E>>,
    E: std::fmt::Display,
{
    let started = Instant::now();
    match tokio::time::timeout(PROBE_TIMEOUT, fut).await {
        Ok(Ok(())) => DependencyCheck {
            status: DependencyHealth::Up,
            latency_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            error: None,
        },
        Ok(Err(err)) => {
            tracing::warn!(dependency = label, error = %err, "readiness probe failed");
            DependencyCheck {
                status: DependencyHealth::Down,
                latency_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
                // Return a generic diagnostic message so internal credentials/hosts never leak via `/ready`.
                error: Some(format!("{label} connectivity check failed")),
            }
        }
        Err(_) => {
            tracing::warn!(dependency = label, "readiness probe timed out");
            DependencyCheck {
                status: DependencyHealth::Down,
                latency_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
                error: Some(format!("{label} connectivity check timed out")),
            }
        }
    }
}

#[async_trait]
impl HealthCheckPort for InfraHealthChecker {
    async fn check_readiness(&self) -> SystemHealthReport {
        let (postgres, redis, minio) = tokio::join!(
            run_probe("postgres", ping_postgres(&self.pg_pool)),
            run_probe("redis", ping_redis(&self.redis_pool)),
            run_probe("minio", self.storage.ping_bucket()),
        );

        let ready = postgres.status == DependencyHealth::Up
            && redis.status == DependencyHealth::Up
            && minio.status == DependencyHealth::Up;

        SystemHealthReport {
            ready,
            postgres,
            redis,
            minio,
        }
    }
}
