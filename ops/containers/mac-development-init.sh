#!/bin/sh
set -eu

case "$ERPX_LOCAL_APP_USER" in
  erpx_local_*) ;;
  *)
    echo "refusing unexpected ERPX_LOCAL_APP_USER" >&2
    exit 1
    ;;
esac

case "$ERPX_LOCAL_APP_USER" in
  *[!a-z0-9_]*)
    echo "refusing ERPX_LOCAL_APP_USER with unsafe characters" >&2
    exit 1
    ;;
esac

psql -v ON_ERROR_STOP=1 \
  --username "$POSTGRES_USER" \
  --dbname "$POSTGRES_DB" \
  -v app_user="$ERPX_LOCAL_APP_USER" \
  -v db_name="$POSTGRES_DB" <<'SQL'
\getenv app_password ERPX_LOCAL_APP_PASSWORD
CREATE ROLE :"app_user" LOGIN PASSWORD :'app_password';
GRANT CONNECT ON DATABASE :"db_name" TO :"app_user";
GRANT USAGE, CREATE ON SCHEMA public TO :"app_user";
GRANT ALL PRIVILEGES ON ALL TABLES IN SCHEMA public TO :"app_user";
GRANT ALL PRIVILEGES ON ALL SEQUENCES IN SCHEMA public TO :"app_user";
ALTER DEFAULT PRIVILEGES IN SCHEMA public GRANT ALL ON TABLES TO :"app_user";
ALTER DEFAULT PRIVILEGES IN SCHEMA public GRANT ALL ON SEQUENCES TO :"app_user";
SQL
