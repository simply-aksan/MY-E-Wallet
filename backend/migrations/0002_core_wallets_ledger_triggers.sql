-- ============================================================================
-- Migration 0002: Core Wallets, Double-Entry Ledger, Holds, Triggers & Shards
-- Authoritative Source: docs/db-schema/02-database-schema.md
-- ============================================================================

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
    -- WHY: User wallets must never go negative (prevents double-spend overdrafts at DB layer),
    -- while SYSTEM_* clearing wallets naturally carry contra/negative balances in double-entry accounting.
    CONSTRAINT chk_user_wallet_non_negative
        CHECK (account_class LIKE 'SYSTEM_%' OR balance_minor >= 0),
    -- WHY: Enforce strict ownership separation so USER_* wallets always belong to a user
    -- and SYSTEM_* clearing shards can never be accidentally attached to a user row.
    CONSTRAINT chk_wallet_owner_matches_class
        CHECK (
            (account_class LIKE 'USER_%' AND user_id IS NOT NULL)
            OR (account_class LIKE 'SYSTEM_%' AND user_id IS NULL)
        )
);

-- WHY: Partial unique indexes prevent NULL-uniqueness pitfalls (PostgreSQL treats NULL != NULL)
-- while allowing multiple USER_POCKET rows per user and enforcing exactly one primary/hold wallet per currency.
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

-- WHY: Scope idempotency keys strictly per user so User A and User B cannot collide or probe
-- each other's client-generated idempotency keys (INV-07).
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

-- TRIGGER 1: Strict Immutability on append-only tables (`ledger_entries` & `audit_logs`)
-- WHY: Financial ledger entries and audit trails must never be altered or erased in place (INV-03).
-- Corrections MUST be posted as new compensating transactions linked via `parent_transaction_id`.
-- Raising SQLSTATE 42501 (insufficient_privilege) blocks even privileged sessions at the engine layer.
CREATE OR REPLACE FUNCTION fn_forbid_mutation() RETURNS TRIGGER AS $$
BEGIN
    RAISE EXCEPTION 'Table % is strictly append-only; % is forbidden', TG_TABLE_NAME, TG_OP
        USING ERRCODE = '42501';
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER trg_ledger_entries_immutable
    BEFORE UPDATE OR DELETE ON ledger_entries
    FOR EACH ROW EXECUTE FUNCTION fn_forbid_mutation();

-- WHY: PostgreSQL does not fire row-level BEFORE UPDATE/DELETE triggers on TRUNCATE.
-- A statement-level BEFORE TRUNCATE trigger closes the loophole even for privileged roles (INV-03).
CREATE TRIGGER trg_ledger_entries_no_truncate
    BEFORE TRUNCATE ON ledger_entries
    FOR EACH STATEMENT EXECUTE FUNCTION fn_forbid_mutation();

-- TRIGGER 2: Deferred Double-Entry Zero-Sum + Currency Integrity Check on COMMIT
-- WHY: Prevents money creation/destruction and cross-currency corruption at the database commit
-- boundary (INV-02). Declared DEFERRABLE INITIALLY DEFERRED so all legs of a multi-row transaction
-- can be inserted inside one ACID block, and PostgreSQL verifies SUM(CREDIT) - SUM(DEBIT) = 0,
-- count >= 2, and uniform currency atomically before COMMIT succeeds.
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

-- WHY: Seed 64 sharded IDR clearing wallets (16 shards x 4 classes) so concurrent top-ups,
-- withdrawals, fees, and card settlements never contend on a single hot SYSTEM wallet row (INV-04).
INSERT INTO wallets (
    id,
    user_id,
    account_class,
    shard_key,
    currency,
    label,
    balance_minor,
    last_seq,
    status
)
SELECT
    (
        substr(hash_src.h, 1, 8) || '-' ||
        substr(hash_src.h, 9, 4) || '-' ||
        '5' || substr(hash_src.h, 14, 3) || '-' ||
        'a' || substr(hash_src.h, 18, 3) || '-' ||
        substr(hash_src.h, 21, 12)
    )::uuid AS id,
    NULL AS user_id,
    c.account_class,
    s.shard_key::smallint,
    'IDR'::char(3) AS currency,
    c.account_class || '_IDR_SHARD_' || lpad(s.shard_key::text, 2, '0') AS label,
    0::bigint AS balance_minor,
    0::bigint AS last_seq,
    'ACTIVE' AS status
FROM (
    VALUES
        ('SYSTEM_DEPOSIT'),
        ('SYSTEM_WITHDRAW'),
        ('SYSTEM_FEE_REVENUE'),
        ('SYSTEM_CARD_SETTLEMENT')
) AS c(account_class)
CROSS JOIN generate_series(0, 15) AS s(shard_key)
CROSS JOIN LATERAL (
    SELECT md5('aurelia-pay:system-wallet:' || c.account_class || ':IDR:' || s.shard_key::text) AS h
) AS hash_src;
