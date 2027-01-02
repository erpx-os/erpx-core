#!/bin/sh
set -eu
mode=${1:-check}
[ "$#" -eq 1 ] || { echo "Usage: $0 build|check|config|prepare|up" >&2; exit 2; }
case "$mode" in
  build|check|config|prepare|up) ;;
  *) echo "Usage: $0 build|check|config|prepare|up" >&2; exit 2 ;;
esac
valid_key() {
  case "$1" in
    ''|*[!a-z0-9-]*|-*|*-) return 1 ;;
    *) return 0 ;;
  esac
}
expected_key=erpx-3595247530-arm64-operator
key=${ERPX_OPERATOR_KEY:-$expected_key}
valid_key "$key" || { echo "Set ERPX_OPERATOR_KEY to a unique lowercase checkout-and-architecture-operator key." >&2; exit 2; }
[ "$key" = "$expected_key" ] || { echo "REFUSED operator-key-not-granted key=$key want=$expected_key" >&2; exit 2; }
case "$key" in *-operator) ;; *) echo "ERPX_OPERATOR_KEY must end with -operator." >&2; exit 2 ;; esac
[ -z "${ERPX_DEV_WORKSPACE_KEY:-}" ] || { echo "REFUSED leased-workspace-env-present ERPX_DEV_WORKSPACE_KEY must be unset for the isolated operator runtime." >&2; exit 2; }
ctx=${ERPX_DOCKER_CONTEXT:-colima-erpx-foundation}
dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
root=$(CDPATH= cd -- "$dir/../../.." && pwd)
compose_file=$root/ops/docker/erpx-operator/compose.yaml
image=erpx-operator-runtime-$key:local
pg_volume=$key-postgres-data
secrets_volume=$key-secrets
export ERPX_OPERATOR_KEY=$key
export COMPOSE_DISABLE_ENV_FILE=1
compose() {
  if docker --context "$ctx" compose version >/dev/null 2>&1; then
    docker --context "$ctx" compose --project-name "$key" --project-directory "$dir" -f "$compose_file" "$@"
  else
    docker-compose --context "$ctx" --project-name "$key" --project-directory "$dir" -f "$compose_file" "$@"
  fi
}
check_shape() {
  rendered=$(mktemp)
  if ! compose --profile full config --format json >"$rendered" 2>/dev/null; then rm -f "$rendered"; echo "CHECK_FAIL compose-config" >&2; exit 1; fi
  if ! python3 - "$rendered" "$key" <<'PYEOF'
import json, sys
data = json.load(open(sys.argv[1]))
key = sys.argv[2]
def fail(token):
    print("CHECK_FAIL " + token, file=sys.stderr)
    sys.exit(1)
if data.get("name") != key:
    fail("project-name:" + str(data.get("name")))
services = data.get("services") or {}
want_svc = {"workspace", "postgres", "scanner", "gateway", "private-api", "jobs", "relay-in", "relay"}
if set(services) != want_svc:
    fail("services:" + repr(sorted(services)))
ports = []
for name, svc in services.items():
    for p in svc.get("ports") or []:
        if isinstance(p, dict):
            ports.append((name, str(p.get("target", "")), str(p.get("published", "")), str(p.get("host_ip", ""))))
        else:
            parts = str(p).split(":")
            if len(parts) == 3:
                ports.append((name, parts[1], parts[2], parts[0]))
            elif len(parts) == 2:
                ports.append((name, parts[0], parts[1], ""))
            else:
                ports.append((name, str(p), "", ""))
want_ports = {("relay", "13400", "13400", "127.0.0.1"), ("relay", "13497", "13497", "127.0.0.1")}
if set(ports) != want_ports or len(ports) != 2:
    fail("publish-shape:" + repr(sorted(ports)))
pg = services.get("postgres") or {}
if pg.get("ports"):
    fail("postgres-published-port")
if pg.get("image") != "postgres:18.6-trixie@sha256:979bccfde35445db618c65107d27d08c6c21339d8dc3ad4c830c6633947be0e4":
    fail("postgres-image:" + str(pg.get("image")))
env = pg.get("environment") or {}
if isinstance(env, list):
    env = dict(item.split("=", 1) if "=" in item else (item, "") for item in env)
want_env = {"POSTGRES_USER": "postgres", "POSTGRES_DB": "postgres", "POSTGRES_PASSWORD_FILE": "/run/erpx-secrets/postgres"}
if dict(env) != want_env:
    fail("postgres-env:" + repr(env))
for role in ("gateway", "private-api", "jobs"):
    cmd = str((services.get(role) or {}).get("command") or "")
    if "ops/docker/erpx-operator/placeholder.sh" not in cmd or role not in cmd:
        fail("placeholder-command:" + role)
volumes = data.get("volumes") or {}
want_volumes = {key + "-postgres-data", key + "-secrets", key + "-runtime", key + "-node26.11.1-bun1.4.3-modules", key + "-scanner-socket", key + "-scanner-definitions", key + "-rust1.99.1-target", key + "-rust1.99.1-registry", key + "-rust1.99.1-git", key + "-rust1.99.1-sccache", key + "-bun1.4.3-cache"}
found_volumes = {(v or {}).get("name") for v in volumes.values()}
if found_volumes != want_volumes:
    fail("volumes:" + repr(sorted(str(v) for v in found_volumes)))
for kind in ("volumes", "networks"):
    for name, spec in (data.get(kind) or {}).items():
        if (spec or {}).get("external"):
            fail(kind + "-external:" + name)
text = open(sys.argv[1]).read()
for token in ("devdest", "erpx-dev-", "erpx-local-", "host.docker.internal", "0.0.0.0", "cloudflared", "3000:3000", "3001", "8080"):
    if token in text:
        fail("forbidden-token:" + token)
PYEOF
  then rm -f "$rendered"; echo "CHECK_FAIL shape" >&2; exit 1; fi
  rm -f "$rendered"
}
tunnel_running() {
  for c in erpx-local-tunnel erpx-local-proxy; do
    running=$(docker --context "$ctx" inspect --format '{{.State.Running}}' "$c" 2>/dev/null || echo missing)
    [ "$running" = true ] || { echo "CHECK_FAIL tunnel-preserve:$c running=$running" >&2; exit 1; }
  done
}
pg_password_ok() {
  file=${ERPX_OPERATOR_PG_PASSWORD_FILE:-}
  [ -n "$file" ] || { echo "REFUSED pg-password-unverified set ERPX_OPERATOR_PG_PASSWORD_FILE to a mode-0600 file of at least 32 bytes outside the repository." >&2; exit 2; }
  case "$file" in
    "$root"|"$root"/*) echo "REFUSED pg-password-inside-repository" >&2; exit 2 ;;
  esac
  python3 -c 'import os,sys; p=sys.argv[1]; st=os.stat(p); sys.exit(0 if os.path.isfile(p) and (st.st_mode & 0o777) == 0o600 and st.st_size >= 32 else 1)' "$file" || { echo "REFUSED pg-password-unverified file=$file want-mode-0600-size>=32" >&2; exit 2; }
}
seed_pg_secret() {
  file=${ERPX_OPERATOR_PG_PASSWORD_FILE:-}
  docker --context "$ctx" volume create "$secrets_volume" >/dev/null 2>&1 || true
  if docker --context "$ctx" run --rm --network=none -v "$secrets_volume:/mnt:ro" "$image" sh -c 'test -s /mnt/postgres' >/dev/null 2>&1; then
    return 0
  fi
  docker --context "$ctx" run --rm --network=none -v "$secrets_volume:/run/erpx-secrets" -v "$file:/src/postgres-password:ro" "$image" sh -c 'cp /src/postgres-password /run/erpx-secrets/postgres && chmod 600 /run/erpx-secrets/postgres && test -s /run/erpx-secrets/postgres' || { echo "REFUSED pg-secret-seed-failed volume=$secrets_volume" >&2; exit 1; }
}
pg_volume_fresh() {
  if docker --context "$ctx" volume inspect "$pg_volume" >/dev/null 2>&1; then
    docker --context "$ctx" run --rm --network=none -v "$pg_volume:/mnt/pg:ro" "$image" sh -ec 'if find /mnt/pg -name PG_VERSION -print -quit 2>/dev/null | grep -q .; then exit 1; fi' || { echo "REFUSED populated-postgres-volume volume=$pg_volume" >&2; exit 1; }
  fi
}
case "$mode" in
  build)
    docker --context "$ctx" build --pull=false -f "$root/ops/docker/erpx-operator/Dockerfile" -t "$image" "$dir"
    ;;
  config)
    check_shape
    echo "config=PASS published_ports=relay-loopback postgres=internal-only project=$key"
    ;;
  check)
    check_shape
    tunnel_running
    docker --context "$ctx" image inspect "$image" >/dev/null 2>&1 || { echo "CHECK_FAIL image-missing run-build-first" >&2; exit 1; }
    pg_volume_fresh
    echo "config=PASS image=PASS tunnel=PASS postgres_volume=fresh published_ports=relay-loopback"
    ;;
  prepare)
    [ "${ERPX_OPERATOR_CONFIRM_LAUNCH:-}" = internal-only ] || { echo "Refusing prepare: set ERPX_OPERATOR_CONFIRM_LAUNCH=internal-only for the internal-only operator stack." >&2; exit 2; }
    check_shape
    tunnel_running
    pg_password_ok
    docker --context "$ctx" image inspect "$image" >/dev/null 2>&1 || { echo "IMAGE_MISSING run-build-first" >&2; exit 1; }
    pg_volume_fresh
    seed_pg_secret
    compose up -d --no-build workspace postgres scanner
    echo "PREPARE_OK services=workspace,postgres,scanner published_ports=none volumes=fresh"
    ;;
  up)
    [ "${ERPX_OPERATOR_CONFIRM_LAUNCH:-}" = internal-only ] || { echo "Refusing launch: set ERPX_OPERATOR_CONFIRM_LAUNCH=internal-only for the internal-only operator stack." >&2; exit 2; }
    check_shape
    tunnel_running
    pg_password_ok
    docker --context "$ctx" image inspect "$image" >/dev/null 2>&1 || { echo "IMAGE_MISSING run-build-first" >&2; exit 1; }
    pg_volume_fresh
    seed_pg_secret
    compose --profile full up -d --no-build
    echo "UP_OK published_ports=127.0.0.1:13400,127.0.0.1:13497 placeholders=not-verified"
    ;;
esac
