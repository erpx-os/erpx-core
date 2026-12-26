#!/bin/sh
set -eu
mode=${1:-}
[ "$#" -eq 1 ] || { echo "Usage: $0 check|build|private-api|jobs-native|jobs" >&2; exit 2; }
case "$mode" in
  check|build|private-api|jobs-native|jobs) ;;
  *) echo "Usage: $0 check|build|private-api|jobs-native|jobs" >&2; exit 2 ;;
esac
root=/workspace/erpx
config_dir=$root/.runtime/local/config
fail() { echo "DOCKER_NATIVE_NOT_READY:$1" >&2; exit 1; }
[ "$(uname -s)" = Linux ] || fail NOT_LINUX
[ -f /.dockerenv ] || fail DOCKER_ENV_REQUIRED
[ "$(pwd)" = "$root" ] || fail WORKSPACE_CWD_REQUIRED
command -v python3 >/dev/null 2>&1 || fail PYTHON3_REQUIRED
operator=${ERPX_LOCAL_OPERATOR:-}
case "$operator" in ''|1) ;; *) fail OPERATOR_MODE_INVALID ;; esac
key=${ERPX_DEV_WORKSPACE_KEY:-}
if [ "$operator" != 1 ]; then
case "$key" in ''|*[!a-z0-9-]*|-*|*-) fail WORKSPACE_KEY_REQUIRED ;; esac
fi
for name in $(env | cut -d= -f1); do
  case "$name" in
    ERPX_DEV_WORKSPACE_KEY|ERPX_LOCAL_OPERATOR|ERPX_NODE_BIN|ERPX_BUN_BIN|ERPX_DOCKER_NATIVE_PRIVATE_API_CONFIG|ERPX_DOCKER_NATIVE_JOBS_MANIFEST|ERPX_DOCKER_NATIVE_SERVER_BIN|ERPX_DOCKER_NATIVE_TARGET_DIR|PATH|HOME|PWD|OLDPWD|SHLVL|_|HOSTNAME|CARGO_HOME|RUSTUP_HOME|RUST_VERSION) ;;
    ERPX_*|DATABASE_URL|BETTER_AUTH_SECRET) fail EXTERNAL_RUNTIME_ENVIRONMENT_FORBIDDEN:$name ;;
  esac
done
if [ "$operator" != 1 ]; then
for path in "$root"/.env "$root"/.env.*; do
  [ -e "$path" ] || continue
  [ "$path" = "$root/.env.example" ] || fail WORKSPACE_ENV_FILE_FORBIDDEN
done
lease=/run/erpx-secrets/workspace-key
[ -f "$lease" ] || fail WORKSPACE_LEASE_REQUIRED
[ "$(stat -c %a -- "$lease")" = 600 ] || fail WORKSPACE_LEASE_MODE_INVALID
[ "$(cat -- "$lease")" = "$key" ] || fail WORKSPACE_LEASE_MISMATCH
fi
api_config=${ERPX_DOCKER_NATIVE_PRIVATE_API_CONFIG:-$config_dir/private-api.json}
jobs_manifest=${ERPX_DOCKER_NATIVE_JOBS_MANIFEST:-$config_dir/databases-jobs.json}
case "$api_config" in "$config_dir"/*) ;; *) fail PRIVATE_API_CONFIG_PATH_OUTSIDE_LOCAL_CONFIG ;; esac
case "$jobs_manifest" in "$config_dir"/*) ;; *) fail JOBS_MANIFEST_PATH_OUTSIDE_LOCAL_CONFIG ;; esac
[ -f "$api_config" ] || fail PRIVATE_API_CONFIG_MISSING
[ -f "$jobs_manifest" ] || fail JOBS_MANIFEST_MISSING
[ "$(stat -c %a -- "$api_config")" = 600 ] || fail PRIVATE_API_CONFIG_MODE_INVALID
[ "$(stat -c %a -- "$jobs_manifest")" = 600 ] || fail JOBS_MANIFEST_MODE_INVALID
validation=$(python3 - "$api_config" "$jobs_manifest" "$key" "$config_dir" "$operator" <<'PYEOF'
import json
import re
import sys
from urllib.parse import urlparse

api_path, jobs_path, key, config_dir, operator = sys.argv[1:6]

def fail(token):
    print(token, file=sys.stderr)
    sys.exit(1)

phase = {}
if operator != "1":
    try:
        phase = json.load(open(config_dir + "/bootstrap-phase.json", encoding="utf8"))
    except Exception:
        fail("BOOTSTRAP_PHASE_INVALID")
    if phase.get("key") != key or phase.get("phase") != "complete" or not re.fullmatch(r"[0-9a-f]{64}", phase.get("sourceId", "")):
        fail("BOOTSTRAP_PHASE_INVALID")
db_re = re.compile(r"^erpx_dev_rust_([0-9a-f]{32})$")

def check_url(value):
    if not isinstance(value, str):
        fail("DATABASE_URL_INVALID")
    try:
        url = urlparse(value)
        port = url.port
    except Exception:
        fail("DATABASE_TARGET_INVALID")
    if url.scheme not in ("postgres", "postgresql") or url.hostname != "127.0.0.1" or port != 5432 or url.query or url.fragment or not url.username or not url.password:
        fail("DATABASE_TARGET_INVALID:expected-127.0.0.1:5432")
    match = db_re.match(url.path.lstrip("/"))
    if not match or url.path != "/erpx_dev_rust_" + match.group(1):
        fail("DATABASE_NAME_INVALID:expected-leased-devdest")
    return match.group(1)

def walk_urls(node, out):
    if isinstance(node, dict):
        for name, value in node.items():
            if name == "url" and isinstance(value, str) and value.startswith(("postgres://", "postgresql://")):
                out.append((value, node))
            else:
                walk_urls(value, out)
    elif isinstance(node, list):
        for value in node:
            walk_urls(value, out)

operator_dbs = ["erpx_dev_control", "erpx_dev_control_read", "erpx_dev_h001_write", "erpx_dev_h001_read", "erpx_dev_h002_write", "erpx_dev_h002_read", "erpx_dev_h003_write", "erpx_dev_h003_read", "erpx_dev_h004_write", "erpx_dev_h004_read"]
operator_listen = "127.0.0.1:3197"
operator_job_keys = {"CONTROL_DB": "erpx_dev_control", "CONTROL_READ_DB": "erpx_dev_control_read", "H001_DB": "erpx_dev_h001_write", "H001_READ_DB": "erpx_dev_h001_read", "H002_DB": "erpx_dev_h002_write", "H002_READ_DB": "erpx_dev_h002_read", "H003_DB": "erpx_dev_h003_write", "H003_READ_DB": "erpx_dev_h003_read", "H004_DB": "erpx_dev_h004_write", "H004_READ_DB": "erpx_dev_h004_read"}

def operator_url(value, suffix):
    if not isinstance(value, str):
        fail("OPERATOR_DATABASE_URL_INVALID")
    try:
        url = urlparse(value)
        port = url.port
    except Exception:
        fail("OPERATOR_DATABASE_TARGET_INVALID")
    if url.scheme not in ("postgres", "postgresql") or url.hostname != "127.0.0.1" or port != 5432 or url.query or url.fragment or not url.username or not url.password:
        fail("OPERATOR_DATABASE_TARGET_INVALID:expected-127.0.0.1:5432")
    db = url.path.lstrip("/")
    if url.path != "/" + db or db not in operator_dbs:
        fail("OPERATOR_DATABASE_NAME_INVALID:expected-operator-ten")
    if url.username != db + suffix:
        fail("OPERATOR_DATABASE_ROLE_INVALID:expected-scoped-role")
    return db

if operator == "1":
    try:
        operator_api = json.load(open(api_path, encoding="utf8"))
    except Exception:
        fail("PRIVATE_API_CONFIG_INVALID")
    operator_urls = []
    walk_urls(operator_api, operator_urls)
    if not operator_urls:
        fail("PRIVATE_API_DATABASE_URLS_MISSING")
    api_dbs = []
    for value, parent in operator_urls:
        if "leaseToken" in parent:
            fail("OPERATOR_LEASE_TOKEN_FORBIDDEN")
        api_dbs.append(operator_url(value, "_app"))
    if len(api_dbs) != len(set(api_dbs)):
        fail("OPERATOR_API_DATABASE_DUPLICATE")
    if set(api_dbs) != set(operator_dbs) - {"erpx_dev_control_read"}:
        fail("OPERATOR_API_DATABASE_SET_INVALID:expected-nine-scoped")
    listen = operator_api.get("listen", "")
    if listen != operator_listen:
        fail("OPERATOR_PRIVATE_API_LISTEN_INVALID")
    try:
        operator_jobs = json.load(open(jobs_path, encoding="utf8"))
    except Exception:
        fail("JOBS_MANIFEST_INVALID")
    operator_databases = operator_jobs.get("databases")
    if not isinstance(operator_databases, dict) or not operator_databases:
        fail("JOBS_MANIFEST_INVALID")
    if set(operator_databases) != set(operator_job_keys):
        fail("OPERATOR_JOBS_MANIFEST_KEYS_INVALID")
    job_dbs = []
    for name, value in operator_databases.items():
        raw = value.get("url") if isinstance(value, dict) else value
        db = operator_url(raw, "_jobs")
        if db != operator_job_keys[name]:
            fail("OPERATOR_JOBS_DATABASE_KEY_MISMATCH")
        job_dbs.append(db)
    if len(job_dbs) != len(set(job_dbs)):
        fail("OPERATOR_JOBS_DATABASE_DUPLICATE")
    print("MODE=operator")
    print(f"API_URLS={len(api_dbs)}")
    print(f"API_LISTEN={listen}")
    print(f"JOBS_URLS={len(job_dbs)}")
    print("DATABASE_TARGET=127.0.0.1:5432 class=operator-devdest")
    sys.exit(0)

try:
    api = json.load(open(api_path, encoding="utf8"))
except Exception:
    fail("PRIVATE_API_CONFIG_INVALID")
urls = []
walk_urls(api, urls)
if not urls:
    fail("PRIVATE_API_DATABASE_URLS_MISSING")
for value, parent in urls:
    token = check_url(value)
    if "leaseToken" in parent and parent["leaseToken"] != token:
        fail("DATABASE_LEASE_TOKEN_MISMATCH")
listen = api.get("listen", "")
match = re.fullmatch(r"127\.0\.0\.1:(\d+)", listen if isinstance(listen, str) else "")
if not match:
    fail("PRIVATE_API_LISTEN_INVALID:expected-127.0.0.1-port")
if int(match.group(1)) in (3000, 3001, 3100, 3197, 3443, 5432, 8080):
    fail("PRIVATE_API_LISTEN_FORBIDDEN_PORT")
try:
    jobs = json.load(open(jobs_path, encoding="utf8"))
except Exception:
    fail("JOBS_MANIFEST_INVALID")
databases = jobs.get("databases")
if not isinstance(databases, dict) or not databases:
    fail("JOBS_MANIFEST_INVALID")
for value in databases.values():
    check_url(value)
print("PHASE=complete")
print(f"API_URLS={len(urls)}")
print(f"API_LISTEN={listen}")
print(f"JOBS_URLS={len(databases)}")
print("DATABASE_TARGET=127.0.0.1:5432 class=leased-devdest")
PYEOF
)
printf '%s\n' "$validation"
listen_value=$(printf '%s\n' "$validation" | sed -n 's/^API_LISTEN=//p')
pg_tcp=$(python3 - <<'PYEOF'
import socket
import sys
try:
    with socket.create_connection(("127.0.0.1", 5432), timeout=3):
        pass
except OSError:
    print("POSTGRES_TCP=FAIL")
    sys.exit(1)
print("POSTGRES_TCP=127.0.0.1:5432 OK")
PYEOF
)
printf '%s\n' "$pg_tcp"
node_bin=/usr/local/bin/node
bun_bin=/usr/local/bin/bun
cargo_bin=/usr/local/cargo/bin/cargo
rustc_bin=/usr/local/cargo/bin/rustc
[ -x "$node_bin" ] || fail NODE_PINNED_REQUIRED
[ "$("$node_bin" --version)" = v26.11.1 ] || fail NODE_PINNED_REQUIRED
[ -x "$bun_bin" ] || fail BUN_PINNED_REQUIRED
[ "$("$bun_bin" --version)" = 1.4.3 ] || fail BUN_PINNED_REQUIRED
[ -x "$cargo_bin" ] || fail CARGO_PINNED_REQUIRED
case "$("$cargo_bin" --version)" in 'cargo 1.99.1 '*) ;; *) fail CARGO_PINNED_REQUIRED ;; esac
[ -x "$rustc_bin" ] || fail RUSTC_PINNED_REQUIRED
case "$("$rustc_bin" --version)" in 'rustc 1.99.1 '*) ;; *) fail RUSTC_PINNED_REQUIRED ;; esac
echo "TOOLCHAIN node=v26.11.1 bun=1.4.3 cargo=1.99.1 rustc=1.99.1 python3=present"
scanner_state=ABSENT
if [ -S /run/erpx-scanner/clamd.sock ]; then
  scanner_state=$(python3 - <<'PYEOF'
import os
import time
latest = 0
for name in ("daily.cvd", "daily.cld", "main.cvd", "main.cld"):
    try:
        info = os.stat("/run/erpx-clamav-definitions/" + name)
    except OSError:
        continue
    if os.path.isfile("/run/erpx-clamav-definitions/" + name):
        latest = max(latest, info.st_mtime)
print("READY" if latest and time.time() - latest <= 86400 else "STALE")
PYEOF
)
fi
echo "SCANNER_SOCKET=$scanner_state"
heif_state=ABSENT
pdftoppm_state=ABSENT
command -v heif-convert >/dev/null 2>&1 && heif_state=PRESENT
command -v pdftoppm >/dev/null 2>&1 && pdftoppm_state=PRESENT
echo "HEIF_CONVERT=$heif_state PDFTOPPM=$pdftoppm_state"
renderer_bin=/run/erpx-native/bin/erpx-render-preview
renderer_state=ABSENT
[ -x "$renderer_bin" ] && renderer_state=PRESENT
echo "RENDERER=$renderer_state"
api_ready=1
api_reasons=
if [ "$scanner_state" != READY ]; then api_ready=0; api_reasons=scanner-not-ready; fi
if grep -q previewBinary "$api_config"; then
  if [ "$renderer_state" != PRESENT ]; then api_ready=0; api_reasons="${api_reasons:+$api_reasons,}renderer-absent"; fi
  if [ "$heif_state" != PRESENT ]; then api_ready=0; api_reasons="${api_reasons:+$api_reasons,}heif-convert-absent"; fi
  if [ "$pdftoppm_state" != PRESENT ]; then api_ready=0; api_reasons="${api_reasons:+$api_reasons,}pdftoppm-absent"; fi
fi
api_reason=${api_reasons:-ready}
bin=${ERPX_DOCKER_NATIVE_SERVER_BIN:-$root/target/debug/erpx-server}
if [ "$operator" = 1 ] && [ -z "${ERPX_DOCKER_NATIVE_SERVER_BIN:-}" ] && [ -x /run/erpx-native/bin/erpx-server ]; then
  bin=/run/erpx-native/bin/erpx-server
fi
case "$bin" in
  "$root/target"/*) ;;
  /run/erpx-native/bin/erpx-server) if [ "$operator" != 1 ]; then fail SERVER_BINARY_PATH_INVALID; fi ;;
  *) fail SERVER_BINARY_PATH_INVALID ;;
esac
bin_state=MISSING
if [ -f "$bin" ]; then
  [ -x "$bin" ] || fail SERVER_BINARY_NOT_EXECUTABLE
  python3 - "$bin" <<'PYEOF' || fail SERVER_BINARY_NOT_LINUX_ELF
import sys
with open(sys.argv[1], "rb") as handle:
    magic = handle.read(4)
sys.exit(0 if magic == b"\x7fELF" else 1)
PYEOF
  probe_out=$("$bin" __docker_native_probe__ 2>&1 || true)
  bin_state=WRONG_FEATURES
  case "$probe_out" in *"private-api --development-config"*) case "$probe_out" in *"jobs --loop --database-manifest"*) bin_state=PRESENT_LINUX_ELF ;; esac ;; esac
fi
echo "SERVER_BINARY=$bin_state"
jobs_ts_ready=1
jobs_ts_reason=ready
[ -d "$root/node_modules/next" ] || { jobs_ts_ready=0; jobs_ts_reason=node-modules-absent; }
auth_file=$config_dir/bootstrap-auth-secret
if [ -f "$auth_file" ]; then
  [ "$(stat -c %a -- "$auth_file")" = 600 ] || { jobs_ts_ready=0; jobs_ts_reason=auth-secret-mode-invalid; }
  grep -Eq '^[0-9a-f]{64}$' "$auth_file" || { jobs_ts_ready=0; jobs_ts_reason=auth-secret-invalid; }
else
  jobs_ts_ready=0
  jobs_ts_reason=auth-secret-absent
fi
echo "JOBS_TS_READINESS=$jobs_ts_ready:$jobs_ts_reason"
echo "PRIVATE_API_READINESS=$api_ready:$api_reason listen=$listen_value"
echo "JOBS_NATIVE_READINESS=$bin_state"
clean_env() {
  for name in $(env | cut -d= -f1); do
    case "$name" in ERPX_*|DATABASE_URL|BETTER_AUTH_SECRET) unset "$name" ;; esac
  done
  export PATH=/usr/bin:/bin HOME=/root NODE_ENV=development
  if [ -d /opt/erpx-vips/lib ]; then export LD_LIBRARY_PATH=/opt/erpx-vips/lib; fi
}
if [ "$mode" = check ]; then
  if [ "$api_ready" = 1 ] && [ "$bin_state" = PRESENT_LINUX_ELF ]; then
    echo "RESULT=READY"
    exit 0
  fi
  echo "RESULT=NOT_READY private-api=$api_ready:$api_reason jobs-native=$bin_state jobs-ts=$jobs_ts_ready:$jobs_ts_reason" >&2
  exit 1
fi
if [ "$mode" = build ]; then
  target_dir=${ERPX_DOCKER_NATIVE_TARGET_DIR:-$root/target}
  case "$target_dir" in "$root/target"|"$root/target"/*) ;; *) fail TARGET_DIR_INVALID ;; esac
  mkdir -p "$root/.scratch/dev"
  build_log="$root/.scratch/dev/docker-native-build.log"
  started=$(date +%s)
  if ! env -i PATH=/usr/local/cargo/bin:/usr/local/bin:/usr/bin:/bin HOME=/root CARGO_HOME=/usr/local/cargo RUSTUP_HOME=/usr/local/rustup CARGO_TARGET_DIR="$target_dir" RUSTC_WRAPPER= CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 PKG_CONFIG_PATH=/opt/erpx-vips/lib/pkgconfig LD_LIBRARY_PATH=/opt/erpx-vips/lib "$cargo_bin" build --locked -j 1 -p erpx-platform-composition --no-default-features --features private-field-api,files-scan-worker,existing-business --bin erpx-server >>"$build_log" 2>&1; then
    tail -n 20 "$build_log" >&2
    fail BUILD_FAILED
  fi
  if ! env -i PATH=/usr/local/cargo/bin:/usr/local/bin:/usr/bin:/bin HOME=/root CARGO_HOME=/usr/local/cargo RUSTUP_HOME=/usr/local/rustup CARGO_TARGET_DIR="$target_dir" RUSTC_WRAPPER= CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 PKG_CONFIG_PATH=/opt/erpx-vips/lib/pkgconfig LD_LIBRARY_PATH=/opt/erpx-vips/lib "$cargo_bin" rustc --locked -j 1 -p erpx-files-server --features preview-provider --bin erpx-render-preview -- -C link-arg=-Wl,-rpath,/opt/erpx-vips/lib >>"$build_log" 2>&1; then
    tail -n 20 "$build_log" >&2
    fail RENDERER_BUILD_FAILED
  fi
  built_bin=$target_dir/debug/erpx-server
  built_renderer=$target_dir/debug/erpx-render-preview
  [ -x "$built_bin" ] || fail BUILT_SERVER_BINARY_MISSING
  [ -x "$built_renderer" ] || fail BUILT_RENDERER_BINARY_MISSING
  mkdir -p /run/erpx-native/bin
  cp -- "$built_bin" "/run/erpx-native/bin/erpx-server.tmp.$$"
  chmod 555 "/run/erpx-native/bin/erpx-server.tmp.$$"
  mv -- "/run/erpx-native/bin/erpx-server.tmp.$$" /run/erpx-native/bin/erpx-server
  cp -- "$built_renderer" "/run/erpx-native/bin/erpx-render-preview.tmp.$$"
  chmod 555 "/run/erpx-native/bin/erpx-render-preview.tmp.$$"
  mv -- "/run/erpx-native/bin/erpx-render-preview.tmp.$$" "$renderer_bin"
  elapsed=$(( $(date +%s) - started ))
  echo "BUILD=OK elapsed_seconds=$elapsed server=/run/erpx-native/bin/erpx-server renderer=/run/erpx-native/bin/erpx-render-preview"
  exit 0
fi
[ "$bin_state" = PRESENT_LINUX_ELF ] || fail SERVER_BINARY_MISSING_OR_NOT_LINUX_ELF
if [ "$mode" = private-api ]; then
  [ "$api_ready" = 1 ] || fail PRIVATE_API_NOT_READY:$api_reason
  [ -x /usr/bin/setpriv ] || fail SETPRIV_REQUIRED
  published=/run/erpx-native/bin/erpx-server
  mkdir -p /run/erpx-native/bin /run/erpx-native/config /run/erpx-native-files-tmp
  chown 65532:65532 /run/erpx-native/config /run/erpx-native-files-tmp
  chmod 700 /run/erpx-native/config /run/erpx-native-files-tmp
  if [ ! -x "$published" ] || ! cmp -s -- "$bin" "$published"; then
    cp -- "$bin" "/run/erpx-native/bin/erpx-server.tmp.$$"
    chmod 555 "/run/erpx-native/bin/erpx-server.tmp.$$"
    mv -- "/run/erpx-native/bin/erpx-server.tmp.$$" "$published"
  fi
  cp -- "$api_config" "/run/erpx-native/config/api.json.tmp.$$"
  chown 65532:65532 "/run/erpx-native/config/api.json.tmp.$$"
  chmod 600 "/run/erpx-native/config/api.json.tmp.$$"
  mv -- "/run/erpx-native/config/api.json.tmp.$$" /run/erpx-native/config/api.json
  clean_env
  echo "DOCKER_NATIVE_PRIVATE_API_START listen=$listen_value"
  exec /usr/bin/setpriv --reuid=65532 --regid=65532 --groups=1000 --no-new-privs "$published" private-api --development-config /run/erpx-native/config/api.json
fi
if [ "$mode" = jobs-native ]; then
  clean_env
  export PATH=/usr/local/bin:/usr/bin:/bin
  echo "DOCKER_NATIVE_JOBS_NATIVE_START holdings=manifest-validated"
  exec "$bin" jobs --loop --database-manifest "$jobs_manifest"
fi
if [ "$mode" = jobs ]; then
  [ "$jobs_ts_ready" = 1 ] || fail JOBS_TS_NOT_READY:$jobs_ts_reason
  clean_env
  export PATH=/usr/local/bin:/usr/bin:/bin HOME=/root NODE_ENV=development
  export ERPX_NODE_BIN="$node_bin"
  export ERPX_DATA_DIR="$root/.runtime/local"
  export ERPX_DATABASE_MANIFEST="$jobs_manifest"
  export ERPX_JOBS_DATABASE_MANIFEST="$jobs_manifest"
  export ERPX_NATIVE_SERVER_BIN="$bin"
  export ERPX_PUBLIC_ORIGIN=https://account.erpx.localhost:3443
  export ERPX_ENVIRONMENT=local
  BETTER_AUTH_SECRET=$(cat -- "$auth_file")
  export BETTER_AUTH_SECRET
  echo "DOCKER_NATIVE_JOBS_START"
  exec "$bun_bin" --no-env-file scripts/local/dev-jobs.ts
fi
fail UNKNOWN_MODE
