-- ============================================================================
-- Migration 0005: e-KYC, Fraud/Risk Engine & Admin Maker-Checker Governance
-- Authoritative Source: docs/db-schema/02-database-schema.md
-- ============================================================================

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
    -- WHY: Prevent single rogue insider from self-approving sensitive actions (KYC approval,
    -- wallet freeze, manual ledger adjustment) by enforcing dual-control at the DB constraint level (INV-10).
    CONSTRAINT chk_maker_checker_distinct
        CHECK (checker_admin_id IS NULL OR checker_admin_id <> maker_admin_id)
);

CREATE INDEX idx_approvals_pending ON approval_requests (created_at DESC) WHERE status = 'PENDING';

CREATE TABLE kyc_submissions (
    id                    UUID PRIMARY KEY,
    user_id               UUID NOT NULL REFERENCES users(id),
    target_tier           TEXT NOT NULL REFERENCES kyc_tiers(tier_code),
    full_name_encrypted   BYTEA NOT NULL,
    id_number_hash        TEXT NOT NULL, -- Blind index to detect 1 national ID across multiple accounts
    id_number_encrypted   BYTEA NOT NULL,
    doc_front_object_key  TEXT NOT NULL, -- Object key in MinIO/S3 (encrypted blob)
    doc_selfie_object_key TEXT NOT NULL,
    encrypted_dek         BYTEA NOT NULL, -- Envelope encryption DEK
    status                TEXT NOT NULL DEFAULT 'PENDING' CHECK (status IN ('PENDING', 'APPROVED', 'REJECTED')),
    approval_request_id   UUID NULL REFERENCES approval_requests(id),
    rejection_reason      TEXT NULL,
    submitted_at          TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    decided_at            TIMESTAMPTZ NULL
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
