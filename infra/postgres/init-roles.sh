#!/bin/sh
# WHY: Pre-provision the least-privilege runtime role `app_rw` during container
# initialization with the password configured in `.env`. Migration 0007 then
# grants explicit table/sequence privileges while keeping ledger_entries and
# audit_logs strictly INSERT+SELECT only.
#
# Wrapped in a subshell `( ... )` so that if PostgreSQL's docker-entrypoint.sh
# sources this file (e.g., when checked out on Windows without +x), `set -eu`
# never leaks into the parent entrypoint shell.
(
    set -eu
    app_rw_pw="${APP_RW_PASSWORD:-app_rw_local_dev_password}"

    # Pass the password via `psql -v` and `:'var'` quoting so passwords containing
    # quotes, semicolons, dollar signs, or backslashes are escaped safely with zero
    # risk of SQL syntax errors or SQL injection.
    psql -v ON_ERROR_STOP=1 \
        --username "$POSTGRES_USER" \
        --dbname "$POSTGRES_DB" \
        -v app_rw_password="$app_rw_pw" <<'EOSQL'
BEGIN;
-- Evaluate boolean so psql never echoes the raw password value to container logs.
SELECT set_config('aurelia.init_app_rw_password', :'app_rw_password', true) IS NOT NULL
    AS app_rw_password_configured;
DO $$
DECLARE
    v_password TEXT := current_setting('aurelia.init_app_rw_password');
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'app_rw') THEN
        EXECUTE format(
            'CREATE ROLE app_rw LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT PASSWORD %L',
            v_password
        );
    END IF;
END
$$;
COMMIT;
EOSQL
)
