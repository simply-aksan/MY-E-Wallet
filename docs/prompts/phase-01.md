# PHASE 01 — Cargo Workspace, Definitive PostgreSQL Schema, Infra Stack & CI Audit Gate

[READ_FIRST]
- AGENTS.md
- docs/architecture/01-system-architecture.md
- docs/db-schema/02-database-schema.md

[OBJECTIVE]
Bootstrap the complete Rust Edition 2024 Cargo Workspace, local full-stack Docker infrastructure, all 7 authoritative SQLx PostgreSQL migrations (including immutability & deferred zero-sum triggers and 64 sharded IDR system wallets), strict config/error/telemetry foundations, health/readiness endpoints, OpenAPI export scaffold, and GitHub Actions CI security gates.

[DELIVERABLES]
1. `backend/Cargo.toml` (Cargo Workspace) with 6 crates and strict acyclic dependencies:
   - `crates/domain` (ZERO deps on axum/sqlx/redis; contains `MinorUnits(i64)`, `PositiveAmount(i64)`, `Currency`, domain error enum, repository traits)
   - `crates/application` (depends ONLY on `domain`)
   - `crates/infrastructure` (SQLx PG pool with `lock_timeout`/`statement_timeout` defaults, Redis pool, MinIO client config, OpenTelemetry/tracing JSON setup)
   - `crates/api` (Axum binary with `/health`, `/ready`, `/metrics`, `/api/v1/app/config`, `utoipa` OpenAPI JSON export CLI flag `--export-openapi`, graceful shutdown)
   - `crates/worker` (Worker binary entrypoint with graceful shutdown)
   - `crates/mock-gateway` (Simulator binary entrypoint with `/health`)
   - Every crate root MUST declare `#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]`.
2. `backend/migrations/0001..0007_*.sql` matching `docs/db-schema/02-database-schema.md` verbatim:
   - All 27 tables, CHECK constraints, partial unique indexes (`uq_wallets_user_primary`, `uq_wallets_system_shard`, `uq_transactions_user_idempotency`), `chk_maker_checker_distinct`.
   - `fn_forbid_mutation()` triggers on `ledger_entries` and `audit_logs`.
   - `fn_verify_double_entry_balance()` DEFERRABLE INITIALLY DEFERRED trigger on `ledger_entries`.
   - Seed `kyc_tiers` (3 tiers) and 64 sharded IDR system wallets (`16 shards x 4 classes`: `SYSTEM_DEPOSIT`, `SYSTEM_WITHDRAW`, `SYSTEM_FEE_REVENUE`, `SYSTEM_CARD_SETTLEMENT`).
   - Least-privilege DB role `app_rw` (no UPDATE/DELETE on `ledger_entries` & `audit_logs`).
3. `docker-compose.yml` + `infra/` configs:
   - PostgreSQL 16, Redis 7, MinIO (+ bucket init `kyc-vault`), Prometheus, Grafana (provisioned datasource), Tempo.
   - `.env.example` (strictly documented, zero real secrets committed).
4. `backend/deny.toml` + `.github/workflows/ci-audit.yml`:
   - Runs `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `sqlx migrate run`, `cargo test --workspace`, `cargo audit`, `cargo deny check`.
5. Database Invariant Smoke Tests (`backend/crates/infrastructure/tests/db_invariants_test.rs`):
   - Test #1: Attempting `UPDATE` or `DELETE` on `ledger_entries` MUST fail with SQLSTATE `42501`.
   - Test #2: Attempting `UPDATE` or `DELETE` on `audit_logs` MUST fail with SQLSTATE `42501`.
   - Test #3: Committing unbalanced `ledger_entries` (DEBIT != CREDIT) MUST fail on `COMMIT` with SQLSTATE `23514`.
   - Test #4: Inserting `USER_AVAILABLE` with negative `balance_minor` MUST fail CHECK constraint.
   - Test #5: Inserting `approval_requests` where `maker_admin_id == checker_admin_id` MUST fail CHECK constraint.
   - Test #6: Two different users using the SAME `idempotency_key` in `transactions` MUST succeed (confirming scoped uniqueness!).
   - Test #7: Confirm all 64 IDR system shards exist and duplicate system shard insert fails.

[GUARDRAILS]
- Do NOT use floats anywhere in `MinorUnits` or money types.
- Do NOT weaken, defer removal of, or comment out any PostgreSQL trigger or constraint.
- Wrap all secrets in `config.rs` using `secrecy::SecretString`.
- Add concise doc-comments on `MinorUnits` checked math and PostgreSQL triggers explaining WHY they exist.

[VERIFICATION_COMMANDS]
- `docker compose up -d postgres redis minio`
- `sqlx migrate run`
- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace`
- `cargo audit`
- `cargo deny check`

[PHASE_SELF_AUDIT_CHECKLIST]
Before reporting completion, verify and include output evidence for:
1. Are ALL 27 tables, partial indexes, and triggers live in PostgreSQL?
2. Did all 7 DB invariant smoke tests PASS against a real PostgreSQL instance?
3. Are there ZERO `.unwrap()` / `.expect()` calls across `crates/*/src/**`?
4. Does `GET /ready` verify live connectivity to PostgreSQL, Redis, and MinIO?
