# 01 — System Architecture & Locked Tech Stack

## 1. Visi Sistem & Ruang Lingkup Ekosistem

**Aurelia Pay** adalah ekosistem dompet digital dan buku besar keuangan (*double-entry financial ledger*) berkeamanan tinggi dengan 4 permukaan utama:

1. **Rust Core Backend & Background Workers (`backend/`):** Modular monolith dalam Cargo Workspace yang mengelola identitas, KYC/Risk, double-entry ledger, two-phase hold/settle, pembayaran QR, split bill, scheduled transfers, virtual card auth-capture, real-time events, dan governance admin.
2. **Built-in Rust Mock Payment & Card-Network Simulator (`backend/crates/mock-gateway`):** Service terpisah di Docker untuk mensimulasikan bank/payment gateway (deposit/withdraw) dan jaringan merchant kartu virtual lengkap dengan webhook HMAC-SHA256 asli serta *chaos knobs* (delay, failure, duplicate, out-of-order).
3. **Aesthetic Mobile App (`mobile/`):** Aplikasi iOS/Android berbasis **Flutter (Dart 3 + Riverpod + Impeller)** dengan tema *Obsidian & Champagne Fintech*.
4. **Admin Backoffice Web (`admin-web/`):** Dashboard operasional berbasis **Next.js (App Router, TypeScript)** bertema *Editorial Light Mode* untuk review e-KYC, Risk Case Queue, Maker-Checker Approvals, dan Ledger Reconciliation Monitor.

---

## 2. Diagram Arsitektur Ekosistem

```mermaid
flowchart TB
    subgraph ClientLayer["Client Surfaces"]
        MOB["Flutter Mobile App (Obsidian & Champagne)"]
        ADM["Next.js Admin Backoffice (Editorial Light)"]
        SIM["Mock Payment & Card-Network Gateway"]
    end

    subgraph EdgeLayer["Rust API & Realtime Edge (crates/api)"]
        HTTP["Axum HTTP API + OpenAPI 3.1 (utoipa)"]
        SSE["Realtime SSE / WebSocket Gateway"]
        MW["Security Middleware: TrustedProxy, Redis Lua RateLimit, PASETO + Revocation, AppVersion"]
    end

    subgraph DomainLayer["Modular Core (crates/domain + crates/application)"]
        M1["Identity, OTP, Device & Biometric"]
        M2["KYC, Tier Limits & Fraud/Velocity Engine"]
        M3["Double-Entry Ledger & Two-Phase Hold Engine"]
        M4["Payments: P2P, Pockets, QR, Split Bill, Virtual Card"]
        M5["Admin RBAC & Maker-Checker Governance"]
        M6["Tamper-Evident Audit & Cashflow Analytics"]
    end

    subgraph AsyncLayer["Rust Background Worker (crates/worker)"]
        W1["Outbox Relay -> Redis Pub/Sub & Push/FCM"]
        W2["Scheduled & Recurring Transfer Runner"]
        W3["Hold Expiry & Split Bill / QR Expiry Sweeper"]
        W4["Reconciliation & Audit Hash-Chain Verifier"]
    end

    subgraph InfraLayer["Data, Storage & Observability"]
        PG[("PostgreSQL 16+ (ACID + Triggers + Partitions)")]
        RD[("Redis 7+ (Lua RateLimit, Revocation, Pub/Sub)")]
        S3[("MinIO / S3 (AES-256-GCM e-KYC Vault)")]
        OBS["Prometheus + Grafana + Tempo (OpenTelemetry)"]
    end

    MOB --> MW
    ADM --> MW
    SIM -->|"HMAC-SHA256 Webhooks"| HTTP
    MW --> HTTP
    MOB --> SSE

    HTTP --> M1 & M2 & M3 & M4 & M5 & M6
    M1 & M2 & M3 & M4 & M5 & M6 --> PG
    M1 & M2 & M3 --> RD
    M2 --> S3

    W1 & W2 & W3 & W4 --> PG
    W1 --> RD
    RD -->|"Realtime Balance & Tx Events"| SSE
    W1 -->|"Push Stub / FCM"| MOB
    HTTP & W1 --> OBS
```

---

## 3. Cargo Workspace Layout & Aturan Dependensi

Aturan arah dependensi bersifat **ketat (acyclic)** agar logika bisnis tidak pernah bocor ke HTTP/SQL:

```text
backend/
├── Cargo.toml                  # Workspace members & shared dependency versions
├── deny.toml                   # cargo-deny security, license & ban rules
├── migrations/                 # Authoritative PostgreSQL SQLx migrations
└── crates/
    ├── domain/                 # ZERO deps on axum/sqlx/redis. Pure entities, value objects (MinorUnits), traits, errors
    ├── application/            # Depends ONLY on `domain`. Use-cases, state machines, fraud rules, fee/limit calculators
    ├── infrastructure/         # Implements `domain` traits via SQLx (PG), Redis Lua, MinIO, Argon2id/PASETO/AES-GCM, OTel
    ├── api/                    # Binary #1: Axum router, OpenAPI (utoipa), middleware, SSE/WS, graceful shutdown
    ├── worker/                 # Binary #2: Outbox consumer, scheduled transfers, expiry sweeper, reconciliation cron
    └── mock-gateway/           # Binary #3: External payment & card-network simulator + chaos webhook injector
```

---

## 4. State Machine Utama (Two-Phase Accounting & Core Flows)

### A. Unified Two-Phase Hold Engine (Dipakai oleh Withdraw & Virtual Card Auth)

```mermaid
stateDiagram-v2
    [*] --> ACTIVE: Authorize Hold\n(DEBIT USER_AVAILABLE -> CREDIT USER_HOLD)
    ACTIVE --> SETTLED: Gateway/Merchant Capture Webhook\n(DEBIT USER_HOLD -> CREDIT SYSTEM_*_SHARD + FEE_SHARD)
    ACTIVE --> RELEASED: Gateway Fail / Merchant Void\n(DEBIT USER_HOLD -> CREDIT USER_AVAILABLE)
    ACTIVE --> EXPIRED: Worker Expiry Sweeper\n(DEBIT USER_HOLD -> CREDIT USER_AVAILABLE)
    SETTLED --> [*]
    RELEASED --> [*]
    EXPIRED --> [*]
```

### B. Alur Top-Up via Payment Rail (Anti "Money Printer")

```mermaid
sequenceDiagram
    participant Mobile
    participant API as Rust API
    participant PG as PostgreSQL
    participant GW as Mock Payment Gateway
    participant WK as Rust Worker

    Mobile->>API: POST /api/v1/deposits (Idempotency-Key)
    API->>PG: Create payment_orders (status=PENDING)
    API->>GW: Create external payment intent
    API-->>Mobile: Return payment instructions & order_id
    Note over GW: Simulasi bayar user (configurable delay/chaos)
    GW->>API: POST /webhooks/payment (HMAC-SHA256 + Timestamp + event_id)
    API->>PG: BEGIN TX -> Insert webhook_inbox (dedup)
    API->>PG: Lock USER_AVAILABLE + SYSTEM_DEPOSIT_SHARD_x (id ASC)
    API->>PG: Insert transactions (TOPUP) + 2 ledger_entries + outbox_events
    API->>PG: Update payment_orders (SETTLED) -> COMMIT
    API-->>GW: 200 OK
    WK->>PG: Poll outbox_events (FOR UPDATE SKIP LOCKED)
    WK->>Mobile: Push Event via Redis Pub/Sub -> SSE & FCM
```

### C. Alur Split Bill & Request Money

- Creator membuat `split_bills` (`OPEN`) berisi daftar `split_bill_participants` (`PENDING`).
- Saat peserta membayar via `POST /api/v1/split-bills/:id/pay` (PIN/Biometric + `Idempotency-Key`), backend menjalankan transfer atomik `USER_AVAILABLE (peserta) -> USER_AVAILABLE (creator)`, mengubah status peserta menjadi `PAID`, menaikkan `collected_amount_minor`, lalu memindahkan status induk ke `PARTIALLY_PAID` atau `COMPLETED`.
- Worker `expiry_sweeper` menandai tagihan kedaluwarsa sebagai `EXPIRED` tanpa membatalkan pembayaran yang sudah masuk.

### D. Alur Scheduled & Recurring Transfers

- `crates/worker` memindai `scheduled_transfers` dengan `status = 'ACTIVE' AND next_run_at <= NOW()` menggunakan `FOR UPDATE SKIP LOCKED`.
- Setiap eksekusi membuat baris di `scheduled_transfer_runs` dengan `deterministic_idempotency_key = "sched:{schedule_id}:run:{run_number}"`.
- Jika saldo cukup: eksekusi transfer atomik -> `SUCCEEDED` -> hitung `next_run_at` berikutnya (atau `COMPLETED` jika `run_count == max_runs`).
- Jika saldo kurang: tandai `FAILED_INSUFFICIENT_FUNDS`, jadwalkan retry terbatas (maks 3x) dan kirim notifikasi push ke user via `outbox_events`.

---

## 5. Locked Tech Stack (Final)

### Backend, Worker & Simulator (Rust)
- **Language:** Rust (Edition 2024), strict lints (`deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)`)
- **HTTP / Realtime:** `axum`, `tokio`, `tower`, `tower-http`, `axum-extra`
- **OpenAPI Spec & Codegen:** `utoipa`, `utoipa-axum`, `utoipa-scalar` (export `backend/openapi.json` otomatis)
- **Database & Driver:** PostgreSQL 16/17 + `sqlx` (compile-time checked SQL, `sqlx-cli` migrations)
- **Cache, RateLimit & PubSub:** Redis 7+ / Valkey 8 (`deadpool-redis` + atomic Lua scripts)
- **Object Storage (e-KYC):** MinIO (lokal) / S3-compatible via `aws-sdk-s3`
- **Crypto & Security:** `argon2`, `pasetors` (PASETO v4), `ed25519-dalek` & `p256` (biometric verify), `aes-gcm` (PII/KYC encryption), `hmac`, `sha2`, `blake3`, `subtle` (constant-time eq), `secrecy` (zero log leak), `totp-rs` (Admin 2FA)
- **ID & Validation:** `uuid` (v7), `garde` / `validator`, `thiserror`
- **Observability:** `tracing`, `tracing-opentelemetry`, `opentelemetry-otlp`, `metrics`, `metrics-exporter-prometheus`
- **Testing & Audit:** `proptest`, `testcontainers`, `wiremock`, `cargo-audit`, `cargo-deny`, `k6`

### Mobile App (iOS & Android)
- **Framework:** **Flutter (Dart 3.x)** + **Impeller** rendering engine
- **State & DI:** **Riverpod 2/3** (`riverpod_annotation`) + `go_router`
- **API Client:** Auto-generated Dart client dari `backend/openapi.json` (`dio` + interceptor refresh token & device headers)
- **Security Mobile:** `flutter_secure_storage` (Keychain/Keystore), `local_auth` + platform channel hardware keypair (Secure Enclave / Android Keystore) untuk Biometric Transaction Signing
- **Aesthetics & Motion:** Custom `ThemeExtension` tokens (Obsidian & Champagne), custom physics/spring animations, sensor-driven 3D tilt virtual card, `fl_chart` terkustomisasi untuk Cashflow Analytics

### Admin Backoffice Web
- **Framework:** **Next.js (App Router, TypeScript 5+)**
- **Styling & UI:** **Tailwind CSS v4** + customized **shadcn/ui** (Editorial Light Mode)
- **Data & API:** **TanStack Query v5** + `openapi-typescript` / `openapi-fetch` (generated langsung dari `backend/openapi.json`)
- **Auth:** Admin PASETO session via `HttpOnly; Secure; SameSite=Strict` cookie + TOTP 2FA

### Local & Production Infrastructure
- **Local Full-Stack (`docker-compose.yml`):** PostgreSQL 16, Redis 7, MinIO, Prometheus, Grafana, Tempo, `mock-gateway`
- **Production Packaging:** Multi-stage distroless Dockerfiles (`gcr.io/distroless/cc-debian12`) untuk `api`, `worker`, `mock-gateway` + GitHub Actions CI Security/Audit pipeline
