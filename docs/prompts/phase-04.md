# PHASE 04 — Advanced Fintech Modules (Pockets, QR Pay, Split Bill, Scheduled Transfers, Virtual Card) & Fraud Engine

[READ_FIRST]
- AGENTS.md
- docs/architecture/01-system-architecture.md (Section 4)
- docs/db-schema/02-database-schema.md (Migrations 0004 & 0005)
- docs/security/03-security-and-audit-spec.md (Section 3 — Fraud & Velocity Engine)
- docs/api/05-api-and-event-contracts.md (Section 2E & 2F)

[OBJECTIVE]
Implement all 5 advanced fintech domain modules on top of `LedgerPostingService` and `HoldService`, plus the synchronous Rule-Based Fraud & Velocity Engine.

[DELIVERABLES]
1. Rule-Based Fraud & Velocity Engine (`crates/application/src/risk/`):
   - Seed default rules in `risk_rules`: `VEL_TX_BURST`, `AMT_NEW_DEVICE_HIGH`, `AMT_NEAR_DAILY_LIMIT`, `CARD_DECLINE_SPREE`, `KYC_DUPLICATE_NIK`.
   - Synchronous pre-transaction evaluator (`RiskEngine::evaluate`) returning `Allow | Flag | StepUpRequired | Block | Freeze`.
   - Writes `risk_cases` on an independent DB connection (so blocked transactions still record the risk case!) and emits `outbox_events` alert.
   - Integrate `RiskEngine` into P2P Transfer, Withdraw, QR Pay, Split Bill Pay, and Virtual Card Auth.
2. Pockets / Kantong Tabungan (`USER_POCKET`):
   - `POST /api/v1/pockets` (enforces `kyc_tiers.pockets_max_count`).
   - `PATCH /api/v1/pockets/:id` (label, target, icon, color, `is_locked`).
   - `POST /api/v1/pockets/move` (instant double-entry `USER_AVAILABLE <-> USER_POCKET`; blocks outflow from pocket if `is_locked == true` with `403 POCKET_LOCKED`).
3. QR Pay & Dynamic Payment Links:
   - `POST /api/v1/qr` (static or dynamic amount; generates `nonce` + HMAC-SHA256 signed payload string).
   - `POST /api/v1/qr/resolve` (verifies HMAC signature, status `ACTIVE`, expiry, `use_count < max_uses`; returns masked creator & amount).
   - `POST /api/v1/qr/pay` (PIN/Biometric + `Idempotency-Key`; locks `qr_payment_requests FOR UPDATE`, prevents double-pay on dynamic QR / `max_uses`, executes atomic transfer via `LedgerPostingService`).
4. Split Bill & Request Money:
   - `POST /api/v1/split-bills` (validates sum of participant shares == `total_amount_minor`, creates `split_bills` + `split_bill_participants`).
   - `GET /api/v1/split-bills` (returns bills where user is creator OR participant).
   - `POST /api/v1/split-bills/:id/pay` (locks participant & parent bill rows, executes atomic transfer to creator's `target_wallet_id`, transitions participant `PENDING -> PAID`, updates `collected_amount_minor` and parent status `OPEN -> PARTIALLY_PAID -> COMPLETED`, emits `split_bill.updated`).
5. Scheduled & Recurring Transfers (API & Domain State Machine):
   - `POST /api/v1/scheduled-transfers` (PIN/Biometric verified at creation; validates `source != recipient`, schedule type `ONCE|DAILY|WEEKLY|MONTHLY`).
   - `PATCH /api/v1/scheduled-transfers/:id` (`ACTIVE`, `PAUSED`, `CANCELLED`).
   - Domain execution function `ScheduledTransferService::execute_due_run` (invoked by `crates/worker` in Phase 5, unit/integration tested here) using deterministic idempotency key `sched:{id}:run:{run_number}`.
6. Virtual Cards & Merchant Auth-Capture (`HoldService` reuse):
   - `POST /api/v1/cards` (checks `kyc_tiers.virtual_card_allowed`, generates Luhn-valid virtual PAN, encrypts PAN with AES-256-GCM + `user_id` AAD, hashes CVV, stores `pan_last4` + `card_token`).
   - `GET /api/v1/cards`, `PATCH /api/v1/cards/:id/controls` (freeze, limits, online/international toggles).
   - `POST /api/v1/cards/:id/reveal` (requires Biometric or PIN; decrypts PAN ephemerally, logs `CARD_PAN_REVEALED` in `audit_logs`).
   - `POST /webhooks/card-network` (HMAC verified + `webhook_inbox` dedup):
     - `CARD_AUTH`: validates card `ACTIVE`, spend limits (per-tx/daily/monthly), MCC/online flags, Risk Engine (`CARD_DECLINE_SPREE` auto-freezes card!) -> calls `HoldService::authorize_hold` (`CARD_HOLD`).
     - `CARD_CAPTURE`: calls `HoldService::settle_hold` (`CARD_CAPTURE` -> `SYSTEM_CARD_SETTLEMENT_SHARD_x`).
     - `CARD_VOID`: calls `HoldService::release_hold` (`CARD_VOID` -> returns funds to `USER_AVAILABLE`).
   - Extend `crates/mock-gateway` with card merchant auth/capture/void simulation endpoints.
7. Comprehensive Integration Tests for all 5 modules + Fraud Rules:
   - Locked pocket withdrawal blocked (`POCKET_LOCKED`).
   - Dynamic QR concurrent double-pay (10 parallel payers -> strictly 1 succeeds, 9 fail `QR_ALREADY_USED`).
   - Split bill concurrent partial & final payments -> exact `collected_amount_minor` and `COMPLETED` transition.
   - Virtual card auth -> capture and auth -> void flows + 3 rapid declines triggering `CARD_DECLINE_SPREE` auto-freeze + risk case.
   - New device high-amount transfer blocked by `AMT_NEW_DEVICE_HIGH` and persisted to `risk_cases`.

[GUARDRAILS]
- Zero direct balance updates outside `LedgerPostingService` / `HoldService`.
- Never return decrypted PAN/CVV in `GET /api/v1/cards`, logs, or outbox payloads.
- Always update `utoipa` OpenAPI definitions for every new endpoint.

[VERIFICATION_COMMANDS]
- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace`
- `cargo run -p api -- --export-openapi backend/openapi.json`

[PHASE_SELF_AUDIT_CHECKLIST]
1. Did concurrent QR pay and Split Bill pay tests prove zero race conditions?
2. Does Virtual Card Auth-Capture-Void cleanly reuse `HoldService` & `USER_HOLD` with zero-sum ledger entries?
3. Are blocked fraud attempts still recorded in `risk_cases` and `audit_logs` via independent DB tx?
4. Are all PAN values encrypted at rest with AAD and never exposed in logs?
