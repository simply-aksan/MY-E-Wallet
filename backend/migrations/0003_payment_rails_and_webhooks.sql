-- ============================================================================
-- Migration 0003: External Payment Rails & Webhook Deduplication Inbox
-- Authoritative Source: docs/db-schema/02-database-schema.md
-- ============================================================================

CREATE TABLE payment_orders (
    id                    UUID PRIMARY KEY,
    user_id               UUID NOT NULL REFERENCES users(id),
    direction             TEXT NOT NULL CHECK (direction IN ('DEPOSIT', 'WITHDRAW')),
    provider              TEXT NOT NULL, -- e.g. 'MOCK_GATEWAY', 'XENDIT', 'MIDTRANS'
    provider_ref          TEXT NOT NULL UNIQUE,
    payment_method        TEXT NOT NULL, -- e.g. 'VA_BCA', 'QRIS', 'BANK_TRANSFER'
    destination_encrypted BYTEA NULL,    -- Encrypted destination bank account (for WITHDRAW)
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
