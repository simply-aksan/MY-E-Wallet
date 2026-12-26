//! Pure domain repository and infrastructure port traits.
//!
//! Concrete adapters live in `crates/infrastructure`; use-cases in `crates/application`
//! depend exclusively on these traits so business rules remain testable without I/O.

use crate::entities::{
    AccountClass, AuditLogEntry, KycTier, KycTierCode, LedgerEntry, OutboxEvent,
    SystemHealthReport, Wallet,
};
use crate::error::DomainError;
use crate::ids::{TransactionId, UserId, WalletId};
use crate::money::{Currency, ShardKey};
use async_trait::async_trait;

/// Port for verifying live connectivity to critical runtime dependencies (PostgreSQL, Redis, MinIO).
#[async_trait]
pub trait HealthCheckPort: Send + Sync {
    async fn check_readiness(&self) -> SystemHealthReport;
}

/// Repository port for querying user wallets and sharded clearing accounts.
#[async_trait]
pub trait WalletRepository: Send + Sync {
    async fn find_by_id(&self, wallet_id: WalletId) -> Result<Option<Wallet>, DomainError>;

    async fn find_user_wallets(&self, user_id: UserId) -> Result<Vec<Wallet>, DomainError>;

    async fn find_system_shard(
        &self,
        account_class: AccountClass,
        currency: Currency,
        shard_key: ShardKey,
    ) -> Result<Option<Wallet>, DomainError>;
}

/// Repository port for reading KYC tier limits.
#[async_trait]
pub trait KycTierRepository: Send + Sync {
    async fn find_by_code(&self, tier_code: KycTierCode) -> Result<Option<KycTier>, DomainError>;
    async fn list_all(&self) -> Result<Vec<KycTier>, DomainError>;
}

/// Repository port for read-only inspection of immutable ledger entries.
#[async_trait]
pub trait LedgerRepository: Send + Sync {
    async fn find_by_transaction(
        &self,
        transaction_id: TransactionId,
    ) -> Result<Vec<LedgerEntry>, DomainError>;
}

/// Repository port for append-only tamper-evident audit logs.
#[async_trait]
pub trait AuditLogRepository: Send + Sync {
    async fn latest_entry(&self) -> Result<Option<AuditLogEntry>, DomainError>;
}

/// Repository port for transactional outbox inspection.
#[async_trait]
pub trait OutboxRepository: Send + Sync {
    async fn list_pending(&self, limit: i64) -> Result<Vec<OutboxEvent>, DomainError>;
}
