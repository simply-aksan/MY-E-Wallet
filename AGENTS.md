# AGENTS.md — Root AI Engineering Constitution (E-Wallet & Double-Entry Ledger)

[META]
PROJECT: Aurelia Pay (Production-Grade E-Wallet & Double-Entry Financial Ledger Ecosystem)
ARCHITECTURE: Rust Modular Monolith Cargo Workspace + Flutter Mobile (iOS/Android) + Next.js Admin Backoffice + Built-in Rust Mock Payment/Card Gateway
SOURCE_OF_TRUTH:
  - Architecture & Stack: docs/architecture/01-system-architecture.md
  - Database Schema & Triggers: docs/db-schema/02-database-schema.md
  - Security, Crypto & Audit Gates: docs/security/03-security-and-audit-spec.md
  - Aesthetic Design System: docs/design/04-aesthetic-design-system.md
  - REST API, Webhook & Event Contracts: docs/api/05-api-and-event-contracts.md
  - Phase Execution Prompts: docs/prompts/README.md

[HARD_INVARIANTS — ZERO EXCEPTIONS]
INV-01 [NO_FLOATS]:
  NEVER use f32, f64, FLOAT, DOUBLE, REAL, or NUMERIC for money storage/math in core ledger.
  ALWAYS use BIGINT (PostgreSQL) and newtype MinorUnits(i64) / PositiveAmount(i64) (Rust) with checked_add / checked_sub.

INV-02 [DOUBLE_ENTRY_ZERO_SUM]:
  Every balance change MUST create 1 row in `transactions` and >= 2 rows in `ledger_entries` inside ONE ACID PostgreSQL transaction.
  PostgreSQL DEFERRABLE INITIALLY DEFERRED trigger MUST enforce SUM(CREDIT) - SUM(DEBIT) = 0 per transaction_id and uniform currency per transaction.

INV-03 [APPEND_ONLY_IMMUTABILITY]:
  `ledger_entries` and `audit_logs` are strictly INSERT-ONLY.
  Reversals/refunds MUST be new compensating transactions linked via `parent_transaction_id`.
  PostgreSQL triggers + least-privilege DB role (`app_rw`) MUST reject any UPDATE/DELETE on both tables.

INV-04 [SHARDED_CLEARING_ONLY]:
  NEVER route all users' topup/withdraw/fee entries through a single SYSTEM wallet row.
  ALWAYS select shard deterministically: `shard_key = (blake3_or_xxh3(user_id) % 16) as i16` across `SYSTEM_DEPOSIT`, `SYSTEM_WITHDRAW`, `SYSTEM_FEE_REVENUE`, `SYSTEM_CARD_SETTLEMENT`.

INV-05 [TWO_PHASE_HOLD_SETTLE]:
  Asynchronous outflows (Withdraw, Virtual Card Auth) MUST move funds via double-entry:
    Phase 1 (Authorize): DEBIT `USER_AVAILABLE` -> CREDIT `USER_HOLD`
    Phase 2a (Settle):   DEBIT `USER_HOLD` -> CREDIT `SYSTEM_*_SHARD` (+ `SYSTEM_FEE_REVENUE_SHARD`)
    Phase 2b (Release):  DEBIT `USER_HOLD` -> CREDIT `USER_AVAILABLE` (linked via `parent_transaction_id`)
  NEVER mutate balances without a matching hold/settle/release ledger transaction.

INV-06 [DETERMINISTIC_LOCKING_AND_SEQ]:
  REJECT self-transfer (`from_wallet_id == to_wallet_id`) before locking.
  Set `SET LOCAL lock_timeout = '3s'` and `SET LOCAL statement_timeout = '10s'` in every financial DB transaction.
  ALWAYS lock involved wallets with `SELECT ... FOR UPDATE` ordered by `id ASC`.
  ALWAYS increment `wallets.last_seq` by 1 and write `ledger_entries.wallet_seq` (`UNIQUE(wallet_id, wallet_seq)`).

INV-07 [SCOPED_IDEMPOTENCY]:
  Every financial mutation endpoint requires `Idempotency-Key`.
  Scope uniqueness strictly to `(user_id, idempotency_key)` in BOTH `idempotency_keys` and `transactions` (NEVER global unique on `idempotency_key`).
  Compute `request_hash = SHA256(HTTP_METHOD || HTTP_PATH || canonical_json_without_pin)`.
  401/403/PIN-invalid/validation errors MUST NOT permanently lock an idempotency key.
  Protect `IN_PROGRESS` rows with `locked_until` lease timeout to prevent zombie locks on crash.

INV-08 [INDEPENDENT_SECURITY_TX]:
  Incrementing `pin_failed_attempts`, `login_failed_attempts`, account lockouts, and writing failure `audit_logs` MUST commit on an independent DB connection/transaction so business rollbacks NEVER erase brute-force counters.

INV-09 [TRANSACTIONAL_OUTBOX]:
  NEVER perform network I/O (FCM/APNs, email, webhook calls, external gateway HTTP) inside an open PostgreSQL transaction holding row locks.
  Write domain events to `outbox_events` in the same DB transaction; consume asynchronously in `crates/worker` using `SELECT ... FOR UPDATE SKIP LOCKED`.

INV-10 [CRYPTO_AND_SECRET_HYGIENE]:
  - Tokens: PASETO v4 + Refresh Token Rotation bound to `device_id` + Redis instant revocation (`revoked:jti:{id}`, `user:valid_after:{uid}`).
  - Password & PIN: Argon2id + Server-Side HMAC-SHA256 Pepper, executed via `tokio::task::spawn_blocking` gated by a bounded `tokio::sync::Semaphore` (anti-OOM DoS).
  - Mobile Biometrics: Asymmetric signature verification (Ed25519 / P-256) against server-issued 60s single-use challenge bound to `(user_id, recipient, amount, currency)`. NEVER store user PIN on device.
  - PII & KYC Files: AES-256-GCM envelope encryption at rest + HMAC blind index for lookups.
  - Logs: Wrap ALL secrets/PINs/passwords/tokens in `secrecy::SecretString`. Zero secret leakage in logs or error payloads.
  - Rate Limit: Redis atomic Lua script (fail-closed on auth & financial mutations).
  - Admin Governance: Maker-Checker (`maker_admin_id != checker_admin_id`) enforced at PostgreSQL CHECK constraint level.

INV-11 [RUST_CODE_SAFETY]:
  ZERO `.unwrap()`, `.expect()`, `panic!()`, `todo!()`, or `unimplemented!()` in production crates (`crates/*/src/**`).
  Enforce `#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]` in every production crate root.
  Every critical financial/security block MUST carry a concise doc-comment explaining **WHY** the mechanism exists.

INV-12 [AESTHETICS_NON_NEGOTIABLE]:
  UI work (Flutter Mobile & Next.js Admin) MUST strictly implement `docs/design/04-aesthetic-design-system.md`:
  - Mobile: Obsidian & Champagne dark-first luxury fintech aesthetic, tabular lining numerals (`fontFeatures: [FontFeature.tabularFigures()]`), 120fps spring physics, zero generic template look.
  - Admin: Editorial Light Mode, crisp 1px borders, high tabular legibility, zero neon clutter.

[REPO_LAYOUT]
  backend/
    Cargo.toml                 # Workspace root (Rust Edition 2024)
    migrations/                # Authoritative SQLx PostgreSQL migrations
    crates/
      domain/                  # Pure entities, value objects (MinorUnits), traits, errors
      application/             # Use-cases, orchestration, fraud/velocity rules, state machines
      infrastructure/          # SQLx repos, Redis Lua scripts, MinIO/S3, crypto, telemetry
      api/                     # Axum HTTP server, OpenAPI (utoipa), SSE/WS gateway, middleware
      worker/                  # Outbox consumer, scheduled transfers, reconciliation, cleanup
      mock-gateway/            # Built-in Payment & Card-Network Simulator (real HMAC webhooks)
  mobile/                      # Flutter (Dart 3, Riverpod, Impeller, OpenAPI generated SDK)
  admin-web/                   # Next.js (App Router, TS, Tailwind v4, shadcn/ui, openapi-ts)
  infra/                       # Dockerfiles, Prometheus/Grafana/Tempo configs, k6 load scripts
  docs/                        # Authoritative architecture, DB, security, design, API & prompts

[VERIFICATION_GATES — MUST PASS BEFORE COMPLETING ANY PHASE]
1. `cargo fmt --all -- --check`
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. `sqlx migrate run` + compile-time SQL verification against live PostgreSQL
4. `cargo test --workspace` (unit + proptest + integration + concurrency + security tests)
5. `cargo audit` & `cargo deny check` (zero unaddressed high/critical advisories)
6. OpenAPI spec export check (`backend/openapi.json` stays in sync with code)
7. For Frontend phases: `flutter analyze && flutter test` (mobile) / `pnpm lint && pnpm typecheck && pnpm build` (admin-web)

[EXECUTION_PROTOCOL]
- Execute strictly ONE phase at a time following `docs/prompts/phase-XX.md`.
- NEVER skip tests, weaken DB constraints, or mock away PostgreSQL triggers to make tests pass.
- At the end of each phase, run the Phase Self-Audit Checklist and report: (a) architectural decisions made, (b) verification command outputs, (c) any discovered risks or residual debt.
