#!/usr/bin/env bash
set -euo pipefail
# A non-superuser owns the application schema and may apply embedded migrations.
psql --username "$POSTGRES_USER" --dbname "$POSTGRES_DB" --set ON_ERROR_STOP=1 --set app_password="$APP_DB_PASSWORD" <<'SQL'
CREATE ROLE center_ai_app LOGIN PASSWORD :'app_password' NOSUPERUSER NOCREATEDB NOCREATEROLE;
GRANT CONNECT ON DATABASE center_ai TO center_ai_app;
ALTER SCHEMA public OWNER TO center_ai_app;
SQL
