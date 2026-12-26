//! Exact integer monetary primitives and deterministic clearing shard selection.
//!
//! WHY (INV-01 NO_FLOATS): IEEE-754 floating-point types (`f32`/`f64`) cannot represent base-10
//! fractional currency amounts exactly and accumulate silent rounding drift across transfers.
//! All monetary values in Aurelia Pay are stored as signed 64-bit integer minor units (`BIGINT`
//! in PostgreSQL) and manipulated exclusively through overflow-checked integer arithmetic.

use crate::error::DomainError;
use crate::ids::UserId;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// Supported ISO-4217 3-letter currencies matching PostgreSQL `CHAR(3)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Currency {
    #[serde(rename = "IDR")]
    Idr,
    #[serde(rename = "USD")]
    Usd,
    #[serde(rename = "SGD")]
    Sgd,
    #[serde(rename = "EUR")]
    Eur,
}

impl Currency {
    pub const IDR: Self = Self::Idr;

    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Idr => "IDR",
            Self::Usd => "USD",
            Self::Sgd => "SGD",
            Self::Eur => "EUR",
        }
    }
}

impl fmt::Display for Currency {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Currency {
    type Err = DomainError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim() {
            "IDR" => Ok(Self::Idr),
            "USD" => Ok(Self::Usd),
            "SGD" => Ok(Self::Sgd),
            "EUR" => Ok(Self::Eur),
            other => Err(DomainError::UnsupportedCurrency(other.to_owned())),
        }
    }
}

impl TryFrom<&str> for Currency {
    type Error = DomainError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        Self::from_str(value)
    }
}

/// Signed monetary quantity in smallest integer minor units (`BIGINT` in PostgreSQL).
///
/// WHY: Signed `i64` allows representing both wallet balances (including contra/negative
/// `SYSTEM_*` clearing accounts) and signed double-entry net deltas (`CREDIT - DEBIT`).
/// Every arithmetic operation uses `checked_add` / `checked_sub` / `checked_neg` so
/// integer wraparound or overflow panics are impossible in release builds.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(transparent)]
pub struct MinorUnits(i64);

impl MinorUnits {
    pub const ZERO: Self = Self(0);

    #[must_use]
    pub const fn new(minor: i64) -> Self {
        Self(minor)
    }

    #[must_use]
    pub const fn as_i64(self) -> i64 {
        self.0
    }

    #[must_use]
    pub const fn is_zero(self) -> bool {
        self.0 == 0
    }

    #[must_use]
    pub const fn is_positive(self) -> bool {
        self.0 > 0
    }

    #[must_use]
    pub const fn is_negative(self) -> bool {
        self.0 < 0
    }

    /// Checked addition preventing silent wraparound or panic on `i64` overflow.
    ///
    /// WHY: Unchecked `+` wraps silently in release mode, which could turn a large balance
    /// into a negative balance (or vice versa) during ledger aggregation.
    pub const fn checked_add(self, rhs: Self) -> Result<Self, DomainError> {
        match self.0.checked_add(rhs.0) {
            Some(sum) => Ok(Self(sum)),
            None => Err(DomainError::ArithmeticOverflow),
        }
    }

    /// Checked subtraction preventing silent wraparound or panic on `i64` underflow.
    ///
    /// WHY: Guarantees balance deductions and zero-sum net computations fail closed on
    /// numeric overflow instead of producing corrupted balances.
    pub const fn checked_sub(self, rhs: Self) -> Result<Self, DomainError> {
        match self.0.checked_sub(rhs.0) {
            Some(diff) => Ok(Self(diff)),
            None => Err(DomainError::ArithmeticOverflow),
        }
    }

    /// Checked negation protecting against `i64::MIN.neg()` overflow.
    pub const fn checked_neg(self) -> Result<Self, DomainError> {
        match self.0.checked_neg() {
            Some(neg) => Ok(Self(neg)),
            None => Err(DomainError::ArithmeticOverflow),
        }
    }

    /// Checked addition with a validated strictly positive amount.
    pub const fn checked_add_positive(self, rhs: PositiveAmount) -> Result<Self, DomainError> {
        self.checked_add(rhs.as_minor_units())
    }

    /// Checked subtraction with a validated strictly positive amount.
    pub const fn checked_sub_positive(self, rhs: PositiveAmount) -> Result<Self, DomainError> {
        self.checked_sub(rhs.as_minor_units())
    }
}

impl fmt::Display for MinorUnits {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// Strictly positive monetary amount (`amount_minor > 0`), enforced at construction time.
///
/// WHY (Poka-Yoke Contact Control): Transactions, holds, and ledger entry lines must ALWAYS
/// carry a strictly positive magnitude (`CHECK (amount_minor > 0)` in PostgreSQL). By keeping
/// the inner `i64` private and constructing only via `try_new`, zero or negative transfer
/// amounts cannot even be represented in application logic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "i64", into = "i64")]
pub struct PositiveAmount(i64);

impl PositiveAmount {
    /// Constructs a `PositiveAmount`, rejecting zero and negative integers.
    pub const fn try_new(minor: i64) -> Result<Self, DomainError> {
        if minor <= 0 {
            return Err(DomainError::NonPositiveAmount(minor));
        }
        Ok(Self(minor))
    }

    #[must_use]
    pub const fn as_i64(self) -> i64 {
        self.0
    }

    #[must_use]
    pub const fn as_minor_units(self) -> MinorUnits {
        MinorUnits(self.0)
    }

    /// Checked addition of two positive amounts; result is guaranteed strictly positive on success.
    pub const fn checked_add(self, rhs: Self) -> Result<Self, DomainError> {
        match self.0.checked_add(rhs.0) {
            Some(sum) => Ok(Self(sum)),
            None => Err(DomainError::ArithmeticOverflow),
        }
    }

    /// Checked addition with a non-negative amount (e.g., principal + fee).
    pub const fn checked_add_non_negative(
        self,
        rhs: NonNegativeAmount,
    ) -> Result<Self, DomainError> {
        match self.0.checked_add(rhs.as_i64()) {
            Some(sum) => Ok(Self(sum)),
            None => Err(DomainError::ArithmeticOverflow),
        }
    }
}

impl TryFrom<i64> for PositiveAmount {
    type Error = DomainError;

    fn try_from(value: i64) -> Result<Self, Self::Error> {
        Self::try_new(value)
    }
}

impl From<PositiveAmount> for i64 {
    fn from(value: PositiveAmount) -> Self {
        value.0
    }
}

impl fmt::Display for PositiveAmount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// Non-negative monetary amount (`>= 0`), used for fees (`fee_minor`) and user wallet caps.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
#[serde(try_from = "i64", into = "i64")]
pub struct NonNegativeAmount(i64);

impl NonNegativeAmount {
    pub const ZERO: Self = Self(0);

    pub const fn try_new(minor: i64) -> Result<Self, DomainError> {
        if minor < 0 {
            return Err(DomainError::NegativeAmount(minor));
        }
        Ok(Self(minor))
    }

    #[must_use]
    pub const fn as_i64(self) -> i64 {
        self.0
    }

    #[must_use]
    pub const fn as_minor_units(self) -> MinorUnits {
        MinorUnits(self.0)
    }

    #[must_use]
    pub const fn is_zero(self) -> bool {
        self.0 == 0
    }

    pub const fn into_positive(self) -> Result<PositiveAmount, DomainError> {
        PositiveAmount::try_new(self.0)
    }
}

impl TryFrom<i64> for NonNegativeAmount {
    type Error = DomainError;

    fn try_from(value: i64) -> Result<Self, Self::Error> {
        Self::try_new(value)
    }
}

impl From<NonNegativeAmount> for i64 {
    fn from(value: NonNegativeAmount) -> Self {
        value.0
    }
}

/// Currency-tagged signed monetary value preventing cross-currency arithmetic errors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Money {
    pub amount: MinorUnits,
    pub currency: Currency,
}

impl Money {
    #[must_use]
    pub const fn new(amount: MinorUnits, currency: Currency) -> Self {
        Self { amount, currency }
    }

    /// Checked addition that refuses to combine values of different currencies.
    pub fn checked_add(self, rhs: Self) -> Result<Self, DomainError> {
        if self.currency != rhs.currency {
            return Err(DomainError::CurrencyMismatch {
                expected: self.currency,
                actual: rhs.currency,
            });
        }
        Ok(Self {
            amount: self.amount.checked_add(rhs.amount)?,
            currency: self.currency,
        })
    }

    /// Checked subtraction that refuses to subtract values of different currencies.
    pub fn checked_sub(self, rhs: Self) -> Result<Self, DomainError> {
        if self.currency != rhs.currency {
            return Err(DomainError::CurrencyMismatch {
                expected: self.currency,
                actual: rhs.currency,
            });
        }
        Ok(Self {
            amount: self.amount.checked_sub(rhs.amount)?,
            currency: self.currency,
        })
    }
}

/// Currency-tagged strictly positive amount (`> 0`) for transaction and ledger line payloads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PositiveMoney {
    pub amount: PositiveAmount,
    pub currency: Currency,
}

impl PositiveMoney {
    #[must_use]
    pub const fn new(amount: PositiveAmount, currency: Currency) -> Self {
        Self { amount, currency }
    }
}

/// Deterministic clearing-account shard key strictly bounded to `0..16`.
///
/// WHY (INV-04 SHARDED_CLEARING_ONLY): Routing all users' deposits, withdrawals, fees, or card
/// settlements through a single `SYSTEM_*` wallet row creates a global lock bottleneck under
/// concurrent load. Hashing `user_id` with BLAKE3 modulo 16 deterministically spreads contention
/// across 16 pre-seeded clearing shards per account class while preserving exact user-to-shard affinity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "i16", into = "i16")]
pub struct ShardKey(i16);

impl ShardKey {
    pub const SHARD_COUNT: usize = 16;
    pub const SHARD_COUNT_I16: i16 = 16;

    pub const fn try_new(value: i16) -> Result<Self, DomainError> {
        if value < 0 || value >= Self::SHARD_COUNT_I16 {
            return Err(DomainError::InvalidShardKey(value));
        }
        Ok(Self(value))
    }

    /// Computes a deterministic shard key in `0..16` from `user_id` using BLAKE3.
    #[must_use]
    pub fn from_user_id(user_id: UserId) -> Self {
        let digest = blake3::hash(user_id.as_bytes());
        let bytes = digest.as_bytes();
        let prefix = u64::from_le_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
        ]);
        // Modulo 16 always fits in 0..=15 (lossless cast to i16).
        let shard = (prefix % (Self::SHARD_COUNT as u64)) as i16;
        Self(shard)
    }

    #[must_use]
    pub const fn as_i16(self) -> i16 {
        self.0
    }
}

impl TryFrom<i16> for ShardKey {
    type Error = DomainError;

    fn try_from(value: i16) -> Result<Self, Self::Error> {
        Self::try_new(value)
    }
}

impl From<ShardKey> for i16 {
    fn from(value: ShardKey) -> Self {
        value.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use uuid::Uuid;

    #[test]
    fn positive_amount_rejects_zero_and_negative() {
        assert_eq!(
            PositiveAmount::try_new(0),
            Err(DomainError::NonPositiveAmount(0))
        );
        assert_eq!(
            PositiveAmount::try_new(-1),
            Err(DomainError::NonPositiveAmount(-1))
        );
        assert_eq!(
            PositiveAmount::try_new(i64::MIN),
            Err(DomainError::NonPositiveAmount(i64::MIN))
        );
        assert!(PositiveAmount::try_new(1).is_ok());
        assert!(PositiveAmount::try_new(i64::MAX).is_ok());
    }

    #[test]
    fn minor_units_checked_arithmetic_handles_boundaries() {
        assert_eq!(
            MinorUnits::new(i64::MAX).checked_add(MinorUnits::new(1)),
            Err(DomainError::ArithmeticOverflow)
        );
        assert_eq!(
            MinorUnits::new(i64::MIN).checked_sub(MinorUnits::new(1)),
            Err(DomainError::ArithmeticOverflow)
        );
        assert_eq!(
            MinorUnits::new(i64::MIN).checked_neg(),
            Err(DomainError::ArithmeticOverflow)
        );
        assert_eq!(
            MinorUnits::new(100_000).checked_sub(MinorUnits::new(25_000)),
            Ok(MinorUnits::new(75_000))
        );
    }

    #[test]
    fn money_rejects_cross_currency_math() {
        let idr = Money::new(MinorUnits::new(50_000), Currency::Idr);
        let usd = Money::new(MinorUnits::new(100), Currency::Usd);
        assert_eq!(
            idr.checked_add(usd),
            Err(DomainError::CurrencyMismatch {
                expected: Currency::Idr,
                actual: Currency::Usd,
            })
        );
        assert_eq!(
            idr.checked_sub(usd),
            Err(DomainError::CurrencyMismatch {
                expected: Currency::Idr,
                actual: Currency::Usd,
            })
        );
    }

    #[test]
    fn shard_key_bounds_and_determinism() {
        assert_eq!(ShardKey::try_new(-1), Err(DomainError::InvalidShardKey(-1)));
        assert_eq!(ShardKey::try_new(16), Err(DomainError::InvalidShardKey(16)));
        assert!(ShardKey::try_new(0).is_ok());
        assert!(ShardKey::try_new(15).is_ok());

        let uid = UserId::from_uuid(Uuid::from_u128(0x0195_b3c4_0000_7000_8000_0000_0000_0042));
        let first = ShardKey::from_user_id(uid);
        let second = ShardKey::from_user_id(uid);
        assert_eq!(first, second);
        assert!((0..16).contains(&first.as_i16()));
    }

    #[test]
    fn serde_deserialization_enforces_domain_invariants() {
        assert!(serde_json::from_str::<PositiveAmount>("0").is_err());
        assert!(serde_json::from_str::<PositiveAmount>("-50").is_err());
        assert_eq!(
            serde_json::from_str::<PositiveAmount>("500").ok(),
            PositiveAmount::try_new(500).ok()
        );

        assert!(serde_json::from_str::<NonNegativeAmount>("-1").is_err());
        assert_eq!(
            serde_json::from_str::<NonNegativeAmount>("0").ok(),
            Some(NonNegativeAmount::ZERO)
        );

        assert!(serde_json::from_str::<ShardKey>("-1").is_err());
        assert!(serde_json::from_str::<ShardKey>("16").is_err());
        assert_eq!(
            serde_json::from_str::<ShardKey>("15").ok(),
            ShardKey::try_new(15).ok()
        );
    }

    proptest! {
        #[test]
        fn prop_minor_units_add_sub_inverse(a in -1_000_000_000_000i64..=1_000_000_000_000i64, b in -1_000_000_000_000i64..=1_000_000_000_000i64) {
            let ma = MinorUnits::new(a);
            let mb = MinorUnits::new(b);
            let sum = ma.checked_add(mb);
            prop_assert!(sum.is_ok());
            if let Ok(s) = sum {
                prop_assert_eq!(s.checked_sub(mb), Ok(ma));
            }
        }

        #[test]
        fn prop_shard_key_always_in_range(raw in any::<[u8; 16]>()) {
            let uid = UserId::from_uuid(Uuid::from_bytes(raw));
            let shard = ShardKey::from_user_id(uid);
            prop_assert!((0..16).contains(&shard.as_i16()));
        }
    }
}
