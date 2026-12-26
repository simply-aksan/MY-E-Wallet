# PHASE 05 — Rust Workers, Realtime SSE, e-KYC AES-GCM Vault, Cashflow Analytics & Admin Maker-Checker

[READ_FIRST]
- AGENTS.md
- docs/architecture/01-system-architecture.md (Sections 2 & 4)
- docs/db-schema/02-database-schema.md (Migrations 0005 & 0006)
- docs/security/03-security-and-audit-spec.md (Sections 2.4 & 5)
- docs/api/05-api-and-event-contracts.md (Sections 2C, 2F, 2G, 4)

[OBJECTIVE]
Implement the full asynchronous `crates/worker` runtime (Outbox Relay -> Redis Pub/Sub & Push stub, Scheduled Transfer Runner, Hold/QR/Split-Bill Expiry Sweeper, Ledger Reconciliation & Audit Hash-Chain Verifier), the SSE Real-Time Gateway, Encrypted e-KYC Vault (MinIO + AES-256-GCM), Cashflow Analytics API, and the RBAC + Maker-Checker Admin Backoffice API.

[DELIVERABLES]
1. Background Worker Runtime (`crates/worker`):
   - **Outbox Relay Worker:** Polls `outbox_events` via `SELECT ... FOR UPDATE SKIP LOCKED`, publishes to Redis Pub/Sub channel `user_events:{user_id}` and invokes `PushNotificationProvider` trait (FCM/APNs mock/real adapter). Exponential backoff on failure; transitions to `DEAD` after `max_retries`.
   - **Scheduled Transfer Worker:** Polls `scheduled_transfers` due (`FOR UPDATE SKIP LOCKED`), invokes `ScheduledTransferService::execute_due_run`, handles insufficient-funds retry + push alert.
   - **Expiry Sweeper Worker:** Releases expired `ACTIVE` holds (`HoldService::release_hold` -> `EXPIRED`), marks expired `qr_payment_requests`, `split_bills`, `payment_orders`, and cleans expired `idempotency_keys`.
   - **Reconciliation & Audit Verifier Worker:** Runs periodically and on-demand:
     1. Checks global `SUM(CREDIT) - SUM(DEBIT) == 0` across `ledger_entries`.
     2. Checks EVERY wallet: `wallets.balance_minor == SUM(ledger_entries net)` -> records `WALLET_BALANCE_DRIFT` in `reconciliation_discrepancies` if any mismatch.
     3. Verifies linear `audit_logs` hash chain (`prev_hash -> entry_hash`) -> records `AUDIT_CHAIN_BROKEN` if tampered.
     4. Exports Prometheus gauges (`ewallet_reconciliation_discrepancies`, `ewallet_audit_chain_valid`).
2. Real-Time SSE Gateway (`crates/api`):
   - `GET /api/v1/events/stream` authenticated via PASETO + Redis revocation check; subscribes to Redis Pub/Sub `user_events:{user_id}`; sends keepalive comments every 15s and streams typed JSON events (`wallet.balance_updated`, `transaction.completed`, `withdraw.status_changed`, `split_bill.updated`, `card.authorization_alert`, `kyc.status_updated`).
3. e-KYC Encrypted Vault (`crates/infrastructure/src/storage/` + `crates/api`):
   - `POST /api/v1/kyc/submissions`: validates file type/size (JPEG/PNG <= 5MB), checks `KYC_DUPLICATE_NIK` via blind index `id_number_hash`, generates random 256-bit DEK, encrypts KTP & selfie bytes with AES-256-GCM before uploading to MinIO bucket `kyc-vault`, encrypts DEK with KEK (`PII_MASTER_KEY`), saves `kyc_submissions` (`PENDING`).
   - `GET /api/v1/kyc/status`: returns submission status + current tier limits.
4. Cashflow Analytics API:
   - `GET /api/v1/analytics/cashflow?period=7d|30d|90d`: returns total inflow, total outflow, net flow, daily series (for mobile spline chart), and spending breakdown by `category` — strictly scoped to authenticated user's wallets.
5. Admin Backoffice API (`/api/v1/admin/*`):
   - Admin Auth: `POST /api/v1/admin/auth/login` verifying Argon2id password + **TOTP 6-digit (`totp-rs`)** -> sets `HttpOnly; Secure; SameSite=Strict` PASETO admin cookie + CSRF token.
   - RBAC middleware enforcing roles (`SUPER_ADMIN`, `COMPLIANCE_OFFICER`, `FINOPS_MAKER`, `FINOPS_CHECKER`, `RISK_ANALYST`).
   - KYC Review: `GET /api/v1/admin/kyc/queue`, `GET /api/v1/admin/kyc/:id/document/:kind` (ephemeral AES-GCM decrypt stream + mandatory `audit_logs` entry `ADMIN_VIEWED_KYC_DOC`).
   - **Maker-Checker Governance:**
     - `POST /api/v1/admin/approvals` (Maker creates request for `KYC_APPROVE`, `KYC_REJECT`, `WALLET_FREEZE`, `WALLET_UNFREEZE`, `MANUAL_ADJUSTMENT`, `RISK_RULE_UPDATE`).
     - `POST /api/v1/admin/approvals/:id/decide` (Checker approves/rejects; enforces `maker_admin_id != checker_admin_id` in both application & DB; on `APPROVED`, atomically applies the target change — e.g., upgrades `users.kyc_tier`, freezes wallet, or posts balanced `ADJUSTMENT` ledger entry!).
   - Risk Cases & Reconciliation: `GET /api/v1/admin/risk-cases`, `PATCH /api/v1/admin/risk-cases/:id`, `GET /api/v1/admin/reconciliation/latest`, `POST /api/v1/admin/reconciliation/run`, `GET /api/v1/admin/audit-logs`.
6. Integration Tests:
   - End-to-end Outbox -> Worker -> Redis Pub/Sub -> SSE delivery test.
   - e-KYC upload -> verify raw MinIO object is encrypted ciphertext (not readable PNG/JPEG) -> admin authorized stream decrypts back to exact original bytes + writes `audit_logs`.
   - Maker-Checker test: Admin A cannot approve own request (`403 MAKER_CHECKER_SELF_APPROVAL` + DB constraint); Admin B approval atomically upgrades KYC tier & emits `kyc.status_updated`.
   - Reconciliation test: clean ledger returns `CLEAN` + `audit_chain_valid = true`.

[GUARDRAILS]
- NEVER store plaintext KYC images in MinIO or temp disk files. Encrypt/decrypt in-memory streams with bounded size limits.
- Every admin action MUST write a tamper-evident `audit_logs` record with `actor_type = 'ADMIN'`.

[VERIFICATION_COMMANDS]
- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace`
- `cargo run -p api -- --export-openapi backend/openapi.json`

[PHASE_SELF_AUDIT_CHECKLIST]
1. Does `crates/worker` safely handle parallel worker instances (`FOR UPDATE SKIP LOCKED`) without duplicate execution?
2. Is MinIO object content proven to be encrypted AES-256-GCM ciphertext?
3. Does Reconciliation verify BOTH global zero-sum, per-wallet balance drift, AND audit hash-chain integrity?
4. Is `backend/openapi.json` complete and valid OpenAPI 3.1 covering both User & Admin APIs?
