-- ============================================================================
-- Migration 0006: Idempotency Keys, Outbox, Tamper-Evident Audit & Reconciliation
-- Authoritative Source: docs/db-schema/02-database-schema.md
-- ============================================================================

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

-- WHY: Enforce append-only immutability on tamper-evident hash-chained audit logs (INV-03).
-- Any UPDATE or DELETE attempt fails immediately with SQLSTATE 42501.
CREATE TRIGGER trg_audit_logs_immutable
    BEFORE UPDATE OR DELETE ON audit_logs
    FOR EACH ROW EXECUTE FUNCTION fn_forbid_mutation();

-- WHY: Close the PostgreSQL TRUNCATE bypass on append-only audit logs even for privileged sessions (INV-03).
CREATE TRIGGER trg_audit_logs_no_truncate
    BEFORE TRUNCATE ON audit_logs
    FOR EACH STATEMENT EXECUTE FUNCTION fn_forbid_mutation();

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
