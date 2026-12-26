//! Distinct strongly-typed identifier newtypes (Poka-Yoke Contact Control).
//!
//! WHY: Wrapping raw `Uuid` values in distinct domain types makes accidentally swapping
//! `user_id` with `wallet_id` or `maker_admin_id` with `target_id` a compile-time error.

use crate::error::DomainError;
use serde::{Deserialize, Serialize};
use std::fmt;
use uuid::Uuid;

macro_rules! define_uuid_id {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(Uuid);

        impl $name {
            /// Generates a time-ordered UUIDv7 identifier for B-tree and partition-friendly indexing.
            #[must_use]
            pub fn new_v7() -> Self {
                Self(Uuid::now_v7())
            }

            #[must_use]
            pub const fn from_uuid(id: Uuid) -> Self {
                Self(id)
            }

            #[must_use]
            pub const fn as_uuid(&self) -> Uuid {
                self.0
            }

            #[must_use]
            pub const fn as_bytes(&self) -> &[u8; 16] {
                self.0.as_bytes()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(f)
            }
        }

        impl From<Uuid> for $name {
            fn from(value: Uuid) -> Self {
                Self(value)
            }
        }

        impl From<$name> for Uuid {
            fn from(value: $name) -> Self {
                value.0
            }
        }
    };
}

define_uuid_id!(
    /// Unique identifier for a retail user (`users.id`).
    UserId
);
define_uuid_id!(
    /// Unique identifier for a wallet or system clearing shard (`wallets.id`).
    WalletId
);
define_uuid_id!(
    /// Unique identifier for a financial transaction header (`transactions.id`).
    TransactionId
);
define_uuid_id!(
    /// Unique identifier for an append-only double-entry ledger line (`ledger_entries.id`).
    LedgerEntryId
);
define_uuid_id!(
    /// Unique identifier for a two-phase funds hold (`holds.id`).
    HoldId
);
define_uuid_id!(
    /// Unique identifier for a registered user device (`user_devices.id`).
    DeviceId
);
define_uuid_id!(
    /// Unique identifier for a backoffice admin user (`admin_users.id`).
    AdminUserId
);
define_uuid_id!(
    /// Unique identifier for a maker-checker governance approval request (`approval_requests.id`).
    ApprovalRequestId
);

/// Client-supplied idempotency key validated at domain boundaries (1..=128 printable ASCII chars).
///
/// WHY: Rejecting blank, whitespace-padded, or unbounded keys prevents cache/index abuse
/// and ensures consistent `(user_id, idempotency_key)` scoping (INV-07).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct IdempotencyKey(String);

impl IdempotencyKey {
    pub const MAX_LEN: usize = 128;

    pub fn try_new(raw: impl Into<String>) -> Result<Self, DomainError> {
        let value = raw.into();
        if value.is_empty() || value.len() > Self::MAX_LEN {
            return Err(DomainError::Validation(format!(
                "Idempotency-Key length must be between 1 and {} characters",
                Self::MAX_LEN
            )));
        }
        if !value.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(DomainError::Validation(
                "Idempotency-Key must contain only printable non-whitespace ASCII characters"
                    .to_owned(),
            ));
        }
        Ok(Self(value))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for IdempotencyKey {
    type Error = DomainError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::try_new(value)
    }
}

impl From<IdempotencyKey> for String {
    fn from(value: IdempotencyKey) -> Self {
        value.0
    }
}

impl fmt::Display for IdempotencyKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idempotency_key_validates_bounds_and_ascii() {
        assert!(IdempotencyKey::try_new("").is_err());
        assert!(IdempotencyKey::try_new("has space").is_err());
        assert!(IdempotencyKey::try_new("a".repeat(129)).is_err());
        assert!(IdempotencyKey::try_new("tx-2026-01-valid_key.01").is_ok());
        assert!(IdempotencyKey::try_new("a".repeat(128)).is_ok());
    }
}
