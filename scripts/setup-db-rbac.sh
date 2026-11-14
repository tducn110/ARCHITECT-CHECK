#!/usr/bin/env bash
set -eo pipefail

# ==============================================================================
# CINEVERSE v2 — Database RBAC: DDL (Admin) vs DML (App) Role Separation
#
# Enforces Least-Privilege Security (CIS Benchmark / OWASP Database Security):
# - Migration / Admin Roles: Own schemas, perform DDL (CREATE, ALTER, DROP, TRUNCATE).
# - Application Runtime Roles: Restricted strictly to DML (SELECT, INSERT, UPDATE, DELETE).
#   Any attempt by an application service to DROP/ALTER table is blocked at DB level.
# ==============================================================================

DB_CONTAINER="${DB_CONTAINER:-cineverse-payment-db}"
SUPER_USER="${SUPER_USER:-payment_admin}"

echo ">>> Applying Database RBAC on ${DB_CONTAINER}..."

# Helper function to execute psql without stdin consumption
exec_sql() {
  local db="$1"
  local sql="$2"
  docker exec "${DB_CONTAINER}" psql -U "${SUPER_USER}" -d "${db}" -c "${sql}"
}

# 1. Ensure Roles Exist
CREATE_ROLES_SQL="
DO \$\$
BEGIN
  IF NOT EXISTS (SELECT FROM pg_catalog.pg_roles WHERE rolname = 'catalog_app') THEN
    CREATE ROLE catalog_app WITH LOGIN PASSWORD 'catalog_app_password';
  END IF;
  IF NOT EXISTS (SELECT FROM pg_catalog.pg_roles WHERE rolname = 'identity_app') THEN
    CREATE ROLE identity_app WITH LOGIN PASSWORD 'identity_app_password';
  END IF;
  IF NOT EXISTS (SELECT FROM pg_catalog.pg_roles WHERE rolname = 'activity_app') THEN
    CREATE ROLE activity_app WITH LOGIN PASSWORD 'activity_app_password';
  END IF;
  IF NOT EXISTS (SELECT FROM pg_catalog.pg_roles WHERE rolname = 'payment_app') THEN
    CREATE ROLE payment_app WITH LOGIN PASSWORD 'payment_app_password';
  END IF;
  IF NOT EXISTS (SELECT FROM pg_catalog.pg_roles WHERE rolname = 'playback_app') THEN
    CREATE ROLE playback_app WITH LOGIN PASSWORD 'playback_app_password';
  END IF;
END
\$\$;
"
exec_sql "postgres" "${CREATE_ROLES_SQL}"

echo ">>> Roles verified. Configuring per-database grants..."

configure_db_rbac() {
  local db="$1"
  local admin_user="$2"
  local app_user="$3"

  echo "  - Configuring ${db}: owner=${admin_user}, app=${app_user}..."
  
  # Connect grant
  exec_sql "postgres" "GRANT CONNECT ON DATABASE ${db} TO ${app_user};"

  # Schema and table grants inside database
  local GRANTS_SQL="
    GRANT USAGE ON SCHEMA public TO ${app_user};
    REVOKE CREATE ON SCHEMA public FROM ${app_user};
    GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA public TO ${app_user};
    GRANT USAGE, SELECT, UPDATE ON ALL SEQUENCES IN SCHEMA public TO ${app_user};
    ALTER DEFAULT PRIVILEGES FOR ROLE ${admin_user} IN SCHEMA public GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO ${app_user};
    ALTER DEFAULT PRIVILEGES FOR ROLE ${admin_user} IN SCHEMA public GRANT USAGE, SELECT, UPDATE ON SEQUENCES TO ${app_user};
  "
  exec_sql "${db}" "${GRANTS_SQL}"
}

configure_db_rbac "cineverse_catalog"  "catalog_admin"  "catalog_app"
configure_db_rbac "cineverse_identity" "identity_admin" "identity_app"
configure_db_rbac "cineverse_activity" "activity_admin" "activity_app"
configure_db_rbac "cineverse_payment"  "payment_admin"  "payment_app"
configure_db_rbac "cineverse_playback" "playback_admin" "playback_app"

echo ">>> Database RBAC successfully configured across all 5 microservices!"
