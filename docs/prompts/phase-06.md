# PHASE 06 — Adversarial Security Audit, Property-Based (`proptest`), Chaos, OWASP Top 10 & `k6` Load Hardening

[READ_FIRST]
- AGENTS.md
- docs/security/03-security-and-audit-spec.md (All sections, especially Section 6)

[OBJECTIVE]
Conduct an adversarial, production-grade hardening phase before building the client apps: build property-based financial invariant proofs, chaos/fault-injection tests, full OWASP API Top 10 security test suite, `k6` load/contention benchmarks, Grafana dashboards, and distroless production Dockerfiles.

[DELIVERABLES]
1. Property-Based Invariant Test Suite (`backend/tests/proptest_ledger_invariants.rs`):
   - Using `proptest` (>= 256 randomized operation sequences per run) mixing: Topup, P2P Transfer (with fee), Pocket Move, Withdraw Hold/Settle/Release, Card Auth/Capture/Void, Split Bill Pay, QR Pay, and deliberate failure injections.
   - After EVERY sequence, assert:
     - Global `SUM(CREDIT) - SUM(DEBIT) == 0`
     - Zero negative balances on any `USER_*` wallet
     - For EVERY wallet (user & system shards): `wallets.balance_minor == SUM(ledger_entries net)`
     - Strictly contiguous `wallet_seq` (`1..=last_seq`) per wallet with zero gaps or duplicates.
2. Chaos & Fault-Injection Test Suite (`backend/tests/chaos_resilience_test.rs`):
   - Simulate `idempotency_keys` stuck in `IN_PROGRESS` with expired `locked_until` -> next retry cleanly recovers instead of zombie-locking forever.
   - Simulate `mock-gateway` chaos mode: duplicate webhooks (5x parallel), out-of-order webhooks (`CARD_CAPTURE` before `CARD_AUTH`, `WITHDRAW_FAILED` after `WITHDRAW_SETTLED`) -> zero double-credit, zero corruption.
   - Simulate Redis outage -> verify Auth & Financial mutation endpoints return `503 SERVICE_UNAVAILABLE_FAIL_CLOSED`.
   - Simulate `lock_timeout` contention -> returns clean retryable `503` without panicking or corrupting DB state.
3. OWASP API Top 10 Automated Security Test Suite (`backend/tests/owasp_security_test.rs`):
   - **API1 (BOLA/IDOR):** User A attempts to read User B's wallet ledger, transaction receipt, virtual card, reveal card PAN, cancel User B's scheduled transfer, or move funds from User B's pocket -> ALL strictly rejected `403`/`404`.
   - **API2 (Broken Auth):** Expired PASETO, tampered PASETO payload, revoked `jti` after logout, refresh token reuse family wipe, biometric signature replay with altered amount, 20-parallel PIN brute-force.
   - **API3 (BOPLA / Mass Assignment):** Sending extra fields (`kyc_tier: "TIER_2_FULL"`, `account_status: "ACTIVE"`, `balance_minor: 999999999`) in register/update payloads MUST be rejected or ignored safely (`#[serde(deny_unknown_fields)]` on critical DTOs).
   - **API4 (Unrestricted Resource Consumption):** Oversized JSON body (> limit), oversized KYC image (> 5MB), Argon2id parallel flood (verifies semaphore bounds memory/concurrency cleanly), rate-limit burst verification.
   - **API5 (Broken Function Level Auth):** Regular user token calling `/api/v1/admin/*` -> `403`; `FINOPS_MAKER` approving own request -> `403`; `RISK_ANALYST` trying to decrypt e-KYC docs -> `403`.
   - **Webhook Security:** Tampered signature, expired timestamp (> 300s), missing headers -> all `401`.
4. Load & Contention Benchmarks (`infra/k6/`):
   - `transfer_load.js`: 100 VUs executing P2P transfers + inquiries + ledger reads; record p50/p95/p99 latency & error rate.
   - `deposit_shard_contention.js`: 100 VUs concurrent top-ups validating 16-shard clearing scalability.
   - Run against local Docker stack and trigger `reconciliation_runs` afterward to prove 0 drift under load!
5. Production Packaging & Observability (`infra/`):
   - Multi-stage distroless Dockerfiles (`infra/docker/Dockerfile.api`, `Dockerfile.worker`, `Dockerfile.mock-gateway`) running as non-root user.
   - Pre-built Grafana dashboard JSON (`infra/grafana/dashboards/aurelia-finops.json`) visualizing HTTP p95 latency, DB pool saturation, Redis rate-limit rejections, PIN failure spikes, Risk Cases opened, Outbox lag, and Reconciliation drift/audit-chain status.

[GUARDRAILS]
- Fix EVERY discovered bug or security flaw in the codebase immediately and add a permanent regression test for it.
- Do NOT relax thresholds just to make benchmarks or security tests pass.

[VERIFICATION_COMMANDS]
- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace -- --nocapture`
- `cargo audit`
- `cargo deny check`
- `docker build -f infra/docker/Dockerfile.api backend/`
- `k6 run infra/k6/transfer_load.js`

[PHASE_SELF_AUDIT_CHECKLIST]
Produce a written **Backend Production Readiness & Security Audit Report** in `docs/security/phase-06-audit-report.md` containing:
1. Exact `proptest`, chaos, and OWASP test counts and pass status.
2. `k6` p50/p95/p99 latency numbers + post-load Reconciliation result (`CLEAN`, `global_net_sum = 0`, `audit_chain_valid = true`).
3. `cargo audit` & `cargo deny` clean output.
4. Any residual risks or operational notes before moving to Frontend (Phase 7).
