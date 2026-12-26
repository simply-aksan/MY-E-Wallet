# 02 — Authoritative Database Schema, SQL DDL & Triggers (PostgreSQL 16+)

> [!IMPORTANT]
> Dokumen ini adalah sumber kebenaran tunggal untuk seluruh migrasi SQLx (`backend/migrations/`). Seluruh builder agent wajib mengimplementasikan constraint, partial unique index, dan PostgreSQL triggers ini secara utuh tanpa menyederhanakan atau menonaktifkannya.

---

## 1. Entity Relationship Diagram (Ringkasan 27 Tabel)

```mermaid
erDiagram
    KYC_TIERS ||--o{ USERS : "limits"
    USERS ||--o{ USER_DEVICES : "registers"
    USERS ||--o{ REFRESH_TOKENS : "owns"
    USER_DEVICES ||--o{ REFRESH_TOKENS : "binds"
    USERS ||--o{ OTP_CHALLENGES : "verifies"
    USERS ||--o{ KYC_SUBMISSIONS : "submits"
    USERS ||--o{ WALLETS : "owns"
    USERS ||--o{ TRANSACTIONS : "initiates"
    WALLETS ||--o{ LEDGER_ENTRIES : "records"
    TRANSACTIONS ||--|{ LEDGER_ENTRIES : "produces"
    TRANSACTIONS ||--o{ TRANSACTIONS : "parent_link"
    WALLETS ||--o{ HOLDS : "locks_funds"
    HOLDS ||--o| PAYMENT_ORDERS : "backs_withdraw"
    USERS ||--o{ QR_PAYMENT_REQUESTS : "creates"
    USERS ||--o{ SPLIT_BILLS : "creates"
    SPLIT_BILLS ||--|{ SPLIT_BILL_PARTICIPANTS : "splits"
    USERS ||--o{ SCHEDULED_TRANSFERS : "schedules"
    SCHEDULED_TRANSFERS ||--o{ SCHEDULED_TRANSFER_RUNS : "executes"
    WALLETS ||--o{ VIRTUAL_CARDS : "funds"
    USERS ||--o{ RISK_CASES : "triggers"
    USERS ||--o{ IDEMPOTENCY_KEYS : "scopes"
    ADMIN_USERS ||--o{ APPROVAL_REQUESTS : "maker_checker"
    RECONCILIATION_RUNS ||--o{ RECONCILIATION_DISCREPANCIES : "detects"
```

---

## 2. Daftar Lengkap Migrasi SQLx

Migrasi dibagi menjadi 7 file berurutan yang bersih dan terverifikasi:
1. `0001_identity_devices_auth.sql` — `kyc_tiers`, `users`, `user_devices`, `refresh_tokens`, `otp_challenges`
2. `0002_core_wallets_ledger_triggers.sql` — `wallets`, `transactions`, `ledger_entries`, `holds`, immutability triggers, deferred zero-sum & currency trigger, seeding 16-shard `SYSTEM_*` IDR wallets
3. `0003_payment_rails_and_webhooks.sql` — `payment_orders`, `webhook_inbox`
4. `0004_fintech_modules.sql` — `qr_payment_requests`, `split_bills`, `split_bill_participants`, `scheduled_transfers`, `scheduled_transfer_runs`, `virtual_cards`
5. `0005_kyc_risk_and_admin_governance.sql` — `admin_users`, `approval_requests`, `kyc_submissions`, `risk_rules`, `risk_cases`
6. `0006_idempotency_outbox_audit_recon.sql` — `idempotency_keys`, `outbox_events`, `audit_logs` (+ immutability trigger), `reconciliation_runs`, `reconciliation_discrepancies`
7. `0007_db_roles_least_privilege.sql` — Pemisahan role `app_rw` (dilarang UPDATE/DELETE pada `ledger_entries` & `audit_logs`)

---

## 3. Definisi SQL DDL Definitif

### 3.1 Migration `0001_identity_devices_auth.sql`

```sql
CREATE TABLE kyc_tiers (
    tier_code                   TEXT PRIMARY KEY,
    display_name                TEXT NOT NULL,
    max_wallet_balance_minor    BIGINT NOT NULL CHECK (max_wallet_balance_minor > 0),
    max_single_tx_minor         BIGINT NOT NULL CHECK (max_single_tx_minor > 0),
    daily_outflow_limit_minor   BIGINT NOT NULL CHECK (daily_outflow_limit_minor > 0),
    monthly_outflow_limit_minor BIGINT NOT NULL CHECK (monthly_outflow_limit_minor > 0),
    pockets_max_count           INT NOT NULL DEFAULT 3,
    virtual_card_allowed        BOOLEAN NOT NULL DEFAULT FALSE,
    created_at                  TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

INSERT INTO kyc_tiers (
    tier_code, display_name, max_wallet_balance_minor, max_single_tx_minor,
    daily_outflow_limit_minor, monthly_outflow_limit_minor, pockets_max_count, virtual_card_allowed
) VALUES
    ('TIER_0_UNVERIFIED', 'Unverified', 2000000,   1000000,  2000000,   10000000,  2,  FALSE),
    ('TIER_1_BASIC',      'Basic KYC',  20000000,  10000000, 20000000,  100000000, 10, TRUE),
    ('TIER_2_FULL',       'Premier',    100000000, 50000000, 100000000, 500000000, 25, TRUE);

CREATE TABLE users (
    id                    UUID PRIMARY KEY, -- UUIDv7 generated in Rust
    account_number        CHAR(12) NOT NULL UNIQUE,
    handle                TEXT NOT NULL,
    display_name          TEXT NOT NULL,
    avatar_url            TEXT NULL,
    email                 TEXT NOT NULL,
    email_verified_at     TIMESTAMPTZ NULL,
    phone_hash            TEXT NOT NULL UNIQUE, -- HMAC-SHA256 blind index
    phone_encrypted       BYTEA NOT NULL,       -- AES-256-GCM ciphertext
    phone_verified_at     TIMESTAMPTZ NULL,
    password_hash         TEXT NOT NULL,        -- Argon2id(HMAC_PEPPER(password))
    pin_hash              TEXT NULL,            -- Argon2id(HMAC_PEPPER(pin))
    pin_failed_attempts   INT NOT NULL DEFAULT 0 CHECK (pin_failed_attempts >= 0),
    pin_locked_until      TIMESTAMPTZ NULL,
    login_failed_attempts INT NOT NULL DEFAULT 0 CHECK (login_failed_attempts >= 0),
    login_locked_until    TIMESTAMPTZ NULL,
    account_status        TEXT NOT NULL DEFAULT 'ACTIVE'
                          CHECK (account_status IN ('ACTIVE', 'LOCKED', 'SUSPENDED', 'CLOSED')),
    kyc_tier              TEXT NOT NULL DEFAULT 'TIER_0_UNVERIFIED'
                          REFERENCES kyc_tiers(tier_code),
    tokens_valid_after    TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    created_at            TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at            TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE UNIQUE INDEX uq_users_email_lower  ON users (LOWER(email));
CREATE UNIQUE INDEX uq_users_handle_lower ON users (LOWER(handle));

CREATE TABLE user_devices (
    id                   UUID PRIMARY KEY,
    user_id              UUID NOT NULL REFERENCES users(id),
    fingerprint_hash     TEXT NOT NULL,
    platform             TEXT NOT NULL CHECK (platform IN ('IOS', 'ANDROID', 'WEB')),
    device_name          TEXT NOT NULL,
    push_token           TEXT NULL,
    biometric_pubkey_pem TEXT NULL,
    biometric_alg        TEXT NULL CHECK (biometric_alg IS NULL OR biometric_alg IN ('ED25519', 'ES256')),
    trusted_at           TIMESTAMPTZ NULL,
    revoked_at           TIMESTAMPTZ NULL,
    last_seen_at         TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    created_at           TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (user_id, fingerprint_hash)
);

CREATE INDEX idx_user_devices_active ON user_devices (user_id) WHERE revoked_at IS NULL;

CREATE TABLE refresh_tokens (
    id          UUID PRIMARY KEY,
    user_id     UUID NOT NULL REFERENCES users(id),
    device_id   UUID NOT NULL REFERENCES user_devices(id),
    token_hash  TEXT NOT NULL UNIQUE, -- SHA-256
    family_id   UUID NOT NULL,
    revoked_at  TIMESTAMPTZ NULL,
    expires_at  TIMESTAMPTZ NOT NULL,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX idx_refresh_tokens_family ON refresh_tokens (user_id, family_id);
CREATE INDEX idx_refresh_tokens_expiry ON refresh_tokens (expires_at) WHERE revoked_at IS NULL;

CREATE TABLE otp_challenges (
    id           UUID PRIMARY KEY,
    user_id      UUID NULL REFERENCES users(id),
    purpose      TEXT NOT NULL CHECK (purpose IN ('EMAIL_VERIFY', 'PHONE_VERIFY', 'PASSWORD_RESET', 'PIN_RESET', 'DEVICE_TRUST')),
    channel      TEXT NOT NULL CHECK (channel IN ('EMAIL', 'SMS')),
    target_hash  TEXT NOT NULL,
    code_hash    TEXT NOT NULL,
    attempts     INT NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    max_attempts INT NOT NULL DEFAULT 5 CHECK (max_attempts > 0),
    expires_at   TIMESTAMPTZ NOT NULL,
    consumed_at  TIMESTAMPTZ NULL,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX idx_otp_active ON otp_challenges (target_hash, purpose, expires_at DESC) WHERE consumed_at IS NULL;
```

---

### 3.2 Migration `0002_core_wallets_ledger_triggers.sql`

```sql
CREATE TABLE wallets (
    id            UUID PRIMARY KEY,
    user_id       UUID NULL REFERENCES users(id),
    account_class TEXT NOT NULL CHECK (account_class IN (
        'USER_AVAILABLE', 'USER_HOLD', 'USER_POCKET',
        'SYSTEM_DEPOSIT', 'SYSTEM_WITHDRAW', 'SYSTEM_FEE_REVENUE',
        'SYSTEM_CARD_SETTLEMENT', 'SYSTEM_FX'
    )),
    shard_key     SMALLINT NOT NULL DEFAULT 0 CHECK (shard_key >= 0 AND shard_key < 16),
    currency      CHAR(3) NOT NULL,
    label         TEXT NOT NULL DEFAULT 'Main',
    target_minor  BIGINT NULL CHECK (target_minor IS NULL OR target_minor > 0),
    is_locked     BOOLEAN NOT NULL DEFAULT FALSE, -- Pocket lock
    icon_key      TEXT NULL,
    color_hex     CHAR(7) NULL,
    balance_minor BIGINT NOT NULL DEFAULT 0,
    last_seq      BIGINT NOT NULL DEFAULT 0 CHECK (last_seq >= 0),
    status        TEXT NOT NULL DEFAULT 'ACTIVE' CHECK (status IN ('ACTIVE', 'FROZEN', 'CLOSED')),
    created_at    TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at    TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT chk_user_wallet_non_negative
        CHECK (account_class LIKE 'SYSTEM_%' OR balance_minor >= 0),
    CONSTRAINT chk_wallet_owner_matches_class
        CHECK (
            (account_class LIKE 'USER_%' AND user_id IS NOT NULL)
            OR (account_class LIKE 'SYSTEM_%' AND user_id IS NULL)
        )
);

-- Partial unique index mencegah duplikasi NULL dan mengizinkan banyak USER_POCKET per user
CREATE UNIQUE INDEX uq_wallets_user_primary
    ON wallets (user_id, currency, account_class)
    WHERE user_id IS NOT NULL AND account_class IN ('USER_AVAILABLE', 'USER_HOLD');

CREATE UNIQUE INDEX uq_wallets_system_shard
    ON wallets (account_class, currency, shard_key)
    WHERE user_id IS NULL;

CREATE INDEX idx_wallets_user_list ON wallets (user_id, currency) WHERE user_id IS NOT NULL;

CREATE TABLE transactions (
    id                    UUID PRIMARY KEY,
    public_ref            TEXT NOT NULL UNIQUE, -- e.g. TRX-20261225-A9F2C1
    initiated_by_user_id  UUID NULL REFERENCES users(id),
    idempotency_key       TEXT NULL,
    parent_transaction_id UUID NULL REFERENCES transactions(id),
    type                  TEXT NOT NULL CHECK (type IN (
        'TOPUP', 'P2P_TRANSFER', 'POCKET_MOVE', 'QR_PAY', 'SPLIT_BILL_PAY',
        'SCHEDULED_TRANSFER', 'WITHDRAW_HOLD', 'WITHDRAW_SETTLE', 'WITHDRAW_RELEASE',
        'CARD_HOLD', 'CARD_CAPTURE', 'CARD_VOID', 'FEE', 'REVERSAL', 'ADJUSTMENT'
    )),
    status                TEXT NOT NULL CHECK (status IN ('PENDING', 'COMPLETED', 'FAILED', 'REVERSED')),
    amount_minor          BIGINT NOT NULL CHECK (amount_minor > 0),
    fee_minor             BIGINT NOT NULL DEFAULT 0 CHECK (fee_minor >= 0),
    currency              CHAR(3) NOT NULL,
    category              TEXT NOT NULL DEFAULT 'GENERAL',
    counterparty_name     TEXT NULL,
    reference_note        TEXT NULL,
    metadata_json         JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at            TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- SCOPED PER-USER IDEMPOTENCY (memperbaiki bug global unique dari v1!)
CREATE UNIQUE INDEX uq_transactions_user_idempotency
    ON transactions (initiated_by_user_id, idempotency_key)
    WHERE initiated_by_user_id IS NOT NULL AND idempotency_key IS NOT NULL;

CREATE INDEX idx_transactions_user_recent ON transactions (initiated_by_user_id, created_at DESC);
CREATE INDEX idx_transactions_parent ON transactions (parent_transaction_id) WHERE parent_transaction_id IS NOT NULL;

CREATE TABLE ledger_entries (
    id             UUID PRIMARY KEY,
    transaction_id UUID NOT NULL REFERENCES transactions(id),
    wallet_id      UUID NOT NULL REFERENCES wallets(id),
    wallet_seq     BIGINT NOT NULL CHECK (wallet_seq > 0),
    direction      TEXT NOT NULL CHECK (direction IN ('DEBIT', 'CREDIT')),
    amount_minor   BIGINT NOT NULL CHECK (amount_minor > 0),
    balance_after  BIGINT NOT NULL,
    currency       CHAR(3) NOT NULL,
    created_at     TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (wallet_id, wallet_seq)
);

CREATE INDEX idx_ledger_tx ON ledger_entries (transaction_id);
CREATE INDEX idx_ledger_wallet_cursor ON ledger_entries (wallet_id, wallet_seq DESC);

-- TRIGGER 1: Strict Immutability on ledger_entries
CREATE OR REPLACE FUNCTION fn_forbid_mutation() RETURNS TRIGGER AS $$
BEGIN
    RAISE EXCEPTION 'Table % is strictly append-only; % is forbidden', TG_TABLE_NAME, TG_OP
        USING ERRCODE = '42501';
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER trg_ledger_entries_immutable
    BEFORE UPDATE OR DELETE ON ledger_entries
    FOR EACH ROW EXECUTE FUNCTION fn_forbid_mutation();

-- TRIGGER 2: Deferred Double-Entry Zero-Sum + Currency Integrity Check on COMMIT
CREATE OR REPLACE FUNCTION fn_verify_double_entry_balance() RETURNS TRIGGER AS $$
DECLARE
    v_count          INT;
    v_net_sum        BIGINT;
    v_currency_count INT;
    v_tx_currency    CHAR(3);
BEGIN
    SELECT
        COUNT(*),
        COALESCE(SUM(CASE WHEN direction = 'CREDIT' THEN amount_minor ELSE -amount_minor END), 0),
        COUNT(DISTINCT currency)
    INTO v_count, v_net_sum, v_currency_count
    FROM ledger_entries
    WHERE transaction_id = NEW.transaction_id;

    IF v_count < 2 THEN
        RAISE EXCEPTION 'Double-entry violation: transaction % has fewer than 2 ledger entries (%)', NEW.transaction_id, v_count
            USING ERRCODE = '23514';
    END IF;

    IF v_net_sum <> 0 THEN
        RAISE EXCEPTION 'Double-entry zero-sum violation: transaction % net sum is %', NEW.transaction_id, v_net_sum
            USING ERRCODE = '23514';
    END IF;

    SELECT currency INTO v_tx_currency FROM transactions WHERE id = NEW.transaction_id;
    IF v_currency_count <> 1 OR NEW.currency <> v_tx_currency THEN
        RAISE EXCEPTION 'Currency mismatch in ledger entries for transaction %', NEW.transaction_id
            USING ERRCODE = '23514';
    END IF;

    RETURN NULL;
END;
$$ LANGUAGE plpgsql;

CREATE CONSTRAINT TRIGGER trg_ledger_double_entry_check
    AFTER INSERT ON ledger_entries
    DEFERRABLE INITIALLY DEFERRED
    FOR EACH ROW EXECUTE FUNCTION fn_verify_double_entry_balance();

-- Unified Two-Phase Hold Tracker (Withdraw & Virtual Card Auth)
CREATE TABLE holds (
    id               UUID PRIMARY KEY,
    user_id          UUID NOT NULL REFERENCES users(id),
    source_wallet_id UUID NOT NULL REFERENCES wallets(id),
    hold_wallet_id   UUID NOT NULL REFERENCES wallets(id),
    hold_type        TEXT NOT NULL CHECK (hold_type IN ('WITHDRAW', 'CARD_AUTH')),
    amount_minor     BIGINT NOT NULL CHECK (amount_minor > 0),
    fee_minor        BIGINT NOT NULL DEFAULT 0 CHECK (fee_minor >= 0),
    currency         CHAR(3) NOT NULL,
    status           TEXT NOT NULL DEFAULT 'ACTIVE'
                     CHECK (status IN ('ACTIVE', 'SETTLED', 'RELEASED', 'EXPIRED')),
    hold_tx_id       UUID NOT NULL UNIQUE REFERENCES transactions(id),
    settle_tx_id     UUID NULL UNIQUE REFERENCES transactions(id),
    release_tx_id    UUID NULL UNIQUE REFERENCES transactions(id),
    external_ref     TEXT NULL,
    expires_at       TIMESTAMPTZ NOT NULL,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at       TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX idx_holds_expiring ON holds (expires_at) WHERE status = 'ACTIVE';
CREATE INDEX idx_holds_external ON holds (external_ref) WHERE external_ref IS NOT NULL;
```

> [!NOTE]
> Seeding 16 shard untuk masing-masing `SYSTEM_DEPOSIT`, `SYSTEM_WITHDRAW`, `SYSTEM_FEE_REVENUE`, dan `SYSTEM_CARD_SETTLEMENT` (total 64 system wallets untuk `IDR`) dilakukan pada akhir migrasi `0002` menggunakan `generate_series(0, 15)` dengan deterministik UUIDv5/gen_random_uuid.

---

### 3.3 Migration `0003_payment_rails_and_webhooks.sql`

```sql
CREATE TABLE payment_orders (
    id                    UUID PRIMARY KEY,
    user_id               UUID NOT NULL REFERENCES users(id),
    direction             TEXT NOT NULL CHECK (direction IN ('DEPOSIT', 'WITHDRAW')),
    provider              TEXT NOT NULL, -- e.g. 'MOCK_GATEWAY', 'XENDIT', 'MIDTRANS'
    provider_ref          TEXT NOT NULL UNIQUE,
    payment_method        TEXT NOT NULL, -- e.g. 'VA_BCA', 'QRIS', 'BANK_TRANSFER'
    destination_encrypted BYTEA NULL,    -- Rekening bank tujuan terenkripsi (untuk WITHDRAW)
    amount_minor          BIGINT NOT NULL CHECK (amount_minor > 0),
    fee_minor             BIGINT NOT NULL DEFAULT 0 CHECK (fee_minor >= 0),
    currency              CHAR(3) NOT NULL,
    status                TEXT NOT NULL CHECK (status IN ('CREATED', 'PENDING', 'PROCESSING', 'SETTLED', 'FAILED', 'EXPIRED')),
    hold_id               UUID NULL REFERENCES holds(id),
    tx_id                 UUID NULL REFERENCES transactions(id),
    expires_at            TIMESTAMPTZ NOT NULL,
    created_at            TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at            TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX idx_payment_orders_user ON payment_orders (user_id, created_at DESC);

CREATE TABLE webhook_inbox (
    provider           TEXT NOT NULL,
    event_id           TEXT NOT NULL,
    event_type         TEXT NOT NULL,
    signature_verified BOOLEAN NOT NULL,
    payload_hash       TEXT NOT NULL,
    payload_json       JSONB NOT NULL,
    status             TEXT NOT NULL DEFAULT 'RECEIVED'
                       CHECK (status IN ('RECEIVED', 'PROCESSED', 'IGNORED', 'FAILED')),
    error_message      TEXT NULL,
    received_at        TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    processed_at       TIMESTAMPTZ NULL,
    PRIMARY KEY (provider, event_id)
);
```

---

### 3.4 Migration `0004_fintech_modules.sql`

```sql
-- 1. QR Pay & Dynamic Payment Links
CREATE TABLE qr_payment_requests (
    id               UUID PRIMARY KEY,
    creator_user_id  UUID NOT NULL REFERENCES users(id),
    target_wallet_id UUID NOT NULL REFERENCES wallets(id),
    qr_type          TEXT NOT NULL CHECK (qr_type IN ('STATIC', 'DYNAMIC')),
    amount_minor     BIGINT NULL CHECK (amount_minor IS NULL OR amount_minor > 0),
    currency         CHAR(3) NOT NULL,
    note             TEXT NULL,
    nonce            TEXT NOT NULL UNIQUE,
    hmac_signature   TEXT NOT NULL,
    max_uses         INT NULL CHECK (max_uses IS NULL OR max_uses > 0),
    use_count        INT NOT NULL DEFAULT 0 CHECK (use_count >= 0),
    status           TEXT NOT NULL DEFAULT 'ACTIVE' CHECK (status IN ('ACTIVE', 'PAID', 'EXPIRED', 'CANCELLED')),
    expires_at       TIMESTAMPTZ NULL,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT chk_dynamic_qr_has_amount CHECK (qr_type = 'STATIC' OR amount_minor IS NOT NULL)
);

-- 2. Split Bill & Request Money
CREATE TABLE split_bills (
    id                     UUID PRIMARY KEY,
    creator_user_id        UUID NOT NULL REFERENCES users(id),
    target_wallet_id       UUID NOT NULL REFERENCES wallets(id),
    title                  TEXT NOT NULL,
    total_amount_minor     BIGINT NOT NULL CHECK (total_amount_minor > 0),
    collected_amount_minor BIGINT NOT NULL DEFAULT 0 CHECK (collected_amount_minor >= 0),
    currency               CHAR(3) NOT NULL,
    status                 TEXT NOT NULL DEFAULT 'OPEN'
                           CHECK (status IN ('OPEN', 'PARTIALLY_PAID', 'COMPLETED', 'EXPIRED', 'CANCELLED')),
    expires_at             TIMESTAMPTZ NOT NULL,
    created_at             TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at             TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE split_bill_participants (
    id                  UUID PRIMARY KEY,
    split_bill_id       UUID NOT NULL REFERENCES split_bills(id),
    participant_user_id UUID NOT NULL REFERENCES users(id),
    amount_minor        BIGINT NOT NULL CHECK (amount_minor > 0),
    status              TEXT NOT NULL DEFAULT 'PENDING'
                        CHECK (status IN ('PENDING', 'PAID', 'DECLINED', 'EXPIRED')),
    paid_tx_id          UUID NULL UNIQUE REFERENCES transactions(id),
    paid_at             TIMESTAMPTZ NULL,
    UNIQUE (split_bill_id, participant_user_id)
);

-- 3. Scheduled & Recurring Transfers
CREATE TABLE scheduled_transfers (
    id                  UUID PRIMARY KEY,
    user_id             UUID NOT NULL REFERENCES users(id),
    source_wallet_id    UUID NOT NULL REFERENCES wallets(id),
    recipient_wallet_id UUID NOT NULL REFERENCES wallets(id),
    amount_minor        BIGINT NOT NULL CHECK (amount_minor > 0),
    currency            CHAR(3) NOT NULL,
    category            TEXT NOT NULL DEFAULT 'TRANSFER',
    reference_note      TEXT NULL,
    schedule_type       TEXT NOT NULL CHECK (schedule_type IN ('ONCE', 'DAILY', 'WEEKLY', 'MONTHLY')),
    next_run_at         TIMESTAMPTZ NOT NULL,
    max_runs            INT NULL CHECK (max_runs IS NULL OR max_runs > 0),
    run_count           INT NOT NULL DEFAULT 0 CHECK (run_count >= 0),
    status              TEXT NOT NULL DEFAULT 'ACTIVE' CHECK (status IN ('ACTIVE', 'PAUSED', 'COMPLETED', 'CANCELLED')),
    created_at          TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at          TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT chk_sched_no_self_transfer CHECK (source_wallet_id <> recipient_wallet_id)
);

CREATE INDEX idx_scheduled_due ON scheduled_transfers (next_run_at) WHERE status = 'ACTIVE';

CREATE TABLE scheduled_transfer_runs (
    id                            UUID PRIMARY KEY,
    scheduled_transfer_id         UUID NOT NULL REFERENCES scheduled_transfers(id),
    run_number                    INT NOT NULL CHECK (run_number > 0),
    deterministic_idempotency_key TEXT NOT NULL UNIQUE,
    status                        TEXT NOT NULL CHECK (status IN ('PENDING', 'SUCCEEDED', 'FAILED_INSUFFICIENT_FUNDS', 'FAILED_PERMANENT')),
    retry_count                   INT NOT NULL DEFAULT 0,
    tx_id                         UUID NULL REFERENCES transactions(id),
    error_code                    TEXT NULL,
    executed_at                   TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    UNIQUE (scheduled_transfer_id, run_number)
);

-- 4. Virtual Cards & Spending Controls
CREATE TABLE virtual_cards (
    id                    UUID PRIMARY KEY,
    user_id               UUID NOT NULL REFERENCES users(id),
    linked_wallet_id      UUID NOT NULL REFERENCES wallets(id),
    card_token            TEXT NOT NULL UNIQUE,
    pan_last4             CHAR(4) NOT NULL,
    pan_encrypted         BYTEA NOT NULL,
    cvv_hash              TEXT NOT NULL,
    exp_month             SMALLINT NOT NULL CHECK (exp_month BETWEEN 1 AND 12),
    exp_year              SMALLINT NOT NULL,
    cardholder_name       TEXT NOT NULL,
    status                TEXT NOT NULL DEFAULT 'ACTIVE' CHECK (status IN ('ACTIVE', 'FROZEN', 'TERMINATED')),
    per_tx_limit_minor    BIGINT NOT NULL CHECK (per_tx_limit_minor > 0),
    daily_limit_minor     BIGINT NOT NULL CHECK (daily_limit_minor > 0),
    monthly_limit_minor   BIGINT NOT NULL CHECK (monthly_limit_minor > 0),
    allowed_mcc_json      JSONB NULL,
    online_enabled        BOOLEAN NOT NULL DEFAULT TRUE,
    international_enabled BOOLEAN NOT NULL DEFAULT FALSE,
    created_at            TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at            TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX idx_virtual_cards_user ON virtual_cards (user_id) WHERE status <> 'TERMINATED';
```

---

### 3.5 Migration `0005_kyc_risk_and_admin_governance.sql`

```sql
CREATE TABLE admin_users (
    id                    UUID PRIMARY KEY,
    email                 TEXT NOT NULL UNIQUE,
    display_name          TEXT NOT NULL,
    role                  TEXT NOT NULL CHECK (role IN (
        'SUPER_ADMIN', 'COMPLIANCE_OFFICER', 'FINOPS_MAKER', 'FINOPS_CHECKER', 'RISK_ANALYST'
    )),
    password_hash         TEXT NOT NULL,
    totp_secret_encrypted BYTEA NOT NULL,
    status                TEXT NOT NULL DEFAULT 'ACTIVE' CHECK (status IN ('ACTIVE', 'SUSPENDED')),
    created_at            TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE approval_requests (
    id               UUID PRIMARY KEY,
    action_type      TEXT NOT NULL CHECK (action_type IN (
        'KYC_APPROVE', 'KYC_REJECT', 'WALLET_FREEZE', 'WALLET_UNFREEZE', 'MANUAL_ADJUSTMENT', 'RISK_RULE_UPDATE'
    )),
    target_id        UUID NOT NULL,
    payload_json     JSONB NOT NULL,
    maker_admin_id   UUID NOT NULL REFERENCES admin_users(id),
    checker_admin_id UUID NULL REFERENCES admin_users(id),
    status           TEXT NOT NULL DEFAULT 'PENDING' CHECK (status IN ('PENDING', 'APPROVED', 'REJECTED', 'EXPIRED')),
    maker_reason     TEXT NOT NULL,
    checker_note     TEXT NULL,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    decided_at       TIMESTAMPTZ NULL,
    CONSTRAINT chk_maker_checker_distinct
        CHECK (checker_admin_id IS NULL OR checker_admin_id <> maker_admin_id)
);

CREATE INDEX idx_approvals_pending ON approval_requests (created_at DESC) WHERE status = 'PENDING';

CREATE TABLE kyc_submissions (
    id                   UUID PRIMARY KEY,
    user_id              UUID NOT NULL REFERENCES users(id),
    target_tier          TEXT NOT NULL REFERENCES kyc_tiers(tier_code),
    full_name_encrypted  BYTEA NOT NULL,
    id_number_hash       TEXT NOT NULL, -- Blind index untuk deteksi 1 NIK banyak akun
    id_number_encrypted  BYTEA NOT NULL,
    doc_front_object_key TEXT NOT NULL, -- Object key di MinIO/S3 (encrypted blob)
    doc_selfie_object_key TEXT NOT NULL,
    encrypted_dek        BYTEA NOT NULL, -- Envelope encryption DEK
    status               TEXT NOT NULL DEFAULT 'PENDING' CHECK (status IN ('PENDING', 'APPROVED', 'REJECTED')),
    approval_request_id  UUID NULL REFERENCES approval_requests(id),
    rejection_reason     TEXT NULL,
    submitted_at         TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    decided_at           TIMESTAMPTZ NULL
);

CREATE TABLE risk_rules (
    rule_code     TEXT PRIMARY KEY,
    description   TEXT NOT NULL,
    config_json   JSONB NOT NULL,
    action        TEXT NOT NULL CHECK (action IN ('FLAG', 'STEP_UP', 'BLOCK', 'FREEZE')),
    severity      TEXT NOT NULL CHECK (severity IN ('LOW', 'MEDIUM', 'HIGH', 'CRITICAL')),
    is_enabled    BOOLEAN NOT NULL DEFAULT TRUE,
    updated_at    TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE risk_cases (
    id                UUID PRIMARY KEY,
    user_id           UUID NOT NULL REFERENCES users(id),
    rule_code         TEXT NOT NULL REFERENCES risk_rules(rule_code),
    severity          TEXT NOT NULL CHECK (severity IN ('LOW', 'MEDIUM', 'HIGH', 'CRITICAL')),
    action_taken      TEXT NOT NULL,
    tx_context_json   JSONB NOT NULL,
    status            TEXT NOT NULL DEFAULT 'OPEN'
                      CHECK (status IN ('OPEN', 'INVESTIGATING', 'RESOLVED_FALSE_POSITIVE', 'RESOLVED_CONFIRMED_FRAUD')),
    assigned_admin_id UUID NULL REFERENCES admin_users(id),
    resolution_note   TEXT NULL,
    created_at        TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    resolved_at       TIMESTAMPTZ NULL
);

CREATE INDEX idx_risk_cases_open ON risk_cases (severity, created_at DESC) WHERE status IN ('OPEN', 'INVESTIGATING');
```

---

### 3.6 Migration `0006_idempotency_outbox_audit_recon.sql`

```sql
CREATE TABLE idempotency_keys (
    user_id       UUID NOT NULL REFERENCES users(id),
    key           TEXT NOT NULL,
    http_method   TEXT NOT NULL,
    http_path     TEXT NOT NULL,
    request_hash  TEXT NOT NULL,
    status        TEXT NOT NULL CHECK (status IN ('IN_PROGRESS', 'COMPLETED')),
    locked_until  TIMESTAMPTZ NOT NULL,
    response_code INT NULL,
    response_body JSONB NULL,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    expires_at    TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (user_id, key)
);

CREATE INDEX idx_idempotency_expiry ON idempotency_keys (expires_at);

CREATE TABLE outbox_events (
    id             UUID PRIMARY KEY,
    aggregate_type TEXT NOT NULL,
    aggregate_id   UUID NOT NULL,
    event_type     TEXT NOT NULL,
    payload_json   JSONB NOT NULL,
    status         TEXT NOT NULL DEFAULT 'PENDING' CHECK (status IN ('PENDING', 'RETRY', 'PUBLISHED', 'DEAD')),
    retry_count    INT NOT NULL DEFAULT 0,
    max_retries    INT NOT NULL DEFAULT 10,
    next_retry_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    last_error     TEXT NULL,
    created_at     TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    published_at   TIMESTAMPTZ NULL
);

CREATE INDEX idx_outbox_pollable ON outbox_events (next_retry_at) WHERE status IN ('PENDING', 'RETRY');

CREATE TABLE audit_logs (
    id            UUID PRIMARY KEY,
    chain_seq     BIGSERIAL NOT NULL UNIQUE,
    actor_type    TEXT NOT NULL CHECK (actor_type IN ('USER', 'ADMIN', 'SYSTEM')),
    actor_id      UUID NULL,
    action        TEXT NOT NULL,
    resource_type TEXT NOT NULL,
    resource_id   TEXT NULL,
    ip_address    INET NULL,
    device_id     UUID NULL,
    user_agent    TEXT NULL,
    metadata_json JSONB NOT NULL DEFAULT '{}'::jsonb,
    prev_hash     TEXT NOT NULL,
    entry_hash    TEXT NOT NULL UNIQUE,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TRIGGER trg_audit_logs_immutable
    BEFORE UPDATE OR DELETE ON audit_logs
    FOR EACH ROW EXECUTE FUNCTION fn_forbid_mutation();

CREATE INDEX idx_audit_actor ON audit_logs (actor_id, created_at DESC);
CREATE INDEX idx_audit_action ON audit_logs (action, created_at DESC);

CREATE TABLE reconciliation_runs (
    id                    UUID PRIMARY KEY,
    started_at            TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    finished_at           TIMESTAMPTZ NULL,
    status                TEXT NOT NULL CHECK (status IN ('RUNNING', 'CLEAN', 'DRIFT_DETECTED', 'FAILED')),
    total_wallets_checked BIGINT NOT NULL DEFAULT 0,
    global_net_sum        BIGINT NOT NULL DEFAULT 0,
    audit_chain_valid     BOOLEAN NOT NULL DEFAULT FALSE,
    discrepancy_count     INT NOT NULL DEFAULT 0
);

CREATE TABLE reconciliation_discrepancies (
    id                 UUID PRIMARY KEY,
    run_id             UUID NOT NULL REFERENCES reconciliation_runs(id),
    discrepancy_type   TEXT NOT NULL CHECK (discrepancy_type IN ('WALLET_BALANCE_DRIFT', 'TX_IMBALANCE', 'AUDIT_CHAIN_BROKEN')),
    reference_id       TEXT NOT NULL,
    expected_minor     BIGINT NULL,
    actual_minor       BIGINT NULL,
    details_json       JSONB NOT NULL,
    created_at         TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
```

---

### 3.7 Strategi Partitioning & Least-Privilege (`0007_db_roles_least_privilege.sql`)

- **Least-Privilege DB Role:** Migrasi dijalankan dengan role `migrator`; aplikasi runtime (`api` dan `worker`) berjalan dengan role `app_rw` yang **hanya diberi** `SELECT, INSERT` pada `ledger_entries` dan `audit_logs` (tidak pernah `UPDATE`, `DELETE`, `TRUNCATE`).
- **Partitioning Readiness:** Di produksi volume tinggi, `ledger_entries` dan `audit_logs` siap dipartisi bulanan (`PARTITION BY RANGE (created_at)`) — seluruh index & query wajib selalu ramah partisi atau memakai `UUIDv7` yang selaras dengan urutan waktu.
