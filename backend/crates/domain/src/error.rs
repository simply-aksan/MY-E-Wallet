//! Domain error catalog aligned with `docs/api/05-api-and-event-contracts.md`.

use crate::money::Currency;
use thiserror::Error;

/// Canonical domain errors mapped cleanly to stable API error codes without leaking internals.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum DomainError {
    #[error("invalid credentials")]
    InvalidCredentials,

    #[error("account is locked")]
    AccountLocked,

    #[error("account is suspended")]
    AccountSuspended,

    #[error("token has been revoked")]
    TokenRevoked,

    #[error("refresh token reuse detected")]
    TokenReuseDetected,

    #[error("transaction PIN has not been set")]
    PinNotSet,

    #[error("invalid transaction PIN")]
    InvalidPin,

    #[error("transaction PIN is temporarily locked")]
    PinLocked,

    #[error("biometric signature verification failed")]
    BiometricInvalid,

    #[error("biometric challenge expired or already consumed")]
    BiometricChallengeExpired,

    #[error("idempotency key conflict with different request parameters")]
    IdempotencyConflict,

    #[error("idempotent request is still in progress")]
    IdempotencyInProgress,

    #[error("insufficient available funds")]
    InsufficientFunds {
        required_minor: i64,
        available_minor: i64,
        currency: Currency,
    },

    #[error("self-transfer to the same wallet is forbidden")]
    SelfTransferForbidden,

    #[error("wallet is frozen")]
    WalletFrozen,

    #[error("pocket is locked")]
    PocketLocked,

    #[error("transaction limit exceeded")]
    LimitExceeded { reason: String },

    #[error("transaction blocked by risk engine")]
    RiskBlocked,

    #[error("additional authentication step-up is required by risk engine")]
    RiskStepUpRequired,

    #[error("maker admin cannot self-approve their own request")]
    MakerCheckerSelfApproval,

    #[error("virtual card is frozen")]
    CardFrozen,

    #[error("virtual card spending limit exceeded")]
    CardLimitExceeded,

    #[error("QR payment request has expired")]
    QrExpired,

    #[error("QR payment request has already been used")]
    QrAlreadyUsed,

    #[error("rate limit exceeded")]
    RateLimited,

    #[error("service temporarily unavailable (fail-closed safety policy)")]
    ServiceUnavailableFailClosed,

    #[error("amount must be strictly positive, got {0}")]
    NonPositiveAmount(i64),

    #[error("amount must be non-negative, got {0}")]
    NegativeAmount(i64),

    #[error("integer arithmetic overflow/underflow in monetary calculation")]
    ArithmeticOverflow,

    #[error("currency mismatch: expected {expected}, got {actual}")]
    CurrencyMismatch {
        expected: Currency,
        actual: Currency,
    },

    #[error("unsupported currency code: {0}")]
    UnsupportedCurrency(String),

    #[error("invalid clearing shard key {0}; expected 0..16")]
    InvalidShardKey(i16),

    #[error("double-entry ledger posting is unbalanced or invalid: {0}")]
    DoubleEntryViolation(String),

    #[error("validation error: {0}")]
    Validation(String),

    #[error("resource not found: {0}")]
    NotFound(String),

    #[error("conflict: {0}")]
    Conflict(String),

    #[error("internal domain error")]
    Internal(String),
}

impl DomainError {
    /// Returns the exact machine-readable error code mandated by the API contract.
    #[must_use]
    pub const fn error_code(&self) -> &'static str {
        match self {
            Self::InvalidCredentials => "INVALID_CREDENTIALS",
            Self::AccountLocked => "ACCOUNT_LOCKED",
            Self::AccountSuspended => "ACCOUNT_SUSPENDED",
            Self::TokenRevoked => "TOKEN_REVOKED",
            Self::TokenReuseDetected => "TOKEN_REUSE_DETECTED",
            Self::PinNotSet => "PIN_NOT_SET",
            Self::InvalidPin => "INVALID_PIN",
            Self::PinLocked => "PIN_LOCKED",
            Self::BiometricInvalid => "BIOMETRIC_INVALID",
            Self::BiometricChallengeExpired => "BIOMETRIC_CHALLENGE_EXPIRED",
            Self::IdempotencyConflict => "IDEMPOTENCY_CONFLICT",
            Self::IdempotencyInProgress => "IDEMPOTENCY_IN_PROGRESS",
            Self::InsufficientFunds { .. } => "INSUFFICIENT_FUNDS",
            Self::SelfTransferForbidden => "SELF_TRANSFER_FORBIDDEN",
            Self::WalletFrozen => "WALLET_FROZEN",
            Self::PocketLocked => "POCKET_LOCKED",
            Self::LimitExceeded { .. } => "LIMIT_EXCEEDED",
            Self::RiskBlocked => "RISK_BLOCKED",
            Self::RiskStepUpRequired => "RISK_STEP_UP_REQUIRED",
            Self::MakerCheckerSelfApproval => "MAKER_CHECKER_SELF_APPROVAL",
            Self::CardFrozen => "CARD_FROZEN",
            Self::CardLimitExceeded => "CARD_LIMIT_EXCEEDED",
            Self::QrExpired => "QR_EXPIRED",
            Self::QrAlreadyUsed => "QR_ALREADY_USED",
            Self::RateLimited => "RATE_LIMITED",
            Self::ServiceUnavailableFailClosed => "SERVICE_UNAVAILABLE_FAIL_CLOSED",
            Self::NonPositiveAmount(_)
            | Self::NegativeAmount(_)
            | Self::CurrencyMismatch { .. }
            | Self::UnsupportedCurrency(_)
            | Self::InvalidShardKey(_)
            | Self::Validation(_) => "VALIDATION_ERROR",
            Self::DoubleEntryViolation(_) | Self::ArithmeticOverflow => {
                "LEDGER_INVARIANT_VIOLATION"
            }
            Self::NotFound(_) => "NOT_FOUND",
            Self::Conflict(_) => "CONFLICT",
            Self::Internal(_) => "INTERNAL_ERROR",
        }
    }

    /// Returns the corresponding HTTP status code as a plain `u16` so `domain` never depends on `http`/`axum`.
    #[must_use]
    pub const fn http_status_code(&self) -> u16 {
        match self {
            Self::InvalidCredentials | Self::TokenRevoked | Self::TokenReuseDetected => 401,
            Self::AccountLocked
            | Self::AccountSuspended
            | Self::PinLocked
            | Self::BiometricInvalid
            | Self::WalletFrozen
            | Self::PocketLocked
            | Self::RiskBlocked
            | Self::RiskStepUpRequired
            | Self::MakerCheckerSelfApproval
            | Self::CardFrozen => 403,
            Self::NotFound(_) => 404,
            Self::IdempotencyConflict
            | Self::IdempotencyInProgress
            | Self::QrAlreadyUsed
            | Self::Conflict(_) => 409,
            Self::BiometricChallengeExpired | Self::QrExpired => 410,
            Self::PinNotSet
            | Self::InvalidPin
            | Self::InsufficientFunds { .. }
            | Self::SelfTransferForbidden
            | Self::LimitExceeded { .. }
            | Self::CardLimitExceeded
            | Self::NonPositiveAmount(_)
            | Self::NegativeAmount(_)
            | Self::CurrencyMismatch { .. }
            | Self::UnsupportedCurrency(_)
            | Self::InvalidShardKey(_)
            | Self::DoubleEntryViolation(_)
            | Self::ArithmeticOverflow
            | Self::Validation(_) => 422,
            Self::RateLimited => 429,
            Self::ServiceUnavailableFailClosed => 503,
            Self::Internal(_) => 500,
        }
    }
}
