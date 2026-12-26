//! Redis connection pool (`deadpool-redis`) and live connectivity probe.

use crate::config::RedisConfig;
use crate::error::InfraError;
use deadpool_redis::{Config as DeadpoolRedisConfig, Pool, Runtime, redis};
use secrecy::ExposeSecret;

/// Builds a bounded `deadpool-redis` connection pool for rate limiting, token revocation, and Pub/Sub.
pub fn create_redis_pool(cfg: &RedisConfig) -> Result<Pool, InfraError> {
    let mut deadpool_cfg = DeadpoolRedisConfig::from_url(cfg.url.expose_secret());
    deadpool_cfg.pool = Some(deadpool_redis::PoolConfig::new(cfg.pool_max_size));

    deadpool_cfg
        .create_pool(Some(Runtime::Tokio1))
        .map_err(|_| InfraError::Config("invalid REDIS_URL or pool configuration".to_owned()))
}

/// Verifies live Redis connectivity via `PING` and asserts `"PONG"`.
pub async fn ping_redis(pool: &Pool) -> Result<(), InfraError> {
    let mut conn = pool
        .get()
        .await
        .map_err(|e| InfraError::Redis(format!("failed to acquire Redis connection: {e}")))?;

    let reply: String = redis::cmd("PING")
        .query_async(&mut conn)
        .await
        .map_err(|e| InfraError::Redis(format!("Redis PING failed: {e}")))?;

    if !reply.eq_ignore_ascii_case("PONG") {
        return Err(InfraError::Redis(format!(
            "unexpected Redis PING response: {reply}"
        )));
    }
    Ok(())
}
