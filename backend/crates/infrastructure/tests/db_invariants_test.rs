//! Real PostgreSQL Database Invariant Smoke Tests (Phase 01 Deliverable #5).
//!
//! These tests execute directly against a live PostgreSQL 16/17 instance with all 7 SQLx
//! migrations applied—zero mocks, zero disabled triggers or weakened constraints.

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented
)]

use infrastructure::{DatabaseConfig, begin_financial_tx, create_pg_pool};
use secrecy::SecretString;
use sqlx::PgPool;
use std::env;
use std::error::Error;
use uuid::Uuid;

fn test_db_config(url: String) -> DatabaseConfig {
    DatabaseConfig {
        url: SecretString::from(url),
        migrator_url: None,
        max_connections: 8,
        min_connections: 1,
        acquire_timeout_secs: 5,
        lock_timeout_ms: 3_000,
        statement_timeout_ms: 10_000,
        idle_in_tx_timeout_ms: 30_000,
    }
}

async fn connect_test_pool() -> Result<PgPool, Box<dyn Error>> {
    let _ = dotenvy::dotenv();
    let url = env::var("DATABASE_URL")
        .or_else(|_| env::var("DATABASE_MIGRATOR_URL"))
        .map_err(
            |_| "DATABASE_URL (or DATABASE_MIGRATOR_URL) must be set to run DB invariant tests",
        )?;

    let pool = create_pg_pool(&test_db_config(url)).await?;
    Ok(pool)
}

async fn connect_migrator_pool_if_available() -> Result<Option<PgPool>, Box<dyn Error>> {
    let _ = dotenvy::dotenv();
    match env::var("DATABASE_MIGRATOR_URL") {
        Ok(url) if !url.trim().is_empty() => Ok(Some(create_pg_pool(&test_db_config(url)).await?)),
        _ => Ok(None),
    }
}

fn extract_sqlstate(err: &sqlx::Error) -> Option<String> {
    err.as_database_error()
        .and_then(|db_err| db_err.code())
        .map(|code| code.into_owned())
}

fn unique_account_number() -> String {
    let n = (Uuid::now_v7().as_u128() % 900_000_000_000) + 100_000_000_000;
    format!("{n:012}")
}

async fn insert_test_user(pool: &PgPool, tag: &str) -> Result<Uuid, Box<dyn Error>> {
    let user_id = Uuid::now_v7();
    let suffix = &user_id.simple().to_string()[..12];
    let account_number = unique_account_number();
    let handle = format!("{tag}_{suffix}");
    let email = format!("{tag}_{suffix}@test.aurelia.local");
    let phone_hash = format!("hash_{tag}_{suffix}");

    sqlx::query(
        r#"
        INSERT INTO users (
            id, account_number, handle, display_name, email,
            phone_hash, phone_encrypted, password_hash
        )
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
        "#,
    )
    .bind(user_id)
    .bind(account_number)
    .bind(handle)
    .bind(format!("Test User {tag}"))
    .bind(email)
    .bind(phone_hash)
    .bind(b"encrypted_phone_stub".as_slice())
    .bind("argon2id$test_hash_stub")
    .execute(pool)
    .await?;

    Ok(user_id)
}

async fn insert_user_wallet(
    pool: &PgPool,
    user_id: Uuid,
    account_class: &str,
    currency: &str,
    balance_minor: i64,
) -> Result<Uuid, Box<dyn Error>> {
    let wallet_id = Uuid::now_v7();
    sqlx::query(
        r#"
        INSERT INTO wallets (
            id, user_id, account_class, shard_key, currency, label, balance_minor, last_seq
        )
        VALUES ($1, $2, $3, 0, $4, 'Test Wallet', $5, 0)
        "#,
    )
    .bind(wallet_id)
    .bind(user_id)
    .bind(account_class)
    .bind(currency)
    .bind(balance_minor)
    .execute(pool)
    .await?;

    Ok(wallet_id)
}

async fn insert_test_admin(pool: &PgPool, tag: &str, role: &str) -> Result<Uuid, Box<dyn Error>> {
    let admin_id = Uuid::now_v7();
    let suffix = &admin_id.simple().to_string()[..12];
    let email = format!("admin_{tag}_{suffix}@aurelia.local");

    sqlx::query(
        r#"
        INSERT INTO admin_users (
            id, email, display_name, role, password_hash, totp_secret_encrypted
        )
        VALUES ($1, $2, $3, $4, $5, $6)
        "#,
    )
    .bind(admin_id)
    .bind(email)
    .bind(format!("Admin {tag}"))
    .bind(role)
    .bind("argon2id$admin_hash_stub")
    .bind(b"encrypted_totp_stub".as_slice())
    .execute(pool)
    .await?;

    Ok(admin_id)
}

/// Test #1: Attempting `UPDATE` or `DELETE` on `ledger_entries` MUST fail with SQLSTATE `42501`.
#[tokio::test]
async fn test_01_ledger_entries_forbid_update_and_delete() -> Result<(), Box<dyn Error>> {
    let pool = connect_test_pool().await?;
    let user_a = insert_test_user(&pool, "t1a").await?;
    let user_b = insert_test_user(&pool, "t1b").await?;
    let wallet_a = insert_user_wallet(&pool, user_a, "USER_AVAILABLE", "IDR", 500_000).await?;
    let wallet_b = insert_user_wallet(&pool, user_b, "USER_AVAILABLE", "IDR", 0).await?;

    let tx_id = Uuid::now_v7();
    let debit_entry_id = Uuid::now_v7();
    let credit_entry_id = Uuid::now_v7();

    let mut tx = begin_financial_tx(&pool, 3_000, 10_000).await?;
    sqlx::query(
        r#"
        INSERT INTO transactions (id, public_ref, initiated_by_user_id, type, status, amount_minor, currency)
        VALUES ($1, $2, $3, 'P2P_TRANSFER', 'COMPLETED', 100000, 'IDR')
        "#,
    )
    .bind(tx_id)
    .bind(format!("TRX-T1-{}", &tx_id.simple().to_string()[..10]))
    .bind(user_a)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        r#"
        INSERT INTO ledger_entries (id, transaction_id, wallet_id, wallet_seq, direction, amount_minor, balance_after, currency)
        VALUES
            ($1, $3, $4, 1, 'DEBIT',  100000, 400000, 'IDR'),
            ($2, $3, $5, 1, 'CREDIT', 100000, 100000, 'IDR')
        "#,
    )
    .bind(debit_entry_id)
    .bind(credit_entry_id)
    .bind(tx_id)
    .bind(wallet_a)
    .bind(wallet_b)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    // Attempt UPDATE on ledger_entries (runtime pool)
    let update_err = sqlx::query("UPDATE ledger_entries SET amount_minor = 1 WHERE id = $1")
        .bind(debit_entry_id)
        .execute(&pool)
        .await
        .err()
        .ok_or("expected UPDATE on ledger_entries to fail")?;
    assert_eq!(extract_sqlstate(&update_err).as_deref(), Some("42501"));

    // Attempt DELETE on ledger_entries (runtime pool)
    let delete_err = sqlx::query("DELETE FROM ledger_entries WHERE id = $1")
        .bind(debit_entry_id)
        .execute(&pool)
        .await
        .err()
        .ok_or("expected DELETE on ledger_entries to fail")?;
    assert_eq!(extract_sqlstate(&delete_err).as_deref(), Some("42501"));

    // Attempt TRUNCATE on ledger_entries (runtime pool)
    let truncate_err = sqlx::query("TRUNCATE TABLE ledger_entries")
        .execute(&pool)
        .await
        .err()
        .ok_or("expected TRUNCATE on ledger_entries to fail")?;
    assert_eq!(extract_sqlstate(&truncate_err).as_deref(), Some("42501"));

    // Verify trigger itself ALSO blocks privileged migrator role with SQLSTATE 42501
    if let Some(migrator_pool) = connect_migrator_pool_if_available().await? {
        let priv_update_err =
            sqlx::query("UPDATE ledger_entries SET amount_minor = 1 WHERE id = $1")
                .bind(debit_entry_id)
                .execute(&migrator_pool)
                .await
                .err()
                .ok_or("expected privileged UPDATE on ledger_entries to be blocked by trigger")?;
        assert_eq!(extract_sqlstate(&priv_update_err).as_deref(), Some("42501"));

        let priv_delete_err = sqlx::query("DELETE FROM ledger_entries WHERE id = $1")
            .bind(debit_entry_id)
            .execute(&migrator_pool)
            .await
            .err()
            .ok_or("expected privileged DELETE on ledger_entries to be blocked by trigger")?;
        assert_eq!(extract_sqlstate(&priv_delete_err).as_deref(), Some("42501"));

        let priv_truncate_err = sqlx::query("TRUNCATE TABLE ledger_entries")
            .execute(&migrator_pool)
            .await
            .err()
            .ok_or("expected privileged TRUNCATE on ledger_entries to be blocked by trigger")?;
        assert_eq!(
            extract_sqlstate(&priv_truncate_err).as_deref(),
            Some("42501")
        );
    }

    Ok(())
}

/// Test #2: Attempting `UPDATE` or `DELETE` on `audit_logs` MUST fail with SQLSTATE `42501`.
#[tokio::test]
async fn test_02_audit_logs_forbid_update_and_delete() -> Result<(), Box<dyn Error>> {
    let pool = connect_test_pool().await?;
    let audit_id = Uuid::now_v7();
    let entry_hash = format!("hash_{}", audit_id.simple());

    sqlx::query(
        r#"
        INSERT INTO audit_logs (
            id, actor_type, action, resource_type, resource_id, prev_hash, entry_hash
        )
        VALUES ($1, 'SYSTEM', 'PHASE01_SMOKE_TEST', 'SYSTEM', $2, 'GENESIS', $3)
        "#,
    )
    .bind(audit_id)
    .bind(audit_id.to_string())
    .bind(entry_hash)
    .execute(&pool)
    .await?;

    let update_err = sqlx::query("UPDATE audit_logs SET action = 'TAMPERED' WHERE id = $1")
        .bind(audit_id)
        .execute(&pool)
        .await
        .err()
        .ok_or("expected UPDATE on audit_logs to fail")?;
    assert_eq!(extract_sqlstate(&update_err).as_deref(), Some("42501"));

    let delete_err = sqlx::query("DELETE FROM audit_logs WHERE id = $1")
        .bind(audit_id)
        .execute(&pool)
        .await
        .err()
        .ok_or("expected DELETE on audit_logs to fail")?;
    assert_eq!(extract_sqlstate(&delete_err).as_deref(), Some("42501"));

    let truncate_err = sqlx::query("TRUNCATE TABLE audit_logs")
        .execute(&pool)
        .await
        .err()
        .ok_or("expected TRUNCATE on audit_logs to fail")?;
    assert_eq!(extract_sqlstate(&truncate_err).as_deref(), Some("42501"));

    // Verify trigger itself ALSO blocks privileged migrator role with SQLSTATE 42501
    if let Some(migrator_pool) = connect_migrator_pool_if_available().await? {
        let priv_update_err =
            sqlx::query("UPDATE audit_logs SET action = 'TAMPERED' WHERE id = $1")
                .bind(audit_id)
                .execute(&migrator_pool)
                .await
                .err()
                .ok_or("expected privileged UPDATE on audit_logs to be blocked by trigger")?;
        assert_eq!(extract_sqlstate(&priv_update_err).as_deref(), Some("42501"));

        let priv_delete_err = sqlx::query("DELETE FROM audit_logs WHERE id = $1")
            .bind(audit_id)
            .execute(&migrator_pool)
            .await
            .err()
            .ok_or("expected privileged DELETE on audit_logs to be blocked by trigger")?;
        assert_eq!(extract_sqlstate(&priv_delete_err).as_deref(), Some("42501"));

        let priv_truncate_err = sqlx::query("TRUNCATE TABLE audit_logs")
            .execute(&migrator_pool)
            .await
            .err()
            .ok_or("expected privileged TRUNCATE on audit_logs to be blocked by trigger")?;
        assert_eq!(
            extract_sqlstate(&priv_truncate_err).as_deref(),
            Some("42501")
        );
    }

    Ok(())
}

/// Test #3: Committing unbalanced `ledger_entries` (DEBIT != CREDIT), single-leg postings,
/// or cross-currency legs MUST fail on `COMMIT` with SQLSTATE `23514`.
#[tokio::test]
async fn test_03_unbalanced_ledger_entries_fail_on_commit() -> Result<(), Box<dyn Error>> {
    let pool = connect_test_pool().await?;
    let user_a = insert_test_user(&pool, "t3a").await?;
    let user_b = insert_test_user(&pool, "t3b").await?;
    let wallet_a = insert_user_wallet(&pool, user_a, "USER_AVAILABLE", "IDR", 500_000).await?;
    let wallet_b = insert_user_wallet(&pool, user_b, "USER_AVAILABLE", "IDR", 0).await?;

    // Case A: DEBIT (100_000) != CREDIT (90_000)
    let tx_id = Uuid::now_v7();
    let mut tx = begin_financial_tx(&pool, 3_000, 10_000).await?;
    sqlx::query(
        r#"
        INSERT INTO transactions (id, public_ref, initiated_by_user_id, type, status, amount_minor, currency)
        VALUES ($1, $2, $3, 'P2P_TRANSFER', 'COMPLETED', 100000, 'IDR')
        "#,
    )
    .bind(tx_id)
    .bind(format!("TRX-T3A-{}", &tx_id.simple().to_string()[..10]))
    .bind(user_a)
    .execute(&mut *tx)
    .await?;

    sqlx::query(
        r#"
        INSERT INTO ledger_entries (id, transaction_id, wallet_id, wallet_seq, direction, amount_minor, balance_after, currency)
        VALUES
            ($1, $3, $4, 1, 'DEBIT',  100000, 400000, 'IDR'),
            ($2, $3, $5, 1, 'CREDIT',  90000,  90000, 'IDR')
        "#,
    )
    .bind(Uuid::now_v7())
    .bind(Uuid::now_v7())
    .bind(tx_id)
    .bind(wallet_a)
    .bind(wallet_b)
    .execute(&mut *tx)
    .await?;

    let commit_err = tx
        .commit()
        .await
        .err()
        .ok_or("expected unbalanced ledger COMMIT to fail")?;
    assert_eq!(extract_sqlstate(&commit_err).as_deref(), Some("23514"));

    // Case B: Fewer than 2 entries (single leg)
    let tx_single_id = Uuid::now_v7();
    let mut tx_single = begin_financial_tx(&pool, 3_000, 10_000).await?;
    sqlx::query(
        r#"
        INSERT INTO transactions (id, public_ref, initiated_by_user_id, type, status, amount_minor, currency)
        VALUES ($1, $2, $3, 'P2P_TRANSFER', 'COMPLETED', 50000, 'IDR')
        "#,
    )
    .bind(tx_single_id)
    .bind(format!("TRX-T3B-{}", &tx_single_id.simple().to_string()[..10]))
    .bind(user_a)
    .execute(&mut *tx_single)
    .await?;

    sqlx::query(
        r#"
        INSERT INTO ledger_entries (id, transaction_id, wallet_id, wallet_seq, direction, amount_minor, balance_after, currency)
        VALUES ($1, $2, $3, 1, 'CREDIT', 50000, 550000, 'IDR')
        "#,
    )
    .bind(Uuid::now_v7())
    .bind(tx_single_id)
    .bind(wallet_a)
    .execute(&mut *tx_single)
    .await?;

    let single_err = tx_single
        .commit()
        .await
        .err()
        .ok_or("expected single-leg ledger COMMIT to fail")?;
    assert_eq!(extract_sqlstate(&single_err).as_deref(), Some("23514"));

    // Case C: Balanced amounts but currency mismatch against transaction currency
    let tx_curr_id = Uuid::now_v7();
    let mut tx_curr = begin_financial_tx(&pool, 3_000, 10_000).await?;
    sqlx::query(
        r#"
        INSERT INTO transactions (id, public_ref, initiated_by_user_id, type, status, amount_minor, currency)
        VALUES ($1, $2, $3, 'P2P_TRANSFER', 'COMPLETED', 50000, 'IDR')
        "#,
    )
    .bind(tx_curr_id)
    .bind(format!("TRX-T3C-{}", &tx_curr_id.simple().to_string()[..10]))
    .bind(user_a)
    .execute(&mut *tx_curr)
    .await?;

    sqlx::query(
        r#"
        INSERT INTO ledger_entries (id, transaction_id, wallet_id, wallet_seq, direction, amount_minor, balance_after, currency)
        VALUES
            ($1, $3, $4, 1, 'DEBIT',  50000, 450000, 'IDR'),
            ($2, $3, $5, 1, 'CREDIT', 50000,  50000, 'USD')
        "#,
    )
    .bind(Uuid::now_v7())
    .bind(Uuid::now_v7())
    .bind(tx_curr_id)
    .bind(wallet_a)
    .bind(wallet_b)
    .execute(&mut *tx_curr)
    .await?;

    let curr_err = tx_curr
        .commit()
        .await
        .err()
        .ok_or("expected mismatched currency ledger COMMIT to fail")?;
    assert_eq!(extract_sqlstate(&curr_err).as_deref(), Some("23514"));

    Ok(())
}

/// Test #4: Inserting `USER_AVAILABLE` with negative `balance_minor` MUST fail CHECK constraint.
#[tokio::test]
async fn test_04_user_available_negative_balance_fails_check() -> Result<(), Box<dyn Error>> {
    let pool = connect_test_pool().await?;
    let user_id = insert_test_user(&pool, "t4").await?;

    let insert_err = sqlx::query(
        r#"
        INSERT INTO wallets (id, user_id, account_class, shard_key, currency, label, balance_minor)
        VALUES ($1, $2, 'USER_AVAILABLE', 0, 'IDR', 'Negative Wallet', -1)
        "#,
    )
    .bind(Uuid::now_v7())
    .bind(user_id)
    .execute(&pool)
    .await
    .err()
    .ok_or("expected negative USER_AVAILABLE balance INSERT to fail CHECK constraint")?;

    assert_eq!(extract_sqlstate(&insert_err).as_deref(), Some("23514"));
    if let Some(db_err) = insert_err.as_database_error() {
        assert_eq!(db_err.constraint(), Some("chk_user_wallet_non_negative"));
    }

    // Also verify UPDATE to negative balance fails on a valid wallet
    let wallet_id = insert_user_wallet(&pool, user_id, "USER_AVAILABLE", "IDR", 10_000).await?;
    let update_err = sqlx::query("UPDATE wallets SET balance_minor = -500 WHERE id = $1")
        .bind(wallet_id)
        .execute(&pool)
        .await
        .err()
        .ok_or("expected negative USER_AVAILABLE balance UPDATE to fail CHECK constraint")?;
    assert_eq!(extract_sqlstate(&update_err).as_deref(), Some("23514"));

    Ok(())
}

/// Test #5: Inserting `approval_requests` where `maker_admin_id == checker_admin_id` MUST fail CHECK constraint.
#[tokio::test]
async fn test_05_maker_checker_same_admin_fails_check() -> Result<(), Box<dyn Error>> {
    let pool = connect_test_pool().await?;
    let maker_id = insert_test_admin(&pool, "t5_maker", "FINOPS_MAKER").await?;
    let checker_id = insert_test_admin(&pool, "t5_checker", "FINOPS_CHECKER").await?;

    let self_approval_err = sqlx::query(
        r#"
        INSERT INTO approval_requests (
            id, action_type, target_id, payload_json,
            maker_admin_id, checker_admin_id, status, maker_reason
        )
        VALUES ($1, 'WALLET_FREEZE', $2, '{}'::jsonb, $3, $3, 'APPROVED', 'Self approval attempt')
        "#,
    )
    .bind(Uuid::now_v7())
    .bind(Uuid::now_v7())
    .bind(maker_id)
    .execute(&pool)
    .await
    .err()
    .ok_or("expected maker_admin_id == checker_admin_id to fail CHECK constraint")?;

    assert_eq!(
        extract_sqlstate(&self_approval_err).as_deref(),
        Some("23514")
    );
    if let Some(db_err) = self_approval_err.as_database_error() {
        assert_eq!(db_err.constraint(), Some("chk_maker_checker_distinct"));
    }

    // Distinct checker admin succeeds
    sqlx::query(
        r#"
        INSERT INTO approval_requests (
            id, action_type, target_id, payload_json,
            maker_admin_id, checker_admin_id, status, maker_reason
        )
        VALUES ($1, 'WALLET_FREEZE', $2, '{}'::jsonb, $3, $4, 'APPROVED', 'Valid dual control')
        "#,
    )
    .bind(Uuid::now_v7())
    .bind(Uuid::now_v7())
    .bind(maker_id)
    .bind(checker_id)
    .execute(&pool)
    .await?;

    Ok(())
}

/// Test #6: Two different users using the SAME `idempotency_key` in `transactions` MUST succeed
/// (confirming per-user scoped uniqueness), while the same user reusing it MUST fail (`23505`).
#[tokio::test]
async fn test_06_scoped_idempotency_key_allows_different_users_blocks_same_user()
-> Result<(), Box<dyn Error>> {
    let pool = connect_test_pool().await?;
    let user_a = insert_test_user(&pool, "t6a").await?;
    let user_b = insert_test_user(&pool, "t6b").await?;
    let shared_key = format!("shared-client-key-{}", Uuid::now_v7().simple());

    let tx_a = Uuid::now_v7();
    sqlx::query(
        r#"
        INSERT INTO transactions (
            id, public_ref, initiated_by_user_id, idempotency_key,
            type, status, amount_minor, currency
        )
        VALUES ($1, $2, $3, $4, 'P2P_TRANSFER', 'COMPLETED', 25000, 'IDR')
        "#,
    )
    .bind(tx_a)
    .bind(format!("TRX-T6A-{}", &tx_a.simple().to_string()[..10]))
    .bind(user_a)
    .bind(&shared_key)
    .execute(&pool)
    .await?;

    // Different user + exact same idempotency_key MUST succeed
    let tx_b = Uuid::now_v7();
    sqlx::query(
        r#"
        INSERT INTO transactions (
            id, public_ref, initiated_by_user_id, idempotency_key,
            type, status, amount_minor, currency
        )
        VALUES ($1, $2, $3, $4, 'P2P_TRANSFER', 'COMPLETED', 25000, 'IDR')
        "#,
    )
    .bind(tx_b)
    .bind(format!("TRX-T6B-{}", &tx_b.simple().to_string()[..10]))
    .bind(user_b)
    .bind(&shared_key)
    .execute(&pool)
    .await?;

    // Same user + same idempotency_key MUST fail with unique violation 23505
    let tx_a_dup = Uuid::now_v7();
    let dup_err = sqlx::query(
        r#"
        INSERT INTO transactions (
            id, public_ref, initiated_by_user_id, idempotency_key,
            type, status, amount_minor, currency
        )
        VALUES ($1, $2, $3, $4, 'P2P_TRANSFER', 'COMPLETED', 25000, 'IDR')
        "#,
    )
    .bind(tx_a_dup)
    .bind(format!("TRX-T6D-{}", &tx_a_dup.simple().to_string()[..10]))
    .bind(user_a)
    .bind(&shared_key)
    .execute(&pool)
    .await
    .err()
    .ok_or("expected duplicate (user_id, idempotency_key) to fail unique constraint")?;

    assert_eq!(extract_sqlstate(&dup_err).as_deref(), Some("23505"));
    if let Some(db_err) = dup_err.as_database_error() {
        assert_eq!(
            db_err.constraint(),
            Some("uq_transactions_user_idempotency")
        );
    }

    Ok(())
}

/// Test #7: Confirm all 64 IDR system shards exist (16 shards x 4 classes) and duplicate insert fails.
#[tokio::test]
async fn test_07_all_64_idr_system_shards_exist_and_duplicate_fails() -> Result<(), Box<dyn Error>>
{
    let pool = connect_test_pool().await?;

    let (total_shards,): (i64,) = sqlx::query_as(
        r#"
        SELECT COUNT(*)
        FROM wallets
        WHERE user_id IS NULL
          AND currency = 'IDR'
          AND account_class IN (
              'SYSTEM_DEPOSIT',
              'SYSTEM_WITHDRAW',
              'SYSTEM_FEE_REVENUE',
              'SYSTEM_CARD_SETTLEMENT'
          )
        "#,
    )
    .fetch_one(&pool)
    .await?;
    assert_eq!(total_shards, 64);

    let per_class: Vec<(String, i64, i16, i16)> = sqlx::query_as(
        r#"
        SELECT account_class, COUNT(*), MIN(shard_key), MAX(shard_key)
        FROM wallets
        WHERE user_id IS NULL
          AND currency = 'IDR'
          AND account_class IN (
              'SYSTEM_DEPOSIT',
              'SYSTEM_WITHDRAW',
              'SYSTEM_FEE_REVENUE',
              'SYSTEM_CARD_SETTLEMENT'
          )
        GROUP BY account_class
        ORDER BY account_class
        "#,
    )
    .fetch_all(&pool)
    .await?;

    assert_eq!(per_class.len(), 4);
    for (_class, count, min_shard, max_shard) in per_class {
        assert_eq!(count, 16);
        assert_eq!(min_shard, 0);
        assert_eq!(max_shard, 15);
    }

    // Duplicate system shard insert MUST fail with SQLSTATE 23505 (`uq_wallets_system_shard`)
    let dup_err = sqlx::query(
        r#"
        INSERT INTO wallets (id, user_id, account_class, shard_key, currency, label)
        VALUES ($1, NULL, 'SYSTEM_DEPOSIT', 0, 'IDR', 'Duplicate Shard')
        "#,
    )
    .bind(Uuid::now_v7())
    .execute(&pool)
    .await
    .err()
    .ok_or("expected duplicate system shard INSERT to fail unique index")?;

    assert_eq!(extract_sqlstate(&dup_err).as_deref(), Some("23505"));
    if let Some(db_err) = dup_err.as_database_error() {
        assert_eq!(db_err.constraint(), Some("uq_wallets_system_shard"));
    }

    Ok(())
}

/// Test #8 (Self-Audit Verification): Confirm all 27 tables, 3 KYC tiers, partial unique indexes,
/// triggers, financial tx timeouts, and least-privilege `app_rw` grants are live in PostgreSQL.
#[tokio::test]
async fn test_08_schema_completeness_and_least_privilege_role() -> Result<(), Box<dyn Error>> {
    let pool = connect_test_pool().await?;

    let expected_tables = [
        "kyc_tiers",
        "users",
        "user_devices",
        "refresh_tokens",
        "otp_challenges",
        "wallets",
        "transactions",
        "ledger_entries",
        "holds",
        "payment_orders",
        "webhook_inbox",
        "qr_payment_requests",
        "split_bills",
        "split_bill_participants",
        "scheduled_transfers",
        "scheduled_transfer_runs",
        "virtual_cards",
        "admin_users",
        "approval_requests",
        "kyc_submissions",
        "risk_rules",
        "risk_cases",
        "idempotency_keys",
        "outbox_events",
        "audit_logs",
        "reconciliation_runs",
        "reconciliation_discrepancies",
    ];
    assert_eq!(expected_tables.len(), 27);

    let (found_count,): (i64,) = sqlx::query_as(
        r#"
        SELECT COUNT(*)
        FROM information_schema.tables
        WHERE table_schema = 'public'
          AND table_type = 'BASE TABLE'
          AND table_name = ANY($1)
        "#,
    )
    .bind(&expected_tables[..])
    .fetch_one(&pool)
    .await?;
    assert_eq!(found_count, 27);

    let (tier_count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM kyc_tiers")
        .fetch_one(&pool)
        .await?;
    assert_eq!(tier_count, 3);

    // Verify critical partial unique indexes exist
    let expected_indexes = [
        "uq_wallets_user_primary",
        "uq_wallets_system_shard",
        "uq_transactions_user_idempotency",
    ];
    let (idx_count,): (i64,) = sqlx::query_as(
        r#"
        SELECT COUNT(*)
        FROM pg_indexes
        WHERE schemaname = 'public'
          AND indexname = ANY($1)
        "#,
    )
    .bind(&expected_indexes[..])
    .fetch_one(&pool)
    .await?;
    assert_eq!(idx_count, 3);

    // Verify all 5 immutability (UPDATE/DELETE + TRUNCATE) & zero-sum triggers are enabled
    let expected_triggers = [
        "trg_ledger_entries_immutable",
        "trg_ledger_entries_no_truncate",
        "trg_ledger_double_entry_check",
        "trg_audit_logs_immutable",
        "trg_audit_logs_no_truncate",
    ];
    let (trg_count,): (i64,) = sqlx::query_as(
        r#"
        SELECT COUNT(*)
        FROM pg_trigger
        WHERE tgname = ANY($1)
          AND NOT tgisinternal
          AND tgenabled = 'O'
        "#,
    )
    .bind(&expected_triggers[..])
    .fetch_one(&pool)
    .await?;
    assert_eq!(trg_count, 5);

    // Verify least-privilege grants on `app_rw` for append-only tables
    for table in ["ledger_entries", "audit_logs"] {
        let (can_select, can_insert, can_update, can_delete, can_truncate): (
            bool,
            bool,
            bool,
            bool,
            bool,
        ) = sqlx::query_as(
            r#"
            SELECT
                has_table_privilege('app_rw', $1, 'SELECT'),
                has_table_privilege('app_rw', $1, 'INSERT'),
                has_table_privilege('app_rw', $1, 'UPDATE'),
                has_table_privilege('app_rw', $1, 'DELETE'),
                has_table_privilege('app_rw', $1, 'TRUNCATE')
            "#,
        )
        .bind(table)
        .fetch_one(&pool)
        .await?;

        assert!(can_select, "app_rw must have SELECT on {table}");
        assert!(can_insert, "app_rw must have INSERT on {table}");
        assert!(!can_update, "app_rw MUST NOT have UPDATE on {table}");
        assert!(!can_delete, "app_rw MUST NOT have DELETE on {table}");
        assert!(!can_truncate, "app_rw MUST NOT have TRUNCATE on {table}");
    }

    // Verify `begin_financial_tx` sets bounded lock_timeout and statement_timeout
    let mut tx = begin_financial_tx(&pool, 3_000, 10_000).await?;
    let (lock_timeout,): (String,) = sqlx::query_as("SHOW lock_timeout")
        .fetch_one(&mut *tx)
        .await?;
    let (stmt_timeout,): (String,) = sqlx::query_as("SHOW statement_timeout")
        .fetch_one(&mut *tx)
        .await?;
    assert_eq!(lock_timeout, "3s");
    assert_eq!(stmt_timeout, "10s");
    tx.rollback().await?;

    Ok(())
}

/// Test #9: Verify remaining wallet CHECK branches (`USER_HOLD`/`USER_POCKET` non-negative,
/// `SYSTEM_*` contra negative allowed, `chk_wallet_owner_matches_class`), pool-level default
/// session timeouts, fail-closed `begin_financial_tx(0, ...)`, and scoped `idempotency_keys`.
#[tokio::test]
async fn test_09_wallet_checks_pool_timeouts_and_idempotency_keys_scope()
-> Result<(), Box<dyn Error>> {
    let pool = connect_test_pool().await?;
    let user_a = insert_test_user(&pool, "t9a").await?;
    let user_b = insert_test_user(&pool, "t9b").await?;

    // 1. USER_HOLD and USER_POCKET MUST reject negative balance_minor
    for class in ["USER_HOLD", "USER_POCKET"] {
        let err = sqlx::query(
            r#"
            INSERT INTO wallets (id, user_id, account_class, shard_key, currency, label, balance_minor)
            VALUES ($1, $2, $3, 0, 'IDR', 'Neg Check', -100)
            "#,
        )
        .bind(Uuid::now_v7())
        .bind(user_a)
        .bind(class)
        .execute(&pool)
        .await
        .err()
        .ok_or_else(|| format!("expected negative {class} balance to fail CHECK"))?;
        assert_eq!(extract_sqlstate(&err).as_deref(), Some("23514"));
    }

    // 2. chk_wallet_owner_matches_class: USER_* with NULL user_id MUST fail; SYSTEM_* with non-NULL user_id MUST fail
    let orphan_user_wallet_err = sqlx::query(
        r#"
        INSERT INTO wallets (id, user_id, account_class, shard_key, currency, label)
        VALUES ($1, NULL, 'USER_AVAILABLE', 0, 'IDR', 'Orphan User Wallet')
        "#,
    )
    .bind(Uuid::now_v7())
    .execute(&pool)
    .await
    .err()
    .ok_or("expected USER_AVAILABLE with NULL user_id to fail CHECK")?;
    assert_eq!(
        extract_sqlstate(&orphan_user_wallet_err).as_deref(),
        Some("23514")
    );
    if let Some(db_err) = orphan_user_wallet_err.as_database_error() {
        assert_eq!(db_err.constraint(), Some("chk_wallet_owner_matches_class"));
    }

    let owned_system_wallet_err = sqlx::query(
        r#"
        INSERT INTO wallets (id, user_id, account_class, shard_key, currency, label)
        VALUES ($1, $2, 'SYSTEM_FX', 0, 'IDR', 'Owned System Wallet')
        "#,
    )
    .bind(Uuid::now_v7())
    .bind(user_a)
    .execute(&pool)
    .await
    .err()
    .ok_or("expected SYSTEM_FX with non-NULL user_id to fail CHECK")?;
    assert_eq!(
        extract_sqlstate(&owned_system_wallet_err).as_deref(),
        Some("23514")
    );
    if let Some(db_err) = owned_system_wallet_err.as_database_error() {
        assert_eq!(db_err.constraint(), Some("chk_wallet_owner_matches_class"));
    }

    // 3. SYSTEM_* clearing account MUST allow negative contra balance (rolled back so seeded data stays untouched)
    let mut tx_sys = begin_financial_tx(&pool, 3_000, 10_000).await?;
    sqlx::query(
        r#"
        UPDATE wallets
        SET balance_minor = -500000
        WHERE user_id IS NULL AND account_class = 'SYSTEM_DEPOSIT' AND currency = 'IDR' AND shard_key = 0
        "#,
    )
    .execute(&mut *tx_sys)
    .await?;
    tx_sys.rollback().await?;

    // 4. Pool-level session defaults (WITHOUT begin_financial_tx) MUST enforce INV-06 timeouts
    let (pool_lock,): (String,) = sqlx::query_as("SHOW lock_timeout").fetch_one(&pool).await?;
    let (pool_stmt,): (String,) = sqlx::query_as("SHOW statement_timeout")
        .fetch_one(&pool)
        .await?;
    let (pool_idle,): (String,) = sqlx::query_as("SHOW idle_in_transaction_session_timeout")
        .fetch_one(&pool)
        .await?;
    assert_eq!(pool_lock, "3s");
    assert_eq!(pool_stmt, "10s");
    assert_eq!(pool_idle, "30s");

    // 5. begin_financial_tx MUST reject zero and > i32::MAX ms timeouts fail-closed
    assert!(begin_financial_tx(&pool, 0, 10_000).await.is_err());
    assert!(begin_financial_tx(&pool, 3_000, 0).await.is_err());
    assert!(
        begin_financial_tx(&pool, (i32::MAX as u64) + 1, 10_000)
            .await
            .is_err()
    );
    assert!(
        begin_financial_tx(&pool, 3_000, (i32::MAX as u64) + 1)
            .await
            .is_err()
    );

    // 6. idempotency_keys table MUST scope PRIMARY KEY strictly to (user_id, key)
    let shared_key = format!("idem-table-key-{}", Uuid::now_v7().simple());
    for uid in [user_a, user_b] {
        sqlx::query(
            r#"
            INSERT INTO idempotency_keys (
                user_id, key, http_method, http_path, request_hash,
                status, locked_until, expires_at
            )
            VALUES ($1, $2, 'POST', '/api/v1/transfers', 'sha256_stub', 'IN_PROGRESS', NOW() + INTERVAL '30 seconds', NOW() + INTERVAL '24 hours')
            "#,
        )
        .bind(uid)
        .bind(&shared_key)
        .execute(&pool)
        .await?;
    }

    let dup_idem_err = sqlx::query(
        r#"
        INSERT INTO idempotency_keys (
            user_id, key, http_method, http_path, request_hash,
            status, locked_until, expires_at
        )
        VALUES ($1, $2, 'POST', '/api/v1/transfers', 'sha256_stub', 'IN_PROGRESS', NOW() + INTERVAL '30 seconds', NOW() + INTERVAL '24 hours')
        "#,
    )
    .bind(user_a)
    .bind(&shared_key)
    .execute(&pool)
    .await
    .err()
    .ok_or("expected duplicate (user_id, key) in idempotency_keys to fail PK")?;
    assert_eq!(extract_sqlstate(&dup_idem_err).as_deref(), Some("23505"));

    Ok(())
}
