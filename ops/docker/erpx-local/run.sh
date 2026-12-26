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
local_key=${ERPX_LOCAL_KEY:-}
valid_key "$local_key" || { echo "Set ERPX_LOCAL_KEY to a unique lowercase checkout-and-architecture-local key." >&2; exit 2; }
case "$local_key" in *-local) ;; *) echo "ERPX_LOCAL_KEY must end with -local." >&2; exit 2 ;; esac
expected_operator_key=erpx-3595247530-arm64-operator
operator_key=${ERPX_OPERATOR_KEY:-$expected_operator_key}
valid_key "$operator_key" || { echo "Set ERPX_OPERATOR_KEY to erpx-3595247530-arm64-operator." >&2; exit 2; }
[ "$operator_key" = "$expected_operator_key" ] || { echo "REFUSED operator-key-not-granted key=$operator_key want=$expected_operator_key" >&2; exit 2; }
[ -z "${ERPX_DEV_WORKSPACE_KEY:-}" ] || { echo "REFUSED leased-workspace-env-present ERPX_DEV_WORKSPACE_KEY must be unset for the operator-joined local stack." >&2; exit 2; }
ctx=${ERPX_DOCKER_CONTEXT:-colima-erpx-foundation}
dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
root=$(CDPATH= cd -- "$dir/../../.." && pwd)
compose_file=$root/ops/docker/erpx-local/compose.yaml
image=erpx-local-runtime-$local_key:local
netns_container=$operator_key-workspace-1
export ERPX_OPERATOR_KEY=$operator_key
export COMPOSE_DISABLE_ENV_FILE=1
compose() {
  if docker --context "$ctx" compose version >/dev/null 2>&1; then
    docker --context "$ctx" compose --project-directory "$dir" -f "$compose_file" "$@"
  else
    docker-compose --context "$ctx" --project-directory "$dir" -f "$compose_file" "$@"
  fi
}
check_shape() {
  rendered=$(mktemp)
  if ! compose --profile full config --format json >"$rendered" 2>/dev/null; then rm -f "$rendered"; echo "CHECK_FAIL compose-config" >&2; exit 1; fi
  if ! python3 - "$rendered" "$local_key" "$operator_key" <<'PYEOF'
import json, sys
data = json.load(open(sys.argv[1]))
local_key = sys.argv[2]
operator_key = sys.argv[3]
def fail(token):
    print("CHECK_FAIL " + token, file=sys.stderr)
    sys.exit(1)
if data.get("name") != "erpx-local-" + local_key:
    fail("project-name:" + str(data.get("name")))
services = data.get("services") or {}
want_svc = {"workspace", "scanner", "web", "private-api", "jobs-native", "jobs", "relay-in", "relay"}
if set(services) != want_svc:
    fail("services:" + repr(sorted(services)))
if (services.get("workspace") or {}).get("network_mode") != "container:" + operator_key + "-workspace-1":
    fail("workspace-network-mode:" + str((services.get("workspace") or {}).get("network_mode")))
for role in ("scanner", "web", "private-api", "jobs-native", "jobs", "relay-in"):
    if (services.get(role) or {}).get("network_mode") != "service:workspace":
        fail("network-mode:" + role)
relay_nets = (services.get("relay") or {}).get("networks") or {}
if set(relay_nets) != {"operator"}:
    fail("relay-networks:" + repr(sorted(relay_nets)))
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
want_ports = {("relay", "3100", "3100", "127.0.0.1"), ("relay", "3197", "3197", "127.0.0.1")}
if set(ports) != want_ports or len(ports) != 2:
    fail("publish-shape:" + repr(sorted(ports)))
for name, svc in services.items():
    env = svc.get("environment") or {}
    if isinstance(env, list):
        env = dict(item.split("=", 1) if "=" in item else (item, "") for item in env)
    if "ERPX_DEV_WORKSPACE_KEY" in env:
        fail("leased-env:" + name)
    if name in ("workspace", "web", "private-api", "jobs-native", "jobs") and str(env.get("ERPX_LOCAL_OPERATOR")) != "1":
        fail("operator-env:" + name)
volumes = data.get("volumes") or {}
prefix = "erpx-local-" + local_key + "-"
want_volumes = {prefix + suffix for suffix in ("runtime", "node26.11.1-bun1.4.3-modules", "native-files", "scanner-socket", "scanner-definitions", "rust1.99.1-target", "rust1.99.1-registry", "rust1.99.1-git", "rust1.99.1-sccache", "bun1.4.3-cache")}
found_volumes = {(v or {}).get("name") for v in volumes.values()}
if found_volumes != want_volumes:
    fail("volumes:" + repr(sorted(str(v) for v in found_volumes)))
for name, spec in volumes.items():
    if (spec or {}).get("external"):
        fail("volume-external:" + name)
networks = data.get("networks") or {}
if set(networks) != {"operator"}:
    fail("networks:" + repr(sorted(networks)))
op_net = networks.get("operator") or {}
if not op_net.get("external") or op_net.get("name") != operator_key + "_default":
    fail("operator-network:" + repr(op_net))
if data.get("secrets"):
    fail("secrets-present")
text = open(sys.argv[1]).read()
for token in ("devdest", "erpx-dev-", "ERPX_DEV_WORKSPACE_KEY", "_secrets", "/run/erpx-secrets", "host.docker.internal"):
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
case "$mode" in
  build)
    docker --context "$ctx" build --pull=false -f "$root/ops/docker/erpx-local/Dockerfile" -t "$image" "$dir"
    ;;
  config)
    check_shape
    echo "config=PASS published_ports=relay-loopback netns=operator-workspace"
    ;;
  check)
    check_shape
    tunnel_running
    docker --context "$ctx" image inspect "$image" >/dev/null 2>&1 || { echo "CHECK_FAIL image-missing run-build-first" >&2; exit 1; }
    docker --context "$ctx" container inspect "$netns_container" >/dev/null 2>&1 || { echo "CHECK_FAIL operator-workspace-missing" >&2; exit 1; }
    docker --context "$ctx" run --rm --network=none "$image" sh -ec '
      test "$(node --version)" = v26.11.1 || exit 11
      test "$(bun --version)" = 1.4.3 || exit 12
      rustc --version | grep -q "^rustc 1\.99\.1 " || exit 13
      cargo --version | grep -q "^cargo 1\.99\.1 " || exit 14
      for c in lsof ps git pkg-config sccache dx tesseract pdftotext pdfinfo pdftoppm heif-convert setpriv socat python3; do test -x "$(command -v "$c")" || { echo "missing:$c" >&2; exit 15; }; done
      PKG_CONFIG_PATH=/opt/erpx-vips/lib/pkgconfig pkg-config --modversion vips | grep -qx 8.18.7 || exit 16
      python3 -c "import json, socket, sqlite3" || exit 17
    ' || { echo "CHECK_FAIL toolchain-probe" >&2; exit 1; }
    db_state=absent
    if docker --context "$ctx" volume inspect "erpx-local-${local_key}-runtime" >/dev/null 2>&1; then
      db_state=$(docker --context "$ctx" run --rm --network=none -v "erpx-local-${local_key}-runtime:/mnt/runtime:ro" "$image" python3 -c '
import json,os
from urllib.parse import urlparse
want=set("erpx_dev_control erpx_dev_control_read erpx_dev_h001_write erpx_dev_h001_read erpx_dev_h002_write erpx_dev_h002_read erpx_dev_h003_write erpx_dev_h003_read erpx_dev_h004_write erpx_dev_h004_read".split())
found=set()
present=False
try:
    for fn in ("databases.json","databases-jobs.json","private-api.json"):
        p="/mnt/runtime/config/"+fn
        if not os.path.exists(p):
            continue
        present=True
        stack=[json.load(open(p))]
        while stack:
            x=stack.pop()
            if isinstance(x,str):
                if x.startswith("postgres://") or x.startswith("postgresql://"):
                    db=urlparse(x).path.lstrip("/")
                    if db:
                        found.add(db)
            elif isinstance(x,dict):
                stack.extend(x.values())
            elif isinstance(x,list):
                stack.extend(x)
except Exception:
    print("PARSE_ERROR")
    raise SystemExit
if not present:
    print("ABSENT")
elif found==want:
    print("EXACT_TEN")
else:
    print("MISMATCH:"+",".join(sorted(found)))
' 2>/dev/null) || db_state=PARSE_ERROR
    fi
    case "$db_state" in
      EXACT_TEN) db_label=exact-ten ;;
      ABSENT) db_label=absent ;;
      MISMATCH:*) echo "CHECK_FAIL databases-mismatch $db_state" >&2; exit 1 ;;
      *) echo "CHECK_FAIL databases-parse" >&2; exit 1 ;;
    esac
    echo "config=PASS toolchain=PASS tunnel=PASS published_ports=relay-loopback databases=$db_label netns=operator-workspace"
    ;;
  prepare)
    [ "${ERPX_LOCAL_CONFIRM_LAUNCH:-}" = internal-only ] || { echo "Refusing prepare: set ERPX_LOCAL_CONFIRM_LAUNCH=internal-only for the internal-only stack." >&2; exit 2; }
    check_shape
    tunnel_running
    docker --context "$ctx" image inspect "$image" >/dev/null 2>&1 || { echo "IMAGE_MISSING run-build-first" >&2; exit 1; }
    docker --context "$ctx" container inspect "$netns_container" >/dev/null 2>&1 || { echo "OPERATOR_WORKSPACE_MISSING" >&2; exit 1; }
    compose up -d --no-build workspace scanner
    echo "PREPARE_OK services=workspace,scanner published_ports=none"
    ;;
  up)
    [ "${ERPX_LOCAL_CONFIRM_LAUNCH:-}" = internal-only ] || { echo "Refusing launch: set ERPX_LOCAL_CONFIRM_LAUNCH=internal-only for the internal-only stack." >&2; exit 2; }
    check_shape
    tunnel_running
    docker --context "$ctx" image inspect "$image" >/dev/null 2>&1 || { echo "IMAGE_MISSING run-build-first" >&2; exit 1; }
    compose --profile full up -d --no-build
    echo "UP_OK published_ports=127.0.0.1:3100,127.0.0.1:3197"
    ;;
esac
