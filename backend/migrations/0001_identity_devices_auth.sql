-- ============================================================================
-- Migration 0001: Identity, KYC Tiers, Devices, Refresh Tokens & OTP Challenges
-- Authoritative Source: docs/db-schema/02-database-schema.md
-- ============================================================================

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
