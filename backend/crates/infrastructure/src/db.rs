//! PostgreSQL SQLx pool construction with strict safety timeouts (INV-06).
//!
//! WHY: Every session opened by `create_pg_pool` / `create_pg_pool_lazy` sets default
//! `lock_timeout`, `statement_timeout`, and `idle_in_transaction_session_timeout` at the
//! PostgreSQL connection layer, and `begin_financial_tx` explicitly re-asserts `SET LOCAL`
//! inside every financial transaction so lock contention fails fast instead of exhausting pools.

use crate::config::DatabaseConfig;
use crate::error::InfraError;
use secrecy::ExposeSecret;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{PgPool, Postgres, Transaction};
use std::str::FromStr;
use std::time::Duration;

/// Maximum timeout accepted by PostgreSQL millisecond GUCs (`lock_timeout`, `statement_timeout`,
/// `idle_in_transaction_session_timeout` are signed 32-bit integer milliseconds in PostgreSQL).
pub const MAX_PG_TIMEOUT_MS: u64 = i32::MAX as u64;

/// Validates that a PostgreSQL millisecond timeout is strictly bounded to `1..=i32::MAX`.
///
/// WHY (INV-06): Setting `0` disables PostgreSQL timeouts completely (infinite waits), while
/// values above `i32::MAX` (`2_147_483_647ms`) fail at runtime with SQLSTATE `22023`.
pub fn validate_pg_timeout_ms(param_name: &'static str, timeout_ms: u64) -> Result<(), InfraError> {
    if timeout_ms == 0 || timeout_ms > MAX_PG_TIMEOUT_MS {
        return Err(InfraError::Config(format!(
            "{param_name} must be between 1 and {MAX_PG_TIMEOUT_MS} ms (INV-06), got {timeout_ms}"
        )));
    }
    Ok(())
}

fn build_connect_options(cfg: &DatabaseConfig) -> Result<PgConnectOptions, InfraError> {
    validate_pg_timeout_ms("lock_timeout_ms", cfg.lock_timeout_ms)?;
    validate_pg_timeout_ms("statement_timeout_ms", cfg.statement_timeout_ms)?;
    validate_pg_timeout_ms("idle_in_tx_timeout_ms", cfg.idle_in_tx_timeout_ms)?;

    let base = PgConnectOptions::from_str(cfg.url.expose_secret())
        .map_err(|_| InfraError::Config("invalid DATABASE_URL format".to_owned()))?;

    let lock_timeout = format!("{}ms", cfg.lock_timeout_ms);
    let statement_timeout = format!("{}ms", cfg.statement_timeout_ms);
    let idle_in_tx_timeout = format!("{}ms", cfg.idle_in_tx_timeout_ms);

    Ok(base.options([
        ("lock_timeout", lock_timeout.as_str()),
        ("statement_timeout", statement_timeout.as_str()),
        (
            "idle_in_transaction_session_timeout",
            idle_in_tx_timeout.as_str(),
        ),
    ]))
}

fn build_pool_options(cfg: &DatabaseConfig) -> PgPoolOptions {
    PgPoolOptions::new()
        .max_connections(cfg.max_connections)
        .min_connections(cfg.min_connections)
        .acquire_timeout(Duration::from_secs(cfg.acquire_timeout_secs))
        .idle_timeout(Some(Duration::from_secs(300)))
        .max_lifetime(Some(Duration::from_secs(1800)))
}

/// Creates a PostgreSQL connection pool and eagerly verifies initial connectivity.
pub async fn create_pg_pool(cfg: &DatabaseConfig) -> Result<PgPool, InfraError> {
    let connect_opts = build_connect_options(cfg)?;
    build_pool_options(cfg)
        .connect_with(connect_opts)
        .await
        .map_err(|e| InfraError::Database(format!("failed to connect to PostgreSQL: {e}")))
}

/// Creates a lazy PostgreSQL connection pool suitable for resilient boot + `/ready` probes.
pub fn create_pg_pool_lazy(cfg: &DatabaseConfig) -> Result<PgPool, InfraError> {
    let connect_opts = build_connect_options(cfg)?;
    Ok(build_pool_options(cfg).connect_lazy_with(connect_opts))
}

/// Begins a financial PostgreSQL transaction with explicit `SET LOCAL` lock & statement timeouts (INV-06).
///
/// WHY: Even if a connection was reused through a pooler or modified previously, `SET LOCAL`
/// guarantees bounded lock wait (`3s` default) and statement execution (`10s` default) scoped
/// strictly to this ACID transaction.
pub async fn begin_financial_tx(
    pool: &PgPool,
    lock_timeout_ms: u64,
    statement_timeout_ms: u64,
) -> Result<Transaction<'_, Postgres>, InfraError> {
    // WHY (INV-06): In PostgreSQL, 0 disables the timeout (infinite wait) and > i32::MAX ms
    // fails with SQLSTATE 22023. Reject invalid bounds fail-closed before opening a TX.
    validate_pg_timeout_ms("lock_timeout_ms", lock_timeout_ms)?;
    validate_pg_timeout_ms("statement_timeout_ms", statement_timeout_ms)?;

    let mut tx = pool
        .begin()
        .await
        .map_err(|e| InfraError::Database(format!("failed to begin transaction: {e}")))?;

    // Use PostgreSQL's parameterized `set_config(..., is_local => true)` which is transaction-local
    // (identical semantics to `SET LOCAL`) without any SQL string interpolation.
    let lock_val = format!("{lock_timeout_ms}ms");
    let stmt_val = format!("{statement_timeout_ms}ms");

    sqlx::query("SELECT set_config('lock_timeout', $1, true)")
        .bind(lock_val)
        .execute(&mut *tx)
        .await
        .map_err(|e| InfraError::Database(format!("failed to set lock_timeout: {e}")))?;

    sqlx::query("SELECT set_config('statement_timeout', $1, true)")
        .bind(stmt_val)
        .execute(&mut *tx)
        .await
        .map_err(|e| InfraError::Database(format!("failed to set statement_timeout: {e}")))?;

    Ok(tx)
}

/// Executes a lightweight liveness/readiness query against PostgreSQL.
pub async fn ping_postgres(pool: &PgPool) -> Result<(), InfraError> {
    let one: (i32,) = sqlx::query_as("SELECT 1")
        .fetch_one(pool)
        .await
        .map_err(|e| InfraError::Database(format!("PostgreSQL ping failed: {e}")))?;

    if one.0 != 1 {
        return Err(InfraError::Database(
            "unexpected PostgreSQL ping result".to_owned(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use secrecy::SecretString;

    fn sample_db_config(lock_ms: u64, stmt_ms: u64, idle_ms: u64) -> DatabaseConfig {
        DatabaseConfig {
            url: SecretString::from("postgres://app_rw:pw@127.0.0.1:5432/aurelia_wallet"),
            migrator_url: None,
            max_connections: 4,
            min_connections: 1,
            acquire_timeout_secs: 5,
            lock_timeout_ms: lock_ms,
            statement_timeout_ms: stmt_ms,
            idle_in_tx_timeout_ms: idle_ms,
        }
    }

    #[tokio::test]
    async fn create_pg_pool_lazy_rejects_zero_and_out_of_range_pg_timeouts() {
        let too_large = MAX_PG_TIMEOUT_MS + 1;
        for (lock_ms, stmt_ms, idle_ms) in [
            (0, 10_000, 30_000),
            (3_000, 0, 30_000),
            (3_000, 10_000, 0),
            (too_large, 10_000, 30_000),
            (3_000, too_large, 30_000),
            (3_000, 10_000, too_large),
        ] {
            let cfg = sample_db_config(lock_ms, stmt_ms, idle_ms);
            assert!(
                create_pg_pool_lazy(&cfg).is_err(),
                "expected invalid timeouts ({lock_ms}, {stmt_ms}, {idle_ms}) to be rejected"
            );
        }

        let valid = sample_db_config(3_000, 10_000, MAX_PG_TIMEOUT_MS);
        assert!(create_pg_pool_lazy(&valid).is_ok());
    }
}
