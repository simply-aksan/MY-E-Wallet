# PHASE 03 — Core Double-Entry Ledger, Sharded Clearing, Two-Phase Hold, Idempotency, Outbox & Mock Gateway

[READ_FIRST]
- AGENTS.md
- docs/architecture/01-system-architecture.md (Sections 2 & 4)
- docs/db-schema/02-database-schema.md (Migrations 0002, 0003, 0006)
- docs/api/05-api-and-event-contracts.md (Sections 2C, 2D, 3, 4)

[OBJECTIVE]
Build the core ACID financial engine: Double-Entry Ledger posting service, deterministic wallet locking (`id ASC`), 16-shard clearing routing, unified Two-Phase Hold engine (`USER_AVAILABLE <-> USER_HOLD`), Scoped Idempotency engine, Transactional Outbox writer, and the built-in `mock-gateway` with real HMAC-SHA256 webhooks for Deposit & Withdraw.

[DELIVERABLES]
1. Core Ledger Engine (`crates/application/src/ledger/` + `crates/infrastructure/src/repositories/ledger_repo.rs`):
   - `LedgerPostingService::post(tx, PostingRequest)` — single choke point for ALL money movement in the entire platform!
   - Enforces:
     - `SET LOCAL lock_timeout = '3s'`, `SET LOCAL statement_timeout = '10s'`.
     - Rejects self-transfer (`from == to`) and zero/negative amounts.
     - Validates wallet status (`ACTIVE`, not `FROZEN`/`CLOSED`) and `kyc_tiers` balance/tx/daily/monthly limits.
     - Locks all involved wallets via `SELECT ... FOR UPDATE ORDER BY id ASC`.
     - Computes new balances with `checked_add`/`checked_sub`, increments `last_seq`, inserts `transactions` + `ledger_entries` (with `wallet_seq` & `balance_after`) + `outbox_events` in ONE transaction.
   - Deterministic shard helper: `system_shard_for(user_id) -> (blake3(user_id.as_bytes())[0] % 16) as i16`.
   - Fee calculator supporting multi-leg entries (DEBIT sender `amount + fee`, CREDIT receiver `amount`, CREDIT `SYSTEM_FEE_REVENUE_SHARD_x` `fee`).
2. Unified Two-Phase Hold Service (`HoldService`):
   - `authorize_hold`: DEBIT `USER_AVAILABLE` -> CREDIT `USER_HOLD`, creates `holds` (`ACTIVE`).
   - `settle_hold`: Locks `holds` (`FOR UPDATE`), verifies `ACTIVE`, posts `DEBIT USER_HOLD -> CREDIT SYSTEM_*_SHARD (+ FEE_SHARD)` linked via `parent_transaction_id`, marks `SETTLED`.
   - `release_hold`: Locks `holds` (`FOR UPDATE`), verifies `ACTIVE`, posts `DEBIT USER_HOLD -> CREDIT USER_AVAILABLE` linked via `parent_transaction_id`, marks `RELEASED` or `EXPIRED`.
3. Scoped Idempotency Engine (`IdempotencyService`):
   - Canonicalizes JSON payload excluding `pin` field; hashes `METHOD || PATH || canonical_json`.
   - Handles `IN_PROGRESS` lease (`locked_until`), duplicate hit (returns cached `response_code` + `response_body`), payload mismatch (`409 IDEMPOTENCY_CONFLICT`), and ensures 401/403/PIN-invalid/validation failures do NOT lock the key.
4. Built-in Rust Mock Payment Gateway (`crates/mock-gateway`):
   - Exposes endpoints to create Deposit Intent & Withdraw Payout + admin/test chaos endpoints (`delay_ms`, `force_fail`, `duplicate_webhook_count`, `out_of_order`).
   - Signs outgoing webhooks using `v1=<hex(HMAC-SHA256(secret, "{ts}.{raw_body}"))>` with `X-Webhook-Id` & `X-Webhook-Timestamp`.
5. Core Payment & Wallet Endpoints (`crates/api`):
   - `GET /api/v1/wallets/me`
   - `GET /api/v1/wallets/:id/ledger` (strict keyset cursor pagination on `wallet_seq`)
   - `GET /api/v1/transactions/:public_ref/receipt`
   - `POST /api/v1/deposits` -> calls `PaymentProvider` trait (`MockGatewayClient`)
   - `POST /api/v1/transfers/inquiry` (by `@handle` or `account_number`, masked display name `B*** S******`)
   - `POST /api/v1/transfers` (PIN or Biometric + `Idempotency-Key`)
   - `POST /api/v1/withdrawals` (PIN or Biometric + `Idempotency-Key` -> creates `WITHDRAW_HOLD` + `payment_orders`)
   - `POST /webhooks/payment` (constant-time HMAC verify + ±300s timestamp window + `webhook_inbox` dedup -> triggers `TOPUP` or `WITHDRAW_SETTLE`/`WITHDRAW_RELEASE`).
6. Concurrency & Integrity Tests:
   - 30 concurrent transfers from 1 wallet (`tokio::join!`) -> balance never negative, total debit == credit.
   - Concurrent A->B and B->A transfers -> 0 deadlocks.
   - 30 concurrent top-ups across different users -> distributed across shards, 0 errors.
   - Duplicate & tampered HMAC webhook tests -> duplicate ignored idempotently; tampered rejected 401.
   - Withdraw hold -> fail webhook -> release verifies funds returned via reversal tx (zero deleted rows).
   - Idempotency replay + conflict + wrong-PIN-retry tests.

[GUARDRAILS]
- ALL balance mutations MUST pass through `LedgerPostingService`. ZERO ad-hoc `UPDATE wallets SET balance_minor = ...` anywhere else in the codebase.
- NEVER make outbound HTTP calls to `mock-gateway` while holding an open PostgreSQL transaction!

[VERIFICATION_COMMANDS]
- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace`
- `cargo run -p api -- --export-openapi backend/openapi.json`

[PHASE_SELF_AUDIT_CHECKLIST]
1. Is `LedgerPostingService` the ONLY place that mutates `wallets.balance_minor`?
2. Are outbound calls to `mock-gateway` strictly outside DB transactions?
3. Did parallel A↔B deadlock, 30x double-spend, and duplicate webhook tests all pass?
4. Is `outbox_events` populated atomically for every completed ledger transaction?
