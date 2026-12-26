-- ============================================================================
-- Migration 0007: Least-Privilege Runtime DB Role (`app_rw`)
-- Authoritative Source: docs/db-schema/02-database-schema.md & AGENTS.md INV-03
-- ============================================================================
-- WHY: Migrations run under the privileged `migrator` role, while runtime
-- services (`api`, `worker`) connect as `app_rw`. Even if an application bug
-- or SQL injection occurs, PostgreSQL RBAC provides defense-in-depth ON TOP OF
-- `fn_forbid_mutation()` triggers by denying UPDATE, DELETE, TRUNCATE, and DDL
-- on `ledger_entries` and `audit_logs` (and denying DDL across the schema).

DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'app_rw') THEN
        -- Safe fallback when migrations run before role provisioning: create `app_rw`
        -- as NOLOGIN with NO password so a hardcoded credential can NEVER be introduced
        -- into staging or production. Docker (`infra/postgres/init-roles.sh`), CI, and
        -- production IaC/KMS pre-provision `app_rw` with LOGIN and an injected secret.
        CREATE ROLE app_rw
            NOLOGIN
            NOSUPERUSER
            NOCREATEDB
            NOCREATEROLE
            NOINHERIT;
    END IF;
END $$;

DO $$
BEGIN
    EXECUTE format('GRANT CONNECT ON DATABASE %I TO app_rw', current_database());
END $$;

-- Lock down public schema creation and reset grants before issuing explicit minimal privileges.
REVOKE CREATE ON SCHEMA public FROM PUBLIC;
REVOKE ALL ON SCHEMA public FROM app_rw;
GRANT USAGE ON SCHEMA public TO app_rw;

REVOKE ALL PRIVILEGES ON ALL TABLES IN SCHEMA public FROM app_rw;
REVOKE ALL PRIVILEGES ON ALL SEQUENCES IN SCHEMA public FROM app_rw;

-- 1. Strictly APPEND-ONLY financial & audit tables: SELECT + INSERT ONLY (NEVER UPDATE/DELETE/TRUNCATE).
GRANT SELECT, INSERT ON TABLE
    ledger_entries,
    audit_logs
TO app_rw;

REVOKE UPDATE, DELETE, TRUNCATE ON TABLE
    ledger_entries,
    audit_logs
FROM app_rw, PUBLIC;

-- Required for `audit_logs.chain_seq` BIGSERIAL nextval() during INSERT.
GRANT USAGE, SELECT ON SEQUENCE audit_logs_chain_seq_seq TO app_rw;

-- 2. Read-only reference configuration table.
GRANT SELECT ON TABLE
    kyc_tiers
TO app_rw;

-- 3. Core operational & governance tables: SELECT + INSERT + UPDATE (NO DELETE, NO TRUNCATE).
GRANT SELECT, INSERT, UPDATE ON TABLE
    users,
    user_devices,
    wallets,
    transactions,
    holds,
    payment_orders,
    webhook_inbox,
    qr_payment_requests,
    split_bills,
    split_bill_participants,
    scheduled_transfers,
    scheduled_transfer_runs,
    virtual_cards,
    admin_users,
    approval_requests,
    kyc_submissions,
    risk_rules,
    risk_cases,
    outbox_events,
    reconciliation_runs,
    reconciliation_discrepancies
TO app_rw;

-- 4. Ephemeral security/idempotency tables eligible for TTL cleanup: SELECT + INSERT + UPDATE + DELETE (NO TRUNCATE).
GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE
    refresh_tokens,
    otp_challenges,
    idempotency_keys
TO app_rw;
