#!/usr/bin/env bash
# Khởi tạo Postgres cho stack v2 từ volume trống: role admin (DDL, NOLOGIN) + role app (DML),
# database riêng mỗi service, chạy migrations bằng role admin rồi cấp quyền DML cho role app.
# Chỉ chạy một lần khi volume postgres-data còn trống (cơ chế docker-entrypoint-initdb.d).
# Với deployment đã có dữ liệu, dùng scripts/setup-db-rbac.sh để áp lại phân quyền.
set -euo pipefail

psql_su() { psql -v ON_ERROR_STOP=1 --username "$POSTGRES_USER" "$@"; }

# service:database:app_password_env
for entry in \
  "catalog:cineverse_catalog:CATALOG_APP_PASSWORD" \
  "identity:cineverse_identity:IDENTITY_APP_PASSWORD" \
  "activity:cineverse_activity:ACTIVITY_APP_PASSWORD" \
  "payment:cineverse_payment:PAYMENT_APP_PASSWORD" \
  "playback:cineverse_playback:PLAYBACK_APP_PASSWORD"; do
  IFS=: read -r svc db pw_env <<<"$entry"
  admin="${svc}_admin"; app="${svc}_app"
  # Mặc định khớp DATABASE_URL mặc định trong deploy/docker-compose.yml; production phải truyền env riêng.
  app_pw="${!pw_env:-${app}_password}"
  migrations="/migrations/${svc}"

  echo ">>> ${db}: owner=${admin}, app=${app}"
  psql_su -d postgres <<SQL
DO \$\$ BEGIN
  IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = '${admin}') THEN CREATE ROLE ${admin} NOLOGIN; END IF;
  IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = '${app}') THEN CREATE ROLE ${app} LOGIN; END IF;
END \$\$;
ALTER ROLE ${app} WITH PASSWORD '${app_pw}';
SQL
  if [[ -z "$(psql_su -d postgres -tAc "SELECT 1 FROM pg_database WHERE datname = '${db}'")" ]]; then
    psql_su -d postgres -c "CREATE DATABASE ${db} OWNER ${admin};"
  else
    psql_su -d postgres -c "ALTER DATABASE ${db} OWNER TO ${admin};"
  fi
  psql_su -d "$db" -c "ALTER SCHEMA public OWNER TO ${admin}; REVOKE ALL ON SCHEMA public FROM PUBLIC;"

  for f in "$migrations"/*.sql; do
    [[ -e "$f" ]] || continue
    echo "    migrate $(basename "$f")"
    { echo "SET ROLE ${admin};"; cat "$f"; } | psql_su -d "$db"
  done

  psql_su -d "$db" <<SQL
GRANT CONNECT ON DATABASE ${db} TO ${app};
GRANT USAGE ON SCHEMA public TO ${app};
GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA public TO ${app};
GRANT USAGE, SELECT, UPDATE ON ALL SEQUENCES IN SCHEMA public TO ${app};
ALTER DEFAULT PRIVILEGES FOR ROLE ${admin} IN SCHEMA public GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO ${app};
ALTER DEFAULT PRIVILEGES FOR ROLE ${admin} IN SCHEMA public GRANT USAGE, SELECT, UPDATE ON SEQUENCES TO ${app};
SQL
done
echo ">>> Postgres bootstrap xong cho 5 service."
