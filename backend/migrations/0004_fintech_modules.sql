-- ============================================================================
-- Migration 0004: Fintech Modules (QR Pay, Split Bill, Scheduled, Virtual Card)
-- Authoritative Source: docs/db-schema/02-database-schema.md
-- ============================================================================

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
