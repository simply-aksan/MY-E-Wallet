# 05 — REST API, Webhook & Real-Time Event Contracts

> [!IMPORTANT]
> Seluruh endpoint backend wajib didokumentasikan menggunakan `utoipa` di Rust sehingga `backend/openapi.json` selalu menjadi kontrak tunggal yang dapat langsung di-generate menjadi Dart SDK (Flutter) dan TypeScript SDK (Next.js).

---

## 1. Konvensi Global HTTP & Header

### Required & Optional Headers
- `Authorization: Bearer <paseto_v4_token>` — Wajib pada seluruh endpoint privat.
- `Idempotency-Key: <uuid_or_client_key_max_128>` — Wajib pada seluruh mutasi finansial (`POST` deposit, transfer, withdraw, qr pay, split-bill pay, card auth).
- `X-Device-Id: <uuid>` — Wajib dari Mobile App untuk validasi *device binding*.
- `X-App-Version: <semver>` & `X-Platform: IOS|ANDROID|WEB` — Untuk kompatibilitas & force-update check.
- `X-Challenge-Id` + `X-Biometric-Signature` — Alternatif step-up selain `pin` pada payload transaksi.
- `X-Request-Id` — Dikembalikan di setiap response header untuk pelacakan di `tracing`/Tempo.

### Standard Success Envelope
```json
{
  "data": { "...": "..." },
  "meta": {
    "request_id": "0195b3c4-...",
    "next_cursor": "eyJ3YWxsZXRfc2VxIjoxNDJ9"
  }
}
```

### Standard Error Envelope (RFC 7807-Aligned)
```json
{
  "error": {
    "code": "INSUFFICIENT_FUNDS",
    "message": "Saldo tersedia tidak mencukupi untuk menyelesaikan transaksi ini.",
    "request_id": "0195b3c4-...",
    "details": {
      "required_minor": 102500,
      "available_minor": 50000,
      "currency": "IDR"
    }
  }
}
```

### Katalog Error Codes Wajib
`INVALID_CREDENTIALS`, `ACCOUNT_LOCKED`, `ACCOUNT_SUSPENDED`, `TOKEN_REVOKED`, `TOKEN_REUSE_DETECTED`, `PIN_NOT_SET`, `INVALID_PIN`, `PIN_LOCKED`, `BIOMETRIC_INVALID`, `BIOMETRIC_CHALLENGE_EXPIRED`, `IDEMPOTENCY_CONFLICT`, `IDEMPOTENCY_IN_PROGRESS`, `INSUFFICIENT_FUNDS`, `SELF_TRANSFER_FORBIDDEN`, `WALLET_FROZEN`, `POCKET_LOCKED`, `LIMIT_EXCEEDED`, `RISK_BLOCKED`, `RISK_STEP_UP_REQUIRED`, `MAKER_CHECKER_SELF_APPROVAL`, `CARD_FROZEN`, `CARD_LIMIT_EXCEEDED`, `QR_EXPIRED`, `QR_ALREADY_USED`, `RATE_LIMITED`, `SERVICE_UNAVAILABLE_FAIL_CLOSED`.

---

## 2. Daftar Endpoint API (`/api/v1`)

### A. System, Health & App Config
| Method | Path | Auth | Deskripsi |
| :--- | :--- | :--- | :--- |
| `GET` | `/health` | Public | Liveness probe |
| `GET` | `/ready` | Public | Readiness probe (PostgreSQL, Redis, MinIO) |
| `GET` | `/metrics` | Internal | Prometheus metrics scrape endpoint |
| `GET` | `/api/v1/app/config` | Public | Minimum app version, maintenance flags, feature flags |

### B. Identity, OTP, Device & Biometric
| Method | Path | Auth | Deskripsi |
| :--- | :--- | :--- | :--- |
| `POST` | `/api/v1/auth/register` | Public | Registrasi Hybrid (Email + Phone + Password + Handle); buat `USER_AVAILABLE` & `USER_HOLD` IDR + kirim OTP |
| `POST` | `/api/v1/auth/otp/request` | Public / Bearer | Kirim ulang OTP (`EMAIL_VERIFY`, `PHONE_VERIFY`, `PASSWORD_RESET`, `PIN_RESET`, `DEVICE_TRUST`) |
| `POST` | `/api/v1/auth/otp/verify` | Public / Bearer | Verifikasi OTP & tandai email/phone/device terverifikasi |
| `POST` | `/api/v1/auth/login` | Public | Login + daftar/update `user_devices` -> terbitkan PASETO + Refresh Token |
| `POST` | `/api/v1/auth/refresh` | Refresh Token | Rotasi refresh token (deteksi reuse -> cabut `family_id` + Redis instant revoke) |
| `POST` | `/api/v1/auth/logout` | Bearer | Cabut refresh token & blacklist `jti` di Redis |
| `PUT` | `/api/v1/auth/pin` | Bearer | Set atau ganti PIN 6-digit (butuh password/OTP jika reset) |
| `GET` | `/api/v1/devices` | Bearer | Daftar perangkat aktif milik user |
| `DELETE` | `/api/v1/devices/:id` | Bearer | Cabut akses & seluruh sesi perangkat tertentu |
| `POST` | `/api/v1/devices/:id/biometric` | Bearer + PIN | Daftarkan hardware public key (`ED25519`/`ES256`) |
| `POST` | `/api/v1/auth/biometric-challenge` | Bearer | Terbitkan single-use challenge (TTL 60 dtk) terikat pada parameter transaksi |

### C. Wallets, Pockets, Ledger & Analytics
| Method | Path | Auth | Deskripsi |
| :--- | :--- | :--- | :--- |
| `GET` | `/api/v1/wallets/me` | Bearer | Saldo `USER_AVAILABLE`, `USER_HOLD`, dan seluruh `USER_POCKET` |
| `POST` | `/api/v1/pockets` | Bearer | Buat Kantong Tabungan baru (cek kuota `kyc_tiers.pockets_max_count`) |
| `PATCH` | `/api/v1/pockets/:id` | Bearer | Ubah label, target, ikon, warna, atau status `is_locked` |
| `POST` | `/api/v1/pockets/move` | Bearer + Idemp | Pindah dana instan antara `USER_AVAILABLE` <-> `USER_POCKET` |
| `GET` | `/api/v1/wallets/:id/ledger` | Bearer (Owner) | Mutasi dengan **Keyset Cursor Pagination** (`cursor` berbasis `wallet_seq`) |
| `GET` | `/api/v1/transactions/:public_ref/receipt` | Bearer (Involved) | Detail struk visual & entri ledger terkait |
| `GET` | `/api/v1/analytics/cashflow` | Bearer | Ringkasan inflow/outflow harian & breakdown kategori (`?period=7d\|30d\|90d`) |

### D. Core Payments, Top-Up & Withdraw
| Method | Path | Auth & Guard | Deskripsi |
| :--- | :--- | :--- | :--- |
| `POST` | `/api/v1/deposits` | Bearer + Idemp | Buat Deposit Order (`PENDING`) -> panggil `PaymentProvider` -> return instruksi bayar |
| `POST` | `/api/v1/transfers/inquiry` | Bearer (Rate Limited) | Cek penerima via `@handle` / `account_number` -> return `masked_name`, `avatar_url`, `wallet_id` |
| `POST` | `/api/v1/transfers` | Bearer + Idemp + PIN/Bio | Transfer P2P atomik (evaluasi Risk Engine + KYC Limit + Fee + Outbox) |
| `POST` | `/api/v1/withdrawals` | Bearer + Idemp + PIN/Bio | Two-Phase Withdraw: buat `WITHDRAW_HOLD` + kirim instruksi payout ke `PaymentProvider` |

### E. QR Pay, Split Bill, Scheduled Transfers & Virtual Card
| Method | Path | Auth & Guard | Deskripsi |
| :--- | :--- | :--- | :--- |
| `POST` | `/api/v1/qr` | Bearer | Generate QR static/dynamic dengan nonce & HMAC signature |
| `POST` | `/api/v1/qr/resolve` | Bearer | Validasi signature & expiry payload QR -> return detail penerima & nominal |
| `POST` | `/api/v1/qr/pay` | Bearer + Idemp + PIN/Bio | Bayar QR secara atomik & update `use_count` / status `PAID` |
| `POST` | `/api/v1/split-bills` | Bearer | Buat Split Bill & daftar peserta |
| `GET` | `/api/v1/split-bills` | Bearer | Daftar split bill (sebagai creator maupun peserta) |
| `POST` | `/api/v1/split-bills/:id/pay` | Bearer + Idemp + PIN/Bio | Lunasi porsi peserta -> update agregasi status induk |
| `POST` | `/api/v1/scheduled-transfers` | Bearer + PIN/Bio | Buat jadwal transfer (`ONCE`, `DAILY`, `WEEKLY`, `MONTHLY`) |
| `PATCH` | `/api/v1/scheduled-transfers/:id` | Bearer | Pause, resume, atau cancel jadwal |
| `POST` | `/api/v1/cards` | Bearer + PIN | Terbitkan Virtual Card (wajib `kyc_tiers.virtual_card_allowed == true`) |
| `GET` | `/api/v1/cards` | Bearer | Daftar kartu virtual (masked last4, limit, status) |
| `POST` | `/api/v1/cards/:id/reveal` | Bearer + Biometric/PIN | Dekripsi PAN & CVV sementara (never cached, audit logged) |
| `PATCH` | `/api/v1/cards/:id/controls` | Bearer | Freeze/unfreeze, atur limit per-tx/harian/bulanan, toggle online/international |

### F. e-KYC, Realtime & External Webhooks
| Method | Path | Auth | Deskripsi |
| :--- | :--- | :--- | :--- |
| `POST` | `/api/v1/kyc/submissions` | Bearer | Upload data & foto KTP/Selfie (dienkripsi AES-256-GCM sebelum simpan ke MinIO) |
| `GET` | `/api/v1/kyc/status` | Bearer | Cek status pengajuan KYC & batas tier saat ini |
| `GET` | `/api/v1/events/stream` | Bearer | **SSE Stream** real-time saldo, transaksi masuk, status withdraw & alert kartu |
| `POST` | `/webhooks/payment` | HMAC-SHA256 | Callback deposit/withdraw (`DEPOSIT_SETTLED`, `WITHDRAW_SETTLED`, `WITHDRAW_FAILED`) |
| `POST` | `/webhooks/card-network` | HMAC-SHA256 | Callback merchant virtual card (`CARD_AUTH`, `CARD_CAPTURE`, `CARD_VOID`) |

### G. Admin Backoffice API (`/api/v1/admin/*` — RBAC + TOTP 2FA)
| Method | Path | Role | Deskripsi |
| :--- | :--- | :--- | :--- |
| `POST` | `/api/v1/admin/auth/login` | Admin Public | Login admin (Email + Password + TOTP 6-digit) |
| `GET` | `/api/v1/admin/reconciliation/latest` | Any Admin | Status rekonsiliasi ledger & hash-chain audit |
| `POST` | `/api/v1/admin/reconciliation/run` | `SUPER_ADMIN`, `FINOPS_*` | Jalankan rekonsiliasi on-demand |
| `GET` | `/api/v1/admin/kyc/queue` | `COMPLIANCE_OFFICER` | Antrean e-KYC pending |
| `GET` | `/api/v1/admin/kyc/:id/document/:kind` | `COMPLIANCE_OFFICER` | Stream dekripsi dokumen KTP/selfie (tercatat di `audit_logs`) |
| `POST` | `/api/v1/admin/approvals` | Maker Role | Ajukan aksi sensitif (`KYC_APPROVE`, `WALLET_FREEZE`, `MANUAL_ADJUSTMENT`) |
| `POST` | `/api/v1/admin/approvals/:id/decide` | Checker Role | Approve/Reject (`maker_admin_id <> checker_admin_id` enforced by DB) |
| `GET` | `/api/v1/admin/risk-cases` | `RISK_ANALYST` | Daftar anomali fraud & resolusi kasus |
| `GET` | `/api/v1/admin/audit-logs` | Auditor / Super Admin | Eksplorasi log audit + status integritas rantai hash |

---

## 3. Spesifikasi Verifikasi Webhook HMAC-SHA256

Setiap webhook dari `mock-gateway` (atau provider nyata) wajib menyertakan:
- `X-Webhook-Id`: ID unik event (kunci deduplikasi di `webhook_inbox`)
- `X-Webhook-Timestamp`: Unix timestamp detik (tolak jika `|now - ts| > 300`)
- `X-Webhook-Signature`: `v1=<hex(HMAC-SHA256(WEBHOOK_SECRET, "{timestamp}.{raw_body}"))>`
- Verifikasi wajib menggunakan `subtle::ConstantTimeEq`.

---

## 4. Katalog Outbox & Real-Time Events (`outbox_events` -> Redis Pub/Sub -> SSE/Push)

| `event_type` | Penerima SSE / Push | Payload Ringkas |
| :--- | :--- | :--- |
| `wallet.balance_updated` | User terkait | `{ wallet_id, account_class, balance_minor, wallet_seq, delta_minor, tx_public_ref }` |
| `transaction.completed` | Pengirim & Penerima | `{ public_ref, type, amount_minor, fee_minor, counterparty_name, category, created_at }` |
| `withdraw.status_changed` | User terkait | `{ payment_order_id, status, amount_minor, reason }` |
| `split_bill.updated` | Creator & Peserta | `{ split_bill_id, status, collected_amount_minor, paid_by_handle }` |
| `card.authorization_alert` | Pemilik Kartu | `{ card_last4, merchant_name, amount_minor, decision, risk_action }` |
| `kyc.status_updated` | User terkait | `{ submission_id, new_tier, status, reason }` |
| `ops.reconciliation_alert` | Admin / Prometheus | `{ run_id, discrepancy_count, audit_chain_valid }` |
