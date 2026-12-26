//! Application use-case and orchestration layer for Aurelia Pay.
//!
//! Strictly depends **only** on `domain` so business orchestration and double-entry
//! validation rules remain completely independent of HTTP, SQL, Redis, or S3.

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented
)]

pub mod app_config;
pub mod health;
pub mod ledger;

pub use app_config::{
    AppConfigSnapshot, AppConfigUseCase, FeatureFlags, MaintenanceState, MinAppVersions,
};
pub use health::ReadinessUseCase;
pub use ledger::{
    BalancedLedgerPosting, ClearingAccountKind, PlannedLedgerLeg, select_clearing_shard,
};
