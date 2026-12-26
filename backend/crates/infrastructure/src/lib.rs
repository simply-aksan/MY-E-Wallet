//! Infrastructure adapters for Aurelia Pay (PostgreSQL/SQLx, Redis, MinIO/S3, Telemetry, Config).

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented
)]

pub mod config;
pub mod db;
pub mod error;
pub mod health;
pub mod redis;
pub mod storage;
pub mod telemetry;

pub use config::{
    AppConfig, DatabaseConfig, LogFormat, RedisConfig, SecuritySecretsConfig, ServerConfig,
    StorageConfig, TelemetryConfig,
};
pub use db::{begin_financial_tx, create_pg_pool, create_pg_pool_lazy, ping_postgres};
pub use error::InfraError;
pub use health::InfraHealthChecker;
pub use redis::{create_redis_pool, ping_redis};
pub use storage::ObjectStorageClient;
pub use telemetry::{TelemetryGuard, init_prometheus_metrics, init_telemetry};
