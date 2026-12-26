# 03 — Security Architecture, Cryptography & Continuous Audit Specification

## 1. Threat Model (STRIDE Fokus Fintech)

| Kategori Ancaman | Skenario Serangan Nyata | Kontrol Defensif Wajib |
| :--- | :--- | :--- |
| **Double-Spend & Race Condition** | 50 request transfer/withdraw paralel dalam 5 ms dari 1 dompet | `SELECT ... FOR UPDATE` terurut `id ASC` + `CHECK (balance_minor >= 0)` + `UNIQUE(wallet_id, wallet_seq)` + Two-Phase `USER_HOLD`. |
| **Offline Brute-Force PIN 6-Digit** | DB bocor; attacker brute-force $10^6$ PIN dengan GPU cluster | **Server-Side HMAC-SHA256 Pepper** (disimpan di KMS/env terpisah dari DB) sebelum **Argon2id** + proteksi rate-limit & atomic lockout di transaksi independen. |
| **Argon2id OOM / CPU DoS** | Attacker kirim 200 login paralel untuk menghabiskan RAM/thread server | Jalankan hashing di `tokio::task::spawn_blocking` yang dibatasi **`tokio::sync::Semaphore` (maks 8–16 slot)** + request timeout. |
| **Stolen Access / Refresh Token** | Token dicuri via MITM/malware; dipakai terus walau user sudah logout | **PASETO v4** (TTL 10 mnt) + Refresh Rotation terikat `device_id` + **Reuse Detection** (cabut seluruh `family_id`) + **Redis Instant Revocation** (`revoked:jti:{id}`, `user:valid_after:{uid}`). |
| **Fake Top-Up / Webhook Replay** | Attacker mengirim webhook `DEPOSIT_SETTLED` palsu atau mengulang webhook lama | Verifikasi **HMAC-SHA256 constant-time (`subtle`)** + toleransi timestamp ±300 dtk + primary key deduplikasi `(provider, event_id)` di `webhook_inbox`. |
| **IDOR / BOLA & Account Scraping** | User A mengakses ledger/receipt/card User B atau scraping nama via inquiry | Validasi kepemilikan eksplisit pada setiap query (`WHERE id = $1 AND user_id = $2`); masking nama di inquiry (`B*** S******`); rate limit ketat per user & device. |
| **Insider Tampering & Rogue Admin** | Admin tunggal menyetujui KYC palsu, mengubah saldo, atau menghapus audit log | **Maker-Checker** di DB (`maker_admin_id <> checker_admin_id`), Admin TOTP 2FA wajib, `audit_logs` immutable + **hash-chained** (`prev_hash -> entry_hash`). |
| **Secret Leakage in Logs** | Password/PIN/PAN kartu tercetak lewat `tracing` atau error message | Semua field sensitif memakai `secrecy::SecretString` / custom redacted `Debug`; error client memakai kode terstandar tanpa detail internal. |

---

## 2. Spesifikasi Kriptografi & Autentikasi

### 2.1 Password & PIN Hashing
1. **Pre-hash Pepper:** `peppered = HMAC-SHA256(SERVER_PEPPER_KEY, raw_secret)` (terpisah antara `PASSWORD_PEPPER` dan `PIN_PEPPER`).
2. **Argon2id Parameters (Minimum Production):**
   - Memory: `65536 KiB` (64 MiB), Iterations: `3`, Parallelism: `1` (per hash, diatur via semaphore global agar total RAM terkendali).
3. **Atomic PIN Lockout (Independent DB Connection):**
   - Salah PIN -> jalankan pada koneksi independen:
     ```sql
     UPDATE users
     SET pin_failed_attempts = pin_failed_attempts + 1,
         pin_locked_until = CASE WHEN pin_failed_attempts + 1 >= 5 THEN NOW() + INTERVAL '15 minutes' ELSE pin_locked_until END
     WHERE id = $1
     RETURNING pin_failed_attempts, pin_locked_until;
     ```
   - Sukses PIN -> reset `pin_failed_attempts = 0, pin_locked_until = NULL`.

### 2.2 PASETO v4 & Instant Revocation
- **Access Token:** PASETO `v4.local` (symmetric authenticated encryption, payload tersembunyi dari client) atau `v4.public` (Ed25519 asymmetric jika perlu diverifikasi service lain), TTL **10 menit**, memuat claims: `jti`, `sub` (user_id), `did` (device_id), `iat`, `exp`, `scope` (`user` / `admin`).
- **Refresh Token:** 32-byte cryptographically random (`OsRng`), disimpan sebagai SHA-256 hash di `refresh_tokens`, TTL **14 hari**, terikat `device_id` dan `family_id`.
- **Instant Revocation (Redis):**
  - Saat logout: `SETEX revoked:jti:{jti} <remaining_ttl> 1` dan revoke refresh token.
  - Saat ganti password / reuse token terdeteksi / akun di-suspend: update `users.tokens_valid_after = NOW()` + `SET user:valid_after:{user_id} <unix_ts>` di Redis. Middleware menolak token apa pun dengan `iat < valid_after`.

### 2.3 Mobile Hardware-Backed Biometric Transaction Signing
User **dilarang** menyimpan PIN di HP untuk fitur FaceID/Fingerprint. Alur wajib:
1. **Enrollment:** Setelah user memverifikasi OTP + PIN di perangkat trusted, Flutter men-generate keypair **Ed25519 / P-256** di iOS Secure Enclave / Android Keystore (dilindungi biometrik) dan mengirim public key ke `POST /api/v1/devices/:id/biometric`.
2. **Challenge:** Sebelum transfer/withdraw, Mobile memanggil `POST /api/v1/auth/biometric-challenge` dengan `(action, recipient_id, amount_minor, currency)`. Backend menyimpan single-use challenge di Redis (TTL 60 dtk) terikat pada hash parameter transaksi.
3. **Sign & Verify:** Biometrik HP membuka private key -> menandatangani payload challenge -> Mobile mengirim `X-Biometric-Signature` + `X-Challenge-Id` bersama request transaksi. Backend memverifikasi signature dengan `biometric_pubkey_pem` dan langsung menghapus challenge dari Redis (`GETDEL`).

### 2.4 Envelope Encryption untuk PII & Dokumen e-KYC
- **Master Key (KEK):** 256-bit key dari KMS / env (`PII_MASTER_KEY_V1`) mendukung rotasi key ID (`key_version`).
- **Dokumen e-KYC (KTP & Selfie):** Setiap `kyc_submissions` membuat random 256-bit **DEK** -> mengenkripsi file gambar dengan **AES-256-GCM** sebelum upload ke MinIO/S3 -> DEK sendiri dienkripsi dengan KEK dan disimpan di `kyc_submissions.encrypted_dek`.
- **PII Field (Nomor HP, NIK, PAN Virtual Card, No Rekening):** AES-256-GCM dengan nonce 96-bit unik per record + AAD (*Associated Authenticated Data*) berupa `user_id` agar ciphertext tidak bisa dipindahkan antar baris!

---

## 3. Rule-Based Fraud & Velocity Engine

Dievaluasi secara sinkron sebelum eksekusi mutasi outflow (`P2P_TRANSFER`, `WITHDRAW_HOLD`, `QR_PAY`, `CARD_HOLD`):

| Rule Code | Kondisi Deteksi | Aksi Default |
| :--- | :--- | :--- |
| `VEL_TX_BURST` | >= 5 transaksi outflow dalam 2 menit | `STEP_UP` (wajib PIN + Biometric) + buka `risk_cases` (`MEDIUM`) |
| `AMT_NEW_DEVICE_HIGH` | Device baru (`trusted_at < 24 jam`) mencoba outflow > Rp2.000.000 | `BLOCK` + buka `risk_cases` (`HIGH`) |
| `AMT_NEAR_DAILY_LIMIT` | Akumulasi outflow 24 jam > 90% limit tier dalam 1 jam | `FLAG` + buka `risk_cases` (`MEDIUM`) |
| `CARD_DECLINE_SPREE` | >= 3 kegagalan otorisasi Virtual Card dalam 10 menit | `FREEZE` kartu virtual otomatis + buka `risk_cases` (`HIGH`) + push alert |
| `KYC_DUPLICATE_NIK` | `id_number_hash` di `kyc_submissions` sudah terpakai oleh `user_id` lain | Tolak auto + buka `risk_cases` (`CRITICAL`) untuk Compliance Officer |

---

## 4. Redis Atomic Rate Limiting (Lua Script Policy)

- **Algoritma:** Atomic Sliding Window / Token Bucket dieksekusi lewat **Redis Lua Script** (menghilangkan race condition `INCR` + `EXPIRE`).
- **Trusted Proxy:** Hanya percaya header `X-Forwarded-For` / `Forwarded` jika koneksi TCP berasal dari CIDR proxy terkonfigurasi (`TRUSTED_PROXY_CIDRS`); jika tidak, pakai peer socket IP.
- **Fail-Closed vs Fail-Open:**
  - Endpoint Auth (`/auth/login`, `/auth/otp/*`, `/auth/pin`) & semua Mutasi Finansial (`/transactions/*`, `/deposits`, `/withdrawals`, `/cards/*/authorize`): **FAIL-CLOSED** (`503 Service Unavailable`) bila Redis tidak dapat dijangkau.
  - Endpoint Read-Only (`/health`, `/wallets/me`, `/analytics/*`): boleh degradasi terkontrol dengan local fallback limiter.

---

## 5. Tamper-Evident Hash-Chained Audit Logs

Setiap penulisan ke `audit_logs` (menggunakan advisory lock ringan atau serialized sequence writer pada worker/helper) menghitung:
```text
entry_hash = SHA256(prev_hash || chain_seq || actor_type || actor_id || action || resource_id || canonical_metadata || created_at_rfc3339)
```
Worker rekonsiliasi secara periodik memverifikasi seluruh rantai sejak `chain_seq = 1` (atau checkpoint terverifikasi terakhir). Jika satu baris saja diubah langsung di DB oleh insider, verifikasi rantai langsung gagal dan mencatat `AUDIT_CHAIN_BROKEN` + alert kritis di Prometheus!

---

## 6. Continuous Audit & 5-Layer Verification Matrix

Setiap fase tidak boleh dinyatakan selesai sebelum lolos **seluruh gate relevan**:

| Layer | Tools / Command | Kriteria Lulus (Zero Tolerance) |
| :--- | :--- | :--- |
| **1. Static & Supply-Chain** | `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo audit`, `cargo deny check` | 0 warning, 0 `.unwrap()`/`.expect()` di prod crates, 0 CVE high/critical. |
| **2. Property-Based Invariants** | `proptest` pada Ledger, Hold Engine, & Fee/Limit calculator | >= 256 skenario acak per run: `SUM(CREDIT) == SUM(DEBIT)`, `USER_* >= 0`, `balance == SUM(entries)`. |
| **3. Concurrency & Chaos** | `tokio::join!` 50 paralel transfer, A↔B deadlock, 50 paralel topup shard, webhook replay/out-of-order, simulated Redis down | 0 deadlock, 0 negative balance, 100% idempotent, fail-closed terverifikasi. |
| **4. OWASP API Top 10 Security** | Automated Rust integration security test suite | IDOR/BOLA ditolak 403/404, token reuse mencabut family + instant revoke, PIN 20x paralel tetap terkunci di ke-5, Maker==Checker ditolak DB, tampered webhook ditolak 401. |
| **5. Load & Reconciliation** | `k6` stress script + `crates/worker` reconciliation job | Target p95 transfer < 150ms pada 100 VUs, 0 `reconciliation_discrepancies`, `audit_chain_valid == true`. |
