//! Core domain entities, enums, and Poka-Yoke state invariants.

use crate::error::DomainError;
use crate::ids::{HoldId, LedgerEntryId, TransactionId, UserId, WalletId};
use crate::money::{Currency, MinorUnits, NonNegativeAmount, PositiveAmount, ShardKey};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

/// Wallet accounting classes matching `wallets.account_class` CHECK constraint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AccountClass {
    UserAvailable,
    UserHold,
    UserPocket,
    SystemDeposit,
    SystemWithdraw,
    SystemFeeRevenue,
    SystemCardSettlement,
    SystemFx,
}

impl AccountClass {
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::UserAvailable => "USER_AVAILABLE",
            Self::UserHold => "USER_HOLD",
            Self::UserPocket => "USER_POCKET",
            Self::SystemDeposit => "SYSTEM_DEPOSIT",
            Self::SystemWithdraw => "SYSTEM_WITHDRAW",
            Self::SystemFeeRevenue => "SYSTEM_FEE_REVENUE",
            Self::SystemCardSettlement => "SYSTEM_CARD_SETTLEMENT",
            Self::SystemFx => "SYSTEM_FX",
        }
    }

    #[must_use]
    pub const fn is_system(&self) -> bool {
        matches!(
            self,
            Self::SystemDeposit
                | Self::SystemWithdraw
                | Self::SystemFeeRevenue
                | Self::SystemCardSettlement
                | Self::SystemFx
        )
    }

    #[must_use]
    pub const fn is_user(&self) -> bool {
        !self.is_system()
    }
}

impl std::str::FromStr for AccountClass {
    type Err = DomainError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "USER_AVAILABLE" => Ok(Self::UserAvailable),
            "USER_HOLD" => Ok(Self::UserHold),
            "USER_POCKET" => Ok(Self::UserPocket),
            "SYSTEM_DEPOSIT" => Ok(Self::SystemDeposit),
            "SYSTEM_WITHDRAW" => Ok(Self::SystemWithdraw),
            "SYSTEM_FEE_REVENUE" => Ok(Self::SystemFeeRevenue),
            "SYSTEM_CARD_SETTLEMENT" => Ok(Self::SystemCardSettlement),
            "SYSTEM_FX" => Ok(Self::SystemFx),
            other => Err(DomainError::Validation(format!(
                "unknown account_class: {other}"
            ))),
        }
    }
}

impl TryFrom<&str> for AccountClass {
    type Error = DomainError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        value.parse()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum WalletStatus {
    Active,
    Frozen,
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AccountStatus {
    Active,
    Locked,
    Suspended,
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum KycTierCode {
    #[serde(rename = "TIER_0_UNVERIFIED")]
    Tier0Unverified,
    #[serde(rename = "TIER_1_BASIC")]
    Tier1Basic,
    #[serde(rename = "TIER_2_FULL")]
    Tier2Full,
}

impl KycTierCode {
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Tier0Unverified => "TIER_0_UNVERIFIED",
            Self::Tier1Basic => "TIER_1_BASIC",
            Self::Tier2Full => "TIER_2_FULL",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TransactionType {
    Topup,
    P2pTransfer,
    PocketMove,
    QrPay,
    SplitBillPay,
    ScheduledTransfer,
    WithdrawHold,
    WithdrawSettle,
    WithdrawRelease,
    CardHold,
    CardCapture,
    CardVoid,
    Fee,
    Reversal,
    Adjustment,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TransactionStatus {
    Pending,
    Completed,
    Failed,
    Reversed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LedgerDirection {
    Debit,
    Credit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum HoldType {
    Withdraw,
    CardAuth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum HoldStatus {
    Active,
    Settled,
    Released,
    Expired,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AdminRole {
    SuperAdmin,
    ComplianceOfficer,
    FinopsMaker,
    FinopsChecker,
    RiskAnalyst,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ApprovalActionType {
    KycApprove,
    KycReject,
    WalletFreeze,
    WalletUnfreeze,
    ManualAdjustment,
    RiskRuleUpdate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ApprovalStatus {
    Pending,
    Approved,
    Rejected,
    Expired,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RiskAction {
    Flag,
    StepUp,
    Block,
    Freeze,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RiskSeverity {
    Low,
    Medium,
    High,
    Critical,
}

/// Validated pair of distinct wallets exposing a canonical `id ASC` lock order.
///
/// WHY (INV-06 DETERMINISTIC_LOCKING_AND_SEQ):
/// 1. Rejects self-transfers (`from_wallet_id == to_wallet_id`) before acquiring any DB lock.
/// 2. Always returns `(first_lock, second_lock)` sorted strictly by `WalletId` ascending so
///    concurrent opposite-direction transfers (A->B and B->A) never deadlock on `SELECT ... FOR UPDATE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OrderedWalletPair {
    source: WalletId,
    destination: WalletId,
}

impl OrderedWalletPair {
    pub fn try_new(source: WalletId, destination: WalletId) -> Result<Self, DomainError> {
        if source == destination {
            return Err(DomainError::SelfTransferForbidden);
        }
        Ok(Self {
            source,
            destination,
        })
    }

    #[must_use]
    pub const fn source(&self) -> WalletId {
        self.source
    }

    #[must_use]
    pub const fn destination(&self) -> WalletId {
        self.destination
    }

    /// Returns both wallet IDs strictly sorted ascending for deterministic `FOR UPDATE` locking.
    #[must_use]
    pub fn lock_order(&self) -> [WalletId; 2] {
        if self.source < self.destination {
            [self.source, self.destination]
        } else {
            [self.destination, self.source]
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wallet {
    pub id: WalletId,
    pub user_id: Option<UserId>,
    pub account_class: AccountClass,
    pub shard_key: ShardKey,
    pub currency: Currency,
    pub label: String,
    pub target_minor: Option<PositiveAmount>,
    pub is_locked: bool,
    pub icon_key: Option<String>,
    pub color_hex: Option<String>,
    pub balance_minor: MinorUnits,
    pub last_seq: i64,
    pub status: WalletStatus,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transaction {
    pub id: TransactionId,
    pub public_ref: String,
    pub initiated_by_user_id: Option<UserId>,
    pub idempotency_key: Option<String>,
    pub parent_transaction_id: Option<TransactionId>,
    pub tx_type: TransactionType,
    pub status: TransactionStatus,
    pub amount_minor: PositiveAmount,
    pub fee_minor: NonNegativeAmount,
    pub currency: Currency,
    pub category: String,
    pub counterparty_name: Option<String>,
    pub reference_note: Option<String>,
    pub created_at: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LedgerEntry {
    pub id: LedgerEntryId,
    pub transaction_id: TransactionId,
    pub wallet_id: WalletId,
    pub wallet_seq: i64,
    pub direction: LedgerDirection,
    pub amount_minor: PositiveAmount,
    pub balance_after: MinorUnits,
    pub currency: Currency,
    pub created_at: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hold {
    pub id: HoldId,
    pub user_id: UserId,
    pub source_wallet_id: WalletId,
    pub hold_wallet_id: WalletId,
    pub hold_type: HoldType,
    pub amount_minor: PositiveAmount,
    pub fee_minor: NonNegativeAmount,
    pub currency: Currency,
    pub status: HoldStatus,
    pub hold_tx_id: TransactionId,
    pub settle_tx_id: Option<TransactionId>,
    pub release_tx_id: Option<TransactionId>,
    pub external_ref: Option<String>,
    pub expires_at: OffsetDateTime,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KycTier {
    pub tier_code: KycTierCode,
    pub display_name: String,
    pub max_wallet_balance_minor: PositiveAmount,
    pub max_single_tx_minor: PositiveAmount,
    pub daily_outflow_limit_minor: PositiveAmount,
    pub monthly_outflow_limit_minor: PositiveAmount,
    pub pockets_max_count: i32,
    pub virtual_card_allowed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditLogEntry {
    pub id: Uuid,
    pub chain_seq: i64,
    pub actor_type: String,
    pub actor_id: Option<Uuid>,
    pub action: String,
    pub resource_type: String,
    pub resource_id: Option<String>,
    pub prev_hash: String,
    pub entry_hash: String,
    pub created_at: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutboxEvent {
    pub id: Uuid,
    pub aggregate_type: String,
    pub aggregate_id: Uuid,
    pub event_type: String,
    pub payload_json: String,
    pub status: String,
    pub retry_count: i32,
    pub max_retries: i32,
    pub next_retry_at: OffsetDateTime,
    pub created_at: OffsetDateTime,
}

/// Readiness state of a single infrastructure dependency.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DependencyHealth {
    Up,
    Down,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DependencyCheck {
    pub status: DependencyHealth,
    pub latency_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SystemHealthReport {
    pub ready: bool,
    pub postgres: DependencyCheck,
    pub redis: DependencyCheck,
    pub minio: DependencyCheck,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordered_wallet_pair_rejects_self_transfer_and_sorts_deterministically() {
        let a = WalletId::from_uuid(Uuid::from_u128(1));
        let b = WalletId::from_uuid(Uuid::from_u128(2));

        assert_eq!(
            OrderedWalletPair::try_new(a, a),
            Err(DomainError::SelfTransferForbidden)
        );

        let ab = OrderedWalletPair::try_new(a, b);
        let ba = OrderedWalletPair::try_new(b, a);
        assert!(ab.is_ok());
        assert!(ba.is_ok());
        if let (Ok(p1), Ok(p2)) = (ab, ba) {
            assert_eq!(p1.lock_order(), [a, b]);
            assert_eq!(p2.lock_order(), [a, b]);
        }
    }

    #[test]
    fn enum_serde_matches_postgresql_check_constraints() {
        assert_eq!(
            serde_json::to_string(&TransactionType::P2pTransfer)
                .ok()
                .as_deref(),
            Some("\"P2P_TRANSFER\"")
        );
        assert_eq!(
            serde_json::to_string(&AccountClass::SystemCardSettlement)
                .ok()
                .as_deref(),
            Some("\"SYSTEM_CARD_SETTLEMENT\"")
        );
        assert_eq!(
            serde_json::to_string(&KycTierCode::Tier0Unverified)
                .ok()
                .as_deref(),
            Some("\"TIER_0_UNVERIFIED\"")
        );
    }
}
