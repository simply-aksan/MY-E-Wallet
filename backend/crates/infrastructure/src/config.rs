//! Strongly-typed, fail-fast application configuration with `secrecy::SecretString`.
//!
//! WHY (INV-10 CRYPTO_AND_SECRET_HYGIENE + Poka-Yoke Fixed-Value Control):
//! 1. Every credential, DSN, pepper, and cryptographic key is wrapped in `secrecy::SecretString`
//!    so `Debug` formatting always prints `[REDACTED]` and never leaks secrets into structured logs.
//! 2. All environment variables are parsed and validated together at boot so misconfigurations
//!    (including zero timeouts, zero pool/semaphore capacities, missing secrets, or `.env.example`
//!    `CHANGE_ME` placeholders outside local development) fail immediately at startup.

use crate::error::InfraError;
use application::{AppConfigSnapshot, FeatureFlags, MaintenanceState, MinAppVersions};
use domain::Currency;
use secrecy::{ExposeSecret, SecretString};
use std::env;
use std::fmt;
use std::net::SocketAddr;
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogFormat {
    Json,
    Pretty,
}

impl FromStr for LogFormat {
    type Err = InfraError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_lowercase().as_str() {
            "json" => Ok(Self::Json),
            "pretty" => Ok(Self::Pretty),
            other => Err(InfraError::Config(format!(
                "invalid LOG_FORMAT '{other}'; expected 'json' or 'pretty'"
            ))),
        }
    }
}

#[derive(Clone)]
pub struct DatabaseConfig {
    pub url: SecretString,
    pub migrator_url: Option<SecretString>,
    pub max_connections: u32,
    pub min_connections: u32,
    pub acquire_timeout_secs: u64,
    pub lock_timeout_ms: u64,
    pub statement_timeout_ms: u64,
    pub idle_in_tx_timeout_ms: u64,
}

impl fmt::Debug for DatabaseConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DatabaseConfig")
            .field("url", &"[REDACTED]")
            .field(
                "migrator_url",
                &self.migrator_url.as_ref().map(|_| "[REDACTED]"),
            )
            .field("max_connections", &self.max_connections)
            .field("min_connections", &self.min_connections)
            .field("acquire_timeout_secs", &self.acquire_timeout_secs)
            .field("lock_timeout_ms", &self.lock_timeout_ms)
            .field("statement_timeout_ms", &self.statement_timeout_ms)
            .field("idle_in_tx_timeout_ms", &self.idle_in_tx_timeout_ms)
            .finish()
    }
}

#[derive(Clone)]
pub struct RedisConfig {
    pub url: SecretString,
    pub pool_max_size: usize,
}

impl fmt::Debug for RedisConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RedisConfig")
            .field("url", &"[REDACTED]")
            .field("pool_max_size", &self.pool_max_size)
            .finish()
    }
}

#[derive(Clone)]
pub struct StorageConfig {
    pub endpoint: String,
    pub region: String,
    pub bucket_kyc: String,
    pub access_key: SecretString,
    pub secret_key: SecretString,
    pub force_path_style: bool,
}

impl fmt::Debug for StorageConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StorageConfig")
            .field("endpoint", &self.endpoint)
            .field("region", &self.region)
            .field("bucket_kyc", &self.bucket_kyc)
            .field("access_key", &"[REDACTED]")
            .field("secret_key", &"[REDACTED]")
            .field("force_path_style", &self.force_path_style)
            .finish()
    }
}

#[derive(Clone)]
pub struct SecuritySecretsConfig {
    pub paseto_symmetric_key: SecretString,
    pub password_pepper: SecretString,
    pub pin_pepper: SecretString,
    pub pii_master_key_v1: SecretString,
    pub webhook_secret: SecretString,
    pub qr_hmac_secret: SecretString,
    pub argon2_max_concurrent_hashes: usize,
    pub trusted_proxy_cidrs: Vec<String>,
}

impl fmt::Debug for SecuritySecretsConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SecuritySecretsConfig")
            .field("paseto_symmetric_key", &"[REDACTED]")
            .field("password_pepper", &"[REDACTED]")
            .field("pin_pepper", &"[REDACTED]")
            .field("pii_master_key_v1", &"[REDACTED]")
            .field("webhook_secret", &"[REDACTED]")
            .field("qr_hmac_secret", &"[REDACTED]")
            .field(
                "argon2_max_concurrent_hashes",
                &self.argon2_max_concurrent_hashes,
            )
            .field("trusted_proxy_cidrs", &self.trusted_proxy_cidrs)
            .finish()
    }
}

#[derive(Debug, Clone)]
pub struct TelemetryConfig {
    pub service_name: String,
    pub log_format: LogFormat,
    pub otlp_endpoint: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub app_env: String,
    pub api_bind_addr: String,
    pub mock_gateway_bind_addr: String,
}

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub server: ServerConfig,
    pub database: DatabaseConfig,
    pub redis: RedisConfig,
    pub storage: StorageConfig,
    pub security: SecuritySecretsConfig,
    pub telemetry: TelemetryConfig,
    pub app_metadata: AppConfigSnapshot,
}

impl AppConfig {
    /// Loads and validates full configuration from process environment (with optional `.env` file).
    pub fn from_env() -> Result<Self, InfraError> {
        // Ignore missing `.env` in production containers where env vars are injected directly.
        let _ = dotenvy::dotenv();
        Self::from_lookup(|key| env::var(key).ok())
    }

    /// Pure configuration loader accepting an environment lookup closure for deterministic testing.
    pub fn from_lookup<F>(lookup: F) -> Result<Self, InfraError>
    where
        F: Fn(&str) -> Option<String>,
    {
        let app_env = lookup_string_or(&lookup, "APP_ENV", "development");
        // WHY (Fail-Closed Allowlist): Only explicit local/dev/test environments may fall back
        // to development defaults. Staging, production, or any custom deployed environment MUST
        // supply real, non-placeholder secrets explicitly.
        let allow_dev_defaults = matches!(
            app_env.to_ascii_lowercase().as_str(),
            "development" | "local" | "test"
        );

        let db_max_connections = lookup_parse_or::<u32>(&lookup, "DB_MAX_CONNECTIONS", 20)?;
        let db_min_connections = lookup_parse_or::<u32>(&lookup, "DB_MIN_CONNECTIONS", 2)?;
        if db_max_connections == 0 || db_min_connections > db_max_connections {
            return Err(InfraError::Config(
                "DB_MAX_CONNECTIONS must be > 0 and >= DB_MIN_CONNECTIONS".to_owned(),
            ));
        }

        let acquire_timeout_secs = lookup_parse_or::<u64>(&lookup, "DB_ACQUIRE_TIMEOUT_SECS", 5)?;
        let lock_timeout_ms = lookup_parse_or::<u64>(&lookup, "DB_LOCK_TIMEOUT_MS", 3_000)?;
        let statement_timeout_ms =
            lookup_parse_or::<u64>(&lookup, "DB_STATEMENT_TIMEOUT_MS", 10_000)?;
        let idle_in_tx_timeout_ms =
            lookup_parse_or::<u64>(&lookup, "DB_IDLE_IN_TX_TIMEOUT_MS", 30_000)?;
        if acquire_timeout_secs == 0 {
            return Err(InfraError::Config(
                "DB_ACQUIRE_TIMEOUT_SECS must be > 0 (INV-06)".to_owned(),
            ));
        }
        crate::db::validate_pg_timeout_ms("DB_LOCK_TIMEOUT_MS", lock_timeout_ms)?;
        crate::db::validate_pg_timeout_ms("DB_STATEMENT_TIMEOUT_MS", statement_timeout_ms)?;
        crate::db::validate_pg_timeout_ms("DB_IDLE_IN_TX_TIMEOUT_MS", idle_in_tx_timeout_ms)?;

        let database = DatabaseConfig {
            url: lookup_secret_required(
                &lookup,
                "DATABASE_URL",
                "postgres://app_rw:app_rw_local_dev_password@127.0.0.1:5432/aurelia_wallet",
                &app_env,
                allow_dev_defaults,
            )?,
            migrator_url: lookup_secret_opt(&lookup, "DATABASE_MIGRATOR_URL"),
            max_connections: db_max_connections,
            min_connections: db_min_connections,
            acquire_timeout_secs,
            lock_timeout_ms,
            statement_timeout_ms,
            idle_in_tx_timeout_ms,
        };

        let redis_pool_max_size = lookup_parse_or::<usize>(&lookup, "REDIS_POOL_MAX_SIZE", 32)?;
        if redis_pool_max_size == 0 {
            return Err(InfraError::Config(
                "REDIS_POOL_MAX_SIZE must be > 0".to_owned(),
            ));
        }
        let redis = RedisConfig {
            url: lookup_secret_required(
                &lookup,
                "REDIS_URL",
                "redis://127.0.0.1:6379/0",
                &app_env,
                allow_dev_defaults,
            )?,
            pool_max_size: redis_pool_max_size,
        };

        let storage = StorageConfig {
            endpoint: lookup_string_required_non_dev(
                &lookup,
                "S3_ENDPOINT",
                "http://127.0.0.1:9000",
                &app_env,
                allow_dev_defaults,
            )?,
            region: lookup_string_or(&lookup, "S3_REGION", "us-east-1"),
            bucket_kyc: lookup_string_required_non_dev(
                &lookup,
                "S3_BUCKET_KYC",
                "kyc-vault",
                &app_env,
                allow_dev_defaults,
            )?,
            access_key: lookup_secret_required(
                &lookup,
                "S3_ACCESS_KEY",
                "CHANGE_ME_MINIO_ROOT_USER",
                &app_env,
                allow_dev_defaults,
            )?,
            secret_key: lookup_secret_required(
                &lookup,
                "S3_SECRET_KEY",
                "CHANGE_ME_MINIO_ROOT_PASSWORD",
                &app_env,
                allow_dev_defaults,
            )?,
            force_path_style: lookup_bool_or(&lookup, "S3_FORCE_PATH_STYLE", true)?,
        };

        let argon2_max_concurrent_hashes =
            lookup_parse_or::<usize>(&lookup, "ARGON2_MAX_CONCURRENT_HASHES", 8)?;
        if argon2_max_concurrent_hashes == 0 {
            return Err(InfraError::Config(
                "ARGON2_MAX_CONCURRENT_HASHES must be > 0 (INV-10)".to_owned(),
            ));
        }

        let security = SecuritySecretsConfig {
            paseto_symmetric_key: lookup_secret_required(
                &lookup,
                "PASETO_SYMMETRIC_KEY",
                "dev-only-paseto-key-do-not-use-in-production",
                &app_env,
                allow_dev_defaults,
            )?,
            password_pepper: lookup_secret_required(
                &lookup,
                "PASSWORD_PEPPER",
                "dev-only-password-pepper-do-not-use-in-production",
                &app_env,
                allow_dev_defaults,
            )?,
            pin_pepper: lookup_secret_required(
                &lookup,
                "PIN_PEPPER",
                "dev-only-pin-pepper-do-not-use-in-production",
                &app_env,
                allow_dev_defaults,
            )?,
            pii_master_key_v1: lookup_secret_required(
                &lookup,
                "PII_MASTER_KEY_V1",
                "dev-only-pii-master-key-do-not-use-in-production",
                &app_env,
                allow_dev_defaults,
            )?,
            webhook_secret: lookup_secret_required(
                &lookup,
                "WEBHOOK_SECRET",
                "dev-only-webhook-secret-do-not-use-in-production",
                &app_env,
                allow_dev_defaults,
            )?,
            qr_hmac_secret: lookup_secret_required(
                &lookup,
                "QR_HMAC_SECRET",
                "dev-only-qr-hmac-secret-do-not-use-in-production",
                &app_env,
                allow_dev_defaults,
            )?,
            argon2_max_concurrent_hashes,
            trusted_proxy_cidrs: lookup_string_or(
                &lookup,
                "TRUSTED_PROXY_CIDRS",
                "127.0.0.1/32,10.0.0.0/8,172.16.0.0/12,192.168.0.0/16",
            )
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .collect(),
        };

        let otlp_endpoint = lookup("OTEL_EXPORTER_OTLP_ENDPOINT")
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty());

        let telemetry = TelemetryConfig {
            service_name: lookup_string_or(&lookup, "OTEL_SERVICE_NAME", "aurelia-api"),
            log_format: LogFormat::from_str(&lookup_string_or(&lookup, "LOG_FORMAT", "json"))?,
            otlp_endpoint,
        };

        let api_bind_addr = lookup_string_or(&lookup, "API_BIND_ADDR", "0.0.0.0:8080");
        let mock_gateway_bind_addr =
            lookup_string_or(&lookup, "MOCK_GATEWAY_BIND_ADDR", "0.0.0.0:8081");
        validate_socket_addr("API_BIND_ADDR", &api_bind_addr)?;
        validate_socket_addr("MOCK_GATEWAY_BIND_ADDR", &mock_gateway_bind_addr)?;

        let server = ServerConfig {
            app_env,
            api_bind_addr,
            mock_gateway_bind_addr,
        };

        let maintenance_message = lookup("APP_MAINTENANCE_MESSAGE")
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty());

        let app_metadata = AppConfigSnapshot {
            min_versions: MinAppVersions {
                ios: lookup_string_or(&lookup, "APP_MIN_VERSION_IOS", "1.0.0"),
                android: lookup_string_or(&lookup, "APP_MIN_VERSION_ANDROID", "1.0.0"),
                web: lookup_string_or(&lookup, "APP_MIN_VERSION_WEB", "1.0.0"),
            },
            maintenance: MaintenanceState {
                enabled: lookup_bool_or(&lookup, "APP_MAINTENANCE_MODE", false)?,
                message: maintenance_message,
            },
            feature_flags: FeatureFlags {
                virtual_cards: lookup_bool_or(&lookup, "FEATURE_VIRTUAL_CARDS", true)?,
                split_bills: lookup_bool_or(&lookup, "FEATURE_SPLIT_BILLS", true)?,
                scheduled_transfers: lookup_bool_or(&lookup, "FEATURE_SCHEDULED_TRANSFERS", true)?,
                qr_pay: lookup_bool_or(&lookup, "FEATURE_QR_PAY", true)?,
            },
            supported_currencies: vec![Currency::Idr],
        };

        Ok(Self {
            server,
            database,
            redis,
            storage,
            security,
            telemetry,
            app_metadata,
        })
    }
}

fn validate_socket_addr(key: &str, value: &str) -> Result<(), InfraError> {
    value
        .parse::<SocketAddr>()
        .map(|_| ())
        .map_err(|_| InfraError::Config(format!("invalid socket address for {key}: '{value}'")))
}

fn contains_placeholder_secret(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    lower.contains("change_me")
        || lower.contains("dev-only-")
        || lower.contains("app_rw_local_dev_password")
}

fn lookup_string_or<F>(lookup: &F, key: &str, default: &str) -> String
where
    F: Fn(&str) -> Option<String>,
{
    lookup(key)
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| default.to_owned())
}

fn lookup_string_required_non_dev<F>(
    lookup: &F,
    key: &str,
    dev_default: &str,
    app_env: &str,
    allow_dev_defaults: bool,
) -> Result<String, InfraError>
where
    F: Fn(&str) -> Option<String>,
{
    if let Some(val) = lookup(key)
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
    {
        return Ok(val);
    }
    if !allow_dev_defaults {
        return Err(InfraError::Config(format!(
            "missing required environment variable '{key}' for APP_ENV='{app_env}'"
        )));
    }
    Ok(dev_default.to_owned())
}

fn lookup_secret_opt<F>(lookup: &F, key: &str) -> Option<SecretString>
where
    F: Fn(&str) -> Option<String>,
{
    lookup(key)
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
        .map(SecretString::from)
}

fn lookup_secret_required<F>(
    lookup: &F,
    key: &str,
    dev_default: &str,
    app_env: &str,
    allow_dev_defaults: bool,
) -> Result<SecretString, InfraError>
where
    F: Fn(&str) -> Option<String>,
{
    if let Some(secret) = lookup_secret_opt(lookup, key) {
        if !allow_dev_defaults && contains_placeholder_secret(secret.expose_secret()) {
            return Err(InfraError::Config(format!(
                "refusing placeholder/development secret in '{key}' for APP_ENV='{app_env}'"
            )));
        }
        return Ok(secret);
    }
    if !allow_dev_defaults {
        return Err(InfraError::Config(format!(
            "missing required secret environment variable '{key}' for APP_ENV='{app_env}'"
        )));
    }
    Ok(SecretString::from(dev_default.to_owned()))
}

fn lookup_parse_or<T>(
    lookup: &impl Fn(&str) -> Option<String>,
    key: &str,
    default: T,
) -> Result<T, InfraError>
where
    T: FromStr,
    T::Err: fmt::Display,
{
    match lookup(key) {
        Some(raw) if !raw.trim().is_empty() => raw
            .trim()
            .parse::<T>()
            .map_err(|e| InfraError::Config(format!("invalid value for {key}: {e}"))),
        _ => Ok(default),
    }
}

fn lookup_bool_or(
    lookup: &impl Fn(&str) -> Option<String>,
    key: &str,
    default: bool,
) -> Result<bool, InfraError> {
    match lookup(key) {
        Some(raw) if !raw.trim().is_empty() => match raw.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" => Ok(true),
            "false" | "0" | "no" => Ok(false),
            other => Err(InfraError::Config(format!(
                "invalid boolean for {key}: '{other}'"
            ))),
        },
        _ => Ok(default),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn valid_prod_map() -> HashMap<&'static str, &'static str> {
        HashMap::from([
            ("APP_ENV", "production"),
            (
                "DATABASE_URL",
                "postgres://app_rw:ProdStrongPass_9921@db.internal:5432/aurelia",
            ),
            (
                "REDIS_URL",
                "redis://:ProdRedisPass_9921@redis.internal:6379/0",
            ),
            ("S3_ENDPOINT", "https://s3.internal.aurelia.pay"),
            ("S3_BUCKET_KYC", "prod-kyc-vault"),
            ("S3_ACCESS_KEY", "AKIA_PROD_ACCESS_KEY"),
            ("S3_SECRET_KEY", "ProdS3SecretKey_8842"),
            (
                "PASETO_SYMMETRIC_KEY",
                "a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90",
            ),
            (
                "PASSWORD_PEPPER",
                "f0e1d2c3b4a5968778695a4b3c2d1e0ff0e1d2c3b4a5968778695a4b3c2d1e0f",
            ),
            (
                "PIN_PEPPER",
                "11223344556677889900aabbccddeeff11223344556677889900aabbccddeeff",
            ),
            (
                "PII_MASTER_KEY_V1",
                "99887766554433221100ffeeddccbbaa99887766554433221100ffeeddccbbaa",
            ),
            (
                "WEBHOOK_SECRET",
                "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            ),
            (
                "QR_HMAC_SECRET",
                "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210",
            ),
        ])
    }

    fn load_from_map(map: &HashMap<&str, &str>) -> Result<AppConfig, InfraError> {
        AppConfig::from_lookup(|k| map.get(k).map(|v| (*v).to_owned()))
    }

    #[test]
    fn debug_formatting_redacts_all_secrets() -> Result<(), InfraError> {
        let mut map = valid_prod_map();
        let secret_marker = "SUPER_SECRET_SHOULD_NEVER_PRINT_999";
        map.insert("PASETO_SYMMETRIC_KEY", secret_marker);
        map.insert("PASSWORD_PEPPER", secret_marker);
        map.insert("PIN_PEPPER", secret_marker);
        map.insert("PII_MASTER_KEY_V1", secret_marker);
        map.insert("WEBHOOK_SECRET", secret_marker);
        map.insert("QR_HMAC_SECRET", secret_marker);
        map.insert("S3_ACCESS_KEY", secret_marker);
        map.insert("S3_SECRET_KEY", secret_marker);

        let cfg = load_from_map(&map)?;
        let rendered = format!("{cfg:?}");
        assert!(!rendered.contains(secret_marker));
        assert!(rendered.contains("[REDACTED]"));
        Ok(())
    }

    #[test]
    fn non_dev_environments_reject_missing_and_placeholder_secrets_without_leaking_values() {
        // Staging with no secrets MUST fail fast
        let staging_empty = HashMap::from([("APP_ENV", "staging")]);
        assert!(load_from_map(&staging_empty).is_err());

        // Production with CHANGE_ME placeholder MUST fail fast and NEVER leak the secret value
        let mut prod_placeholder = valid_prod_map();
        let sentinel = "CHANGE_ME_LEAK_CHECK_777";
        prod_placeholder.insert("PIN_PEPPER", sentinel);
        let err = load_from_map(&prod_placeholder).err();
        assert!(err.is_some());
        if let Some(e) = err {
            let msg = e.to_string();
            assert!(msg.contains("PIN_PEPPER"));
            assert!(!msg.contains(sentinel));
        }

        // Production with dev-only password in DATABASE_URL MUST fail fast
        let mut prod_dev_db = valid_prod_map();
        prod_dev_db.insert(
            "DATABASE_URL",
            "postgres://app_rw:app_rw_local_dev_password@db:5432/aurelia",
        );
        assert!(load_from_map(&prod_dev_db).is_err());

        // Complete valid production config succeeds
        assert!(load_from_map(&valid_prod_map()).is_ok());
    }

    #[test]
    fn zero_safety_limits_and_invalid_bind_addresses_are_rejected() {
        for (key, val) in [
            ("DB_LOCK_TIMEOUT_MS", "0"),
            ("DB_LOCK_TIMEOUT_MS", "2147483648"),
            ("DB_STATEMENT_TIMEOUT_MS", "0"),
            ("DB_STATEMENT_TIMEOUT_MS", "2147483648"),
            ("DB_IDLE_IN_TX_TIMEOUT_MS", "0"),
            ("DB_IDLE_IN_TX_TIMEOUT_MS", "2147483648"),
            ("DB_ACQUIRE_TIMEOUT_SECS", "0"),
            ("DB_MAX_CONNECTIONS", "0"),
            ("REDIS_POOL_MAX_SIZE", "0"),
            ("ARGON2_MAX_CONCURRENT_HASHES", "0"),
            ("API_BIND_ADDR", "not-a-socket-addr"),
            ("MOCK_GATEWAY_BIND_ADDR", "999.999.999.999:80"),
        ] {
            let map = HashMap::from([("APP_ENV", "development"), (key, val)]);
            assert!(
                load_from_map(&map).is_err(),
                "expected {key}={val} to be rejected"
            );
        }

        // Exact PostgreSQL i32::MAX millisecond upper bound is accepted.
        let max_valid = HashMap::from([
            ("APP_ENV", "development"),
            ("DB_LOCK_TIMEOUT_MS", "2147483647"),
            ("DB_STATEMENT_TIMEOUT_MS", "2147483647"),
            ("DB_IDLE_IN_TX_TIMEOUT_MS", "2147483647"),
        ]);
        assert!(load_from_map(&max_valid).is_ok());
    }
}
