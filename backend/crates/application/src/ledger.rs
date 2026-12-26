//! Pure double-entry ledger posting builder and sharded clearing selector.
//!
//! WHY (Poka-Yoke Control for INV-02 & INV-04):
//! Constructing a `BalancedLedgerPosting` proves at the application boundary—before any
//! database transaction is even opened—that:
//! 1. At least 2 ledger legs exist.
//! 2. Every leg shares the exact same `Currency`.
//! 3. `SUM(CREDIT) - SUM(DEBIT) == 0` under overflow-checked integer math.
//!
//! PostgreSQL's deferred trigger `trg_ledger_double_entry_check` then re-enforces the exact
//! same invariant at commit time as an unbypassable database safety net.

use domain::{
    AccountClass, Currency, DomainError, LedgerDirection, PositiveAmount, ShardKey, UserId,
    WalletId,
};

/// The four sharded clearing wallet classes seeded across 16 shards (INV-04).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClearingAccountKind {
    Deposit,
    Withdraw,
    FeeRevenue,
    CardSettlement,
}

impl ClearingAccountKind {
    #[must_use]
    pub const fn account_class(self) -> AccountClass {
        match self {
            Self::Deposit => AccountClass::SystemDeposit,
            Self::Withdraw => AccountClass::SystemWithdraw,
            Self::FeeRevenue => AccountClass::SystemFeeRevenue,
            Self::CardSettlement => AccountClass::SystemCardSettlement,
        }
    }
}

/// Deterministically maps `(user_id, clearing_kind)` to a `(AccountClass, ShardKey)` pair.
#[must_use]
pub fn select_clearing_shard(
    user_id: UserId,
    kind: ClearingAccountKind,
) -> (AccountClass, ShardKey) {
    (kind.account_class(), ShardKey::from_user_id(user_id))
}

/// A single validated leg in a double-entry ledger posting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlannedLedgerLeg {
    pub wallet_id: WalletId,
    pub direction: LedgerDirection,
    pub amount: PositiveAmount,
    pub currency: Currency,
}

/// An immutable, verified zero-sum set of ledger legs ready for atomic persistence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BalancedLedgerPosting {
    currency: Currency,
    legs: Vec<PlannedLedgerLeg>,
}

impl BalancedLedgerPosting {
    /// Validates all double-entry invariants before returning a `BalancedLedgerPosting`.
    ///
    /// WHY:
    /// - Accumulates `total_credits` and `total_debits` in `i128` so valid balanced multi-leg
    ///   postings never suffer order-dependent `i64` intermediate overflow (matching PostgreSQL's
    ///   `SUM(BIGINT) -> NUMERIC` behavior in `fn_verify_double_entry_balance`).
    /// - Requires at least 2 distinct wallets so single-wallet self-transfers are rejected before
    ///   locking (INV-06).
    pub fn try_new(currency: Currency, legs: Vec<PlannedLedgerLeg>) -> Result<Self, DomainError> {
        if legs.len() < 2 {
            return Err(DomainError::DoubleEntryViolation(format!(
                "a balanced posting requires at least 2 legs, got {}",
                legs.len()
            )));
        }

        let mut total_credits: i128 = 0;
        let mut total_debits: i128 = 0;
        let first_wallet = legs[0].wallet_id;
        let mut has_distinct_wallet = false;

        for leg in &legs {
            if leg.currency != currency {
                return Err(DomainError::CurrencyMismatch {
                    expected: currency,
                    actual: leg.currency,
                });
            }
            if leg.wallet_id != first_wallet {
                has_distinct_wallet = true;
            }
            let amt = i128::from(leg.amount.as_i64());
            match leg.direction {
                LedgerDirection::Credit => {
                    total_credits = total_credits
                        .checked_add(amt)
                        .ok_or(DomainError::ArithmeticOverflow)?;
                }
                LedgerDirection::Debit => {
                    total_debits = total_debits
                        .checked_add(amt)
                        .ok_or(DomainError::ArithmeticOverflow)?;
                }
            }
        }

        if !has_distinct_wallet {
            return Err(DomainError::SelfTransferForbidden);
        }

        let net_sum = total_credits
            .checked_sub(total_debits)
            .ok_or(DomainError::ArithmeticOverflow)?;

        if net_sum != 0 {
            return Err(DomainError::DoubleEntryViolation(format!(
                "posting is unbalanced: net sum is {net_sum}"
            )));
        }

        Ok(Self { currency, legs })
    }

    #[must_use]
    pub const fn currency(&self) -> Currency {
        self.currency
    }

    #[must_use]
    pub fn legs(&self) -> &[PlannedLedgerLeg] {
        &self.legs
    }

    /// Returns unique involved wallet IDs strictly sorted ascending for deadlock-free `FOR UPDATE` locking (INV-06).
    #[must_use]
    pub fn sorted_lock_wallet_ids(&self) -> Vec<WalletId> {
        let mut ids: Vec<WalletId> = self.legs.iter().map(|leg| leg.wallet_id).collect();
        ids.sort();
        ids.dedup();
        ids
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn amount(v: i64) -> Result<PositiveAmount, DomainError> {
        PositiveAmount::try_new(v)
    }

    #[test]
    fn balanced_posting_succeeds_for_two_and_three_legs() -> Result<(), DomainError> {
        let w1 = WalletId::new_v7();
        let w2 = WalletId::new_v7();
        let w3 = WalletId::new_v7();

        let posting = BalancedLedgerPosting::try_new(
            Currency::Idr,
            vec![
                PlannedLedgerLeg {
                    wallet_id: w1,
                    direction: LedgerDirection::Debit,
                    amount: amount(102_500)?,
                    currency: Currency::Idr,
                },
                PlannedLedgerLeg {
                    wallet_id: w2,
                    direction: LedgerDirection::Credit,
                    amount: amount(100_000)?,
                    currency: Currency::Idr,
                },
                PlannedLedgerLeg {
                    wallet_id: w3,
                    direction: LedgerDirection::Credit,
                    amount: amount(2_500)?,
                    currency: Currency::Idr,
                },
            ],
        )?;

        assert_eq!(posting.legs().len(), 3);
        let locked = posting.sorted_lock_wallet_ids();
        assert_eq!(locked.len(), 3);
        assert!(locked.windows(2).all(|pair| pair[0] < pair[1]));
        Ok(())
    }

    #[test]
    fn balanced_posting_rejects_unbalanced_single_or_mismatched_currency() -> Result<(), DomainError>
    {
        let w1 = WalletId::new_v7();
        let w2 = WalletId::new_v7();

        // Single leg
        let single = BalancedLedgerPosting::try_new(
            Currency::Idr,
            vec![PlannedLedgerLeg {
                wallet_id: w1,
                direction: LedgerDirection::Debit,
                amount: amount(50_000)?,
                currency: Currency::Idr,
            }],
        );
        assert!(matches!(single, Err(DomainError::DoubleEntryViolation(_))));

        // Unbalanced
        let unbalanced = BalancedLedgerPosting::try_new(
            Currency::Idr,
            vec![
                PlannedLedgerLeg {
                    wallet_id: w1,
                    direction: LedgerDirection::Debit,
                    amount: amount(50_000)?,
                    currency: Currency::Idr,
                },
                PlannedLedgerLeg {
                    wallet_id: w2,
                    direction: LedgerDirection::Credit,
                    amount: amount(49_999)?,
                    currency: Currency::Idr,
                },
            ],
        );
        assert!(matches!(
            unbalanced,
            Err(DomainError::DoubleEntryViolation(_))
        ));

        // Currency mismatch
        let mismatch = BalancedLedgerPosting::try_new(
            Currency::Idr,
            vec![
                PlannedLedgerLeg {
                    wallet_id: w1,
                    direction: LedgerDirection::Debit,
                    amount: amount(50_000)?,
                    currency: Currency::Idr,
                },
                PlannedLedgerLeg {
                    wallet_id: w2,
                    direction: LedgerDirection::Credit,
                    amount: amount(50_000)?,
                    currency: Currency::Usd,
                },
            ],
        );
        assert!(matches!(
            mismatch,
            Err(DomainError::CurrencyMismatch { .. })
        ));

        // Self-transfer (same wallet on all legs)
        let self_tx = BalancedLedgerPosting::try_new(
            Currency::Idr,
            vec![
                PlannedLedgerLeg {
                    wallet_id: w1,
                    direction: LedgerDirection::Debit,
                    amount: amount(50_000)?,
                    currency: Currency::Idr,
                },
                PlannedLedgerLeg {
                    wallet_id: w1,
                    direction: LedgerDirection::Credit,
                    amount: amount(50_000)?,
                    currency: Currency::Idr,
                },
            ],
        );
        assert_eq!(self_tx, Err(DomainError::SelfTransferForbidden));

        Ok(())
    }

    #[test]
    fn balanced_posting_is_order_independent_for_large_amounts() -> Result<(), DomainError> {
        let w1 = WalletId::new_v7();
        let w2 = WalletId::new_v7();
        let w3 = WalletId::new_v7();
        let w4 = WalletId::new_v7();
        let huge = amount(5_000_000_000_000_000_000)?;

        // Two credits of 5e18 exceed i64::MAX (~9.22e18) if summed in i64 before subtracting debits,
        // yet the overall posting is mathematically balanced and valid regardless of leg order.
        let posting = BalancedLedgerPosting::try_new(
            Currency::Idr,
            vec![
                PlannedLedgerLeg {
                    wallet_id: w1,
                    direction: LedgerDirection::Credit,
                    amount: huge,
                    currency: Currency::Idr,
                },
                PlannedLedgerLeg {
                    wallet_id: w2,
                    direction: LedgerDirection::Credit,
                    amount: huge,
                    currency: Currency::Idr,
                },
                PlannedLedgerLeg {
                    wallet_id: w3,
                    direction: LedgerDirection::Debit,
                    amount: huge,
                    currency: Currency::Idr,
                },
                PlannedLedgerLeg {
                    wallet_id: w4,
                    direction: LedgerDirection::Debit,
                    amount: huge,
                    currency: Currency::Idr,
                },
            ],
        )?;
        assert_eq!(posting.legs().len(), 4);
        assert_eq!(posting.sorted_lock_wallet_ids().len(), 4);
        Ok(())
    }
}
