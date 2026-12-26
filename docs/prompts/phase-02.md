# PHASE 02 — Identity, Hybrid Auth, PASETO v4, Biometric Signing, Lua Rate Limiter & Tamper-Evident Audit

[READ_FIRST]
- AGENTS.md
- docs/security/03-security-and-audit-spec.md
- docs/api/05-api-and-event-contracts.md (Sections 1 & 2B)

[OBJECTIVE]
Implement the complete zero-trust Identity, Device Security, Cryptography, Rate Limiting, and Tamper-Evident Audit layers.

[DELIVERABLES]
1. Cryptography & PII Module (`crates/infrastructure/src/security/`):
   - `PasswordHasher` & `PinHasher`: HMAC-SHA256 server-side pepper (separate keys for password vs PIN) -> Argon2id (64 MiB, 3 iters) executed via `tokio::task::spawn_blocking` gated by a global bounded `tokio::sync::Semaphore` (configurable, default 8 permits).
   - `PiiCipher`: AES-256-GCM encryption/decryption with 96-bit random nonce + AAD (`user_id`), plus `blind_index(HMAC-SHA256)` for `phone_hash` / `id_number_hash`.
   - `PasetoService`: PASETO v4 (`v4.local`) short-lived access tokens (10 min) with claims `{ jti, sub, did, iat, exp, scope }`.
   - `BiometricVerifier`: Verify `ED25519` and `ES256` (P-256) signatures against `user_devices.biometric_pubkey_pem` using single-use Redis challenges (`GETDEL`, 60s TTL, bound to action+recipient+amount+currency).
   - `SecretString` wrapping on ALL passwords, PINs, OTP codes, refresh tokens, and peppers.
2. Redis Atomic Rate Limiter & Instant Revocation (`crates/infrastructure/src/redis/`):
   - Lua script atomic sliding-window / token-bucket limiter keyed by multi-dimensional tuples (`user_id`, `device_id`, `email_hash`, `trusted_ip`).
   - `TrustedProxy` extractor (only reads `X-Forwarded-For` when peer IP matches `TRUSTED_PROXY_CIDRS`).
   - Explicit **Fail-Closed** middleware returning `503 SERVICE_UNAVAILABLE_FAIL_CLOSED` on Auth & Financial endpoints when Redis is unreachable.
   - Instant revocation checks in auth middleware: `revoked:jti:{jti}` and `user:valid_after:{user_id}`.
3. Independent Security Transaction Helper & Tamper-Evident Audit Logger:
   - Dedicated helper committing `pin_failed_attempts`, `login_failed_attempts`, and failure `audit_logs` on an independent pool connection (NEVER shares caller's rollback-able financial tx).
   - `AuditLogger` computing `entry_hash = SHA256(prev_hash || chain_seq || actor_type || actor_id || action || resource_id || canonical_metadata || created_at_rfc3339)` safely serialized so concurrent writes never fork the hash chain.
4. Auth, OTP, Device & Biometric Endpoints (`crates/api` + `crates/application`):
   - `POST /api/v1/auth/register` (Email + Phone + Password + Handle -> creates `users`, `USER_AVAILABLE` IDR, `USER_HOLD` IDR, `user_devices`, issues mock OTP challenge).
   - `POST /api/v1/auth/otp/request`, `POST /api/v1/auth/otp/verify`.
   - `POST /api/v1/auth/login` (generic error message anti-enumeration; atomic login lockout).
   - `POST /api/v1/auth/refresh` (strict rotation; reuse of revoked token revokes entire `family_id`, bumps `users.tokens_valid_after`, updates Redis, writes CRITICAL audit log).
   - `POST /api/v1/auth/logout` (blacklists `jti` in Redis + revokes refresh token).
   - `PUT /api/v1/auth/pin`, `GET /api/v1/devices`, `DELETE /api/v1/devices/:id`.
   - `POST /api/v1/devices/:id/biometric`, `POST /api/v1/auth/biometric-challenge`.
   - Register all DTOs & routes in `utoipa` OpenAPI schema.
5. Security Integration Tests:
   - Refresh token reuse detection -> revokes family + existing access token immediately rejected (`401 TOKEN_REVOKED`).
   - Parallel PIN brute-force test (20 concurrent wrong PIN requests via `tokio::join!`) -> locks cleanly at attempt 5 without race bypass, even when surrounding business tx rolls back.
   - Biometric challenge replay & parameter-tamper test (signed for amount A, submitted for amount B -> rejected `403 BIOMETRIC_INVALID`).
   - Redis failure simulation on `/auth/login` -> verifies Fail-Closed `503`.
   - Audit log hash-chain verification test across 50 concurrent audit writes -> zero broken links.

[GUARDRAILS]
- NEVER log raw passwords, PINs, OTPs, or tokens at any tracing level.
- Compare HMAC/OTP hashes strictly via `subtle::ConstantTimeEq`.
- Document WHY server-side pepper + bounded Argon2id semaphore + independent lockout tx are implemented.

[VERIFICATION_COMMANDS]
- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace`
- `cargo run -p api -- --export-openapi backend/openapi.json`

[PHASE_SELF_AUDIT_CHECKLIST]
1. Does logout immediately invalidate the 10-min access token via Redis?
2. Does parallel wrong-PIN hammering reliably lock at attempt 5?
3. Does audit hash-chain remain 100% linear and valid under parallel requests?
4. Are zero secrets printed when running with `RUST_LOG=debug`?
