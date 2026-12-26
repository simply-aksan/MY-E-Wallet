//! Pure domain model for Aurelia Pay.
//!
//! This crate intentionally has **zero** dependencies on HTTP (`axum`), database (`sqlx`),
//! cache (`redis`), or object storage frameworks so financial invariants remain pure,
//! deterministic, and verifiable in complete isolation.

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::float_arithmetic
)]

pub mod entities;
pub mod error;
pub mod ids;
pub mod money;
pub mod repositories;

pub use entities::{
    AccountClass, AccountStatus, AdminRole, ApprovalActionType, ApprovalStatus, AuditLogEntry,
    DependencyCheck, DependencyHealth, Hold, HoldStatus, HoldType, KycTier, KycTierCode,
    LedgerDirection, LedgerEntry, OrderedWalletPair, OutboxEvent, RiskAction, RiskSeverity,
    SystemHealthReport, Transaction, TransactionStatus, TransactionType, Wallet, WalletStatus,
};
pub use error::DomainError;
pub use ids::{
    AdminUserId, ApprovalRequestId, DeviceId, HoldId, IdempotencyKey, LedgerEntryId, TransactionId,
    UserId, WalletId,
};
pub use money::{
    Currency, MinorUnits, Money, NonNegativeAmount, PositiveAmount, PositiveMoney, ShardKey,
};
pub use repositories::{
    AuditLogRepository, HealthCheckPort, KycTierRepository, LedgerRepository, OutboxRepository,
    WalletRepository,
};
