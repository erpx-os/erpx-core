#!/bin/sh
set -eu
mode=${1:-contract}
[ "$#" -le 1 ] || { echo "Usage: $0 contract|prepare|verify" >&2; exit 2; }
case "$mode" in
  contract|prepare|verify) ;;
  *) echo "Usage: $0 contract|prepare|verify" >&2; exit 2 ;;
esac
root=/workspace/erpx
data_dir=$root/.runtime/local
config_dir=$data_dir/config
files_dir=$data_dir/files
native_root=/workspace/erpx-native-files
fail() { echo "PROVISION_FAIL:$1" >&2; exit 1; }
[ "${ERPX_LOCAL_OPERATOR:-}" = 1 ] || fail OPERATOR_MODE_REQUIRED
[ "$(uname -s)" = Linux ] || fail NOT_LINUX
[ -f /.dockerenv ] || fail DOCKER_ENV_REQUIRED
[ "$(pwd)" = "$root" ] || fail WORKSPACE_CWD_REQUIRED
command -v python3 >/dev/null 2>&1 || fail PYTHON3_REQUIRED
for name in $(env | cut -d= -f1); do
  case "$name" in
    ERPX_LOCAL_OPERATOR|ERPX_OPERATOR_KEY|ERPX_DEV_WORKSPACE_KEY|ERPX_FOUNDATION_KEY|ERPX_NODE_BIN|ERPX_BUN_BIN|PATH|HOME|PWD|OLDPWD|SHLVL|_|HOSTNAME|CARGO_HOME|RUSTUP_HOME|RUST_VERSION|SCCACHE_DIR|CARGO_INCREMENTAL|LANG|LC_ALL|TERM) ;;
    ERPX_*|DATABASE_URL|BETTER_AUTH_SECRET) fail EXTERNAL_RUNTIME_ENVIRONMENT_FORBIDDEN:$name ;;
  esac
done
[ -z "${ERPX_OPERATOR_KEY:-}" ] || [ "$ERPX_OPERATOR_KEY" = erpx-3595247530-arm64-operator ] || fail OPERATOR_KEY_MISMATCH
volume_name=
if [ "$mode" != contract ]; then
  mount_pair=$(python3 -c 'import sys
for line in open("/proc/self/mountinfo", encoding="utf8"):
    parts = line.split()
    if len(parts) > 4 and parts[4] in ("/workspace/erpx/.runtime/local", "/workspace/erpx/.runtime/operator") and "/docker/volumes/" in parts[3]:
        print(parts[4] + " " + parts[3].split("/docker/volumes/", 1)[1].split("/", 1)[0])
        break')
  mount_point=${mount_pair%% *}
  volume_name=${mount_pair#* }
  case "$volume_name" in
    *devdest*) fail LEASED_DEVDEST_VOLUME_FORBIDDEN:$volume_name ;;
  esac
  if [ "$mount_point" = /workspace/erpx/.runtime/operator ]; then
    [ "$volume_name" = erpx-3595247530-arm64-operator-runtime ] || fail RUNTIME_VOLUME_MISMATCH
    [ -z "${ERPX_DEV_WORKSPACE_KEY:-}" ] || fail LEASED_WORKSPACE_ENV_FORBIDDEN
    data_dir=$root/.runtime/operator
  elif [ "$mount_point" = /workspace/erpx/.runtime/local ]; then
    case "$volume_name" in
      erpx-local-*-local-runtime) ;;
      *) fail RUNTIME_VOLUME_MISMATCH ;;
    esac
    data_dir=$root/.runtime/local
  else
    fail RUNTIME_VOLUME_MISMATCH
  fi
  config_dir=$data_dir/config
  files_dir=$data_dir/files
  for path in "$config_dir/native-leases.json" "$config_dir/bootstrap-phase.json" "$config_dir/legal-runtime.json" "$config_dir/dev-container-credentials.json"; do
    [ ! -e "$path" ] || fail LEASED_UNIVERSE_DETECTED:$path
  done
fi
prepare() {
python3 - "$root" "$config_dir" "$files_dir" "$native_root" "$volume_name" <<'PYEOF'
import copy
import json
import os
import re
import secrets
import stat
import sys
from urllib.parse import quote, urlparse

root, cfg, files_dir, native_root, volume = sys.argv[1:6]
src_dir = root + "/.runtime/local-test/config"
bindings = ["CONTROL_DB", "CONTROL_READ_DB", "H001_DB", "H001_READ_DB", "H002_DB", "H002_READ_DB", "H003_DB", "H003_READ_DB", "H004_DB", "H004_READ_DB"]
db_of = {"CONTROL_DB": "erpx_dev_control", "CONTROL_READ_DB": "erpx_dev_control_read"}
for n in ("001", "002", "003", "004"):
    db_of[f"H{n}_DB"] = f"erpx_dev_h{n}_write"
    db_of[f"H{n}_READ_DB"] = f"erpx_dev_h{n}_read"
dbs = [db_of[b] for b in bindings]
kinds = {"databases.json": "app", "databases-jobs.json": "jobs", "databases-migrations.json": "migration"}
expected_slots = [
    {"id": "h001", "write": "H001_DB", "read": "H001_READ_DB", "files": "H001_FILES"},
    {"id": "h002", "write": "H002_DB", "read": "H002_READ_DB", "files": "H002_FILES"},
    {"id": "h003", "write": "H003_DB", "read": "H003_READ_DB", "files": "H003_FILES", "internal": True},
    {"id": "h004", "write": "H004_DB", "read": "H004_READ_DB", "files": "H004_FILES"},
]
hex64 = re.compile(r"^[0-9a-f]{64}$")

def fail(token):
    print(f"PROVISION_FAIL:{token}", file=sys.stderr)
    sys.exit(1)

def read_source(path):
    try:
        fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW)
    except OSError:
        fail("SOURCE_MISSING:" + os.path.basename(path))
    if not stat.S_ISREG(os.fstat(fd).st_mode):
        fail("SOURCE_NOT_REGULAR:" + os.path.basename(path))
    try:
        with os.fdopen(fd, encoding="utf8") as handle:
            return json.load(handle)
    except SystemExit:
        raise
    except Exception:
        fail("SOURCE_INVALID_JSON:" + os.path.basename(path))

def parse_url(value, binding, kind):
    if not isinstance(value, str):
        fail(f"DATABASE_URL_INVALID:{binding}")
    try:
        url = urlparse(value)
        port = url.port
    except Exception:
        fail(f"DATABASE_URL_INVALID:{binding}")
    db = db_of[binding]
    role = f"{db}_{kind}"
    if url.path.lstrip("/").startswith("erpx_dev_rust_") or (url.username or "").startswith("erpx_dev_rust_"):
        fail(f"LEASED_DATABASE_FORBIDDEN:{binding}")
    if url.username in ("postgres", "erpx_test_admin", "erpx_dev_admin", "erpx_operator_admin"):
        fail(f"SHARED_ROLE_REUSE:{binding}")
    if url.scheme not in ("postgres", "postgresql") or url.hostname != "127.0.0.1" or port != 5432 or url.query or url.fragment or url.path != "/" + db or url.username != role or not url.password:
        fail(f"DATABASE_TARGET_INVALID:{binding}")
    return role, url.password

provisioning = read_source(src_dir + "/provisioning.json")
if not isinstance(provisioning, dict):
    fail("PROVISIONING_INVALID")
expected_roles = {f"{db}_{kind}" for db in dbs for kind in ("app", "jobs", "migration")}
for role, value in provisioning.items():
    if role.startswith("erpx_dev_rust_"):
        fail(f"LEASED_DATABASE_FORBIDDEN:{role}")
    if role in ("postgres", "erpx_test_admin", "erpx_dev_admin", "erpx_operator_admin"):
        fail(f"SHARED_ROLE_REUSE:{role}")
    if not isinstance(value, str) or not 16 <= len(value) <= 256 or any(c.isspace() or ord(c) < 32 for c in value):
        fail(f"PROVISIONING_VALUE_INVALID:{role}")
if set(provisioning.keys()) != expected_roles:
    fail("PROVISIONING_ROLE_SET_MISMATCH")

prepared = {}
for name, kind in kinds.items():
    doc = read_source(src_dir + "/" + name)
    if not isinstance(doc, dict) or doc.get("version") != 1 or not isinstance(doc.get("databases"), dict) or set(doc["databases"].keys()) != set(bindings) or doc.get("slots") != expected_slots:
        fail(f"SOURCE_MANIFEST_INVALID:{name}")
    for binding in bindings:
        role, password = parse_url(doc["databases"][binding], binding, kind)
        if password != provisioning[role]:
            fail(f"SOURCE_PASSWORD_MISMATCH:{binding}")
    prepared[name] = {"version": 1, "databases": {b: doc["databases"][b] for b in bindings}, "slots": copy.deepcopy(expected_slots)}
prepared["provisioning.json"] = {role: provisioning[role] for role in sorted(expected_roles)}

pda = read_source(root + "/.scratch/dev/pda-config.sso.json")
if not isinstance(pda, dict) or pda.get("version") != 1 or pda.get("mode") != "development" or pda.get("transport") != "direct-loopback" or pda.get("listen") != "127.0.0.1:3197" or pda.get("accountHost") != "account-dev-erpx.jesadakorn.com":
    fail("PDA_SOURCE_INVALID")
if pda.get("control", {}).get("direct") is not True:
    fail("PDA_CONTROL_INVALID")
app_urls = prepared["databases.json"]["databases"]

def components(value):
    url = urlparse(value)
    return (url.hostname, url.port, url.path, url.username, url.password)

if components(pda["control"].get("url", "")) != components(app_urls["CONTROL_DB"]):
    fail("PDA_CONTROL_URL_MISMATCH")
holdings = pda.get("holdings")
if not isinstance(holdings, list) or {h.get("holdingId") for h in holdings} != {"h001", "h002", "h003", "h004"}:
    fail("PDA_HOLDINGS_INVALID")
for holding in holdings:
    hid = holding["holdingId"]
    upper = hid.upper()
    if holding.get("writeBinding") != f"{upper}_DB" or holding.get("readBinding") != f"{upper}_READ_DB" or holding.get("filesBinding") != f"{upper}_FILES" or holding.get("database", {}).get("direct") is not True or holding.get("readDatabase", {}).get("direct") is not True:
        fail(f"PDA_HOLDING_INVALID:{hid}")
    if components(holding["database"].get("url", "")) != components(app_urls[f"{upper}_DB"]) or components(holding["readDatabase"].get("url", "")) != components(app_urls[f"{upper}_READ_DB"]):
        fail(f"PDA_HOLDING_URL_MISMATCH:{hid}")

def canonical(binding):
    url = urlparse(app_urls[binding])
    return f"postgresql://{quote(url.username, safe='')}:{quote(url.password, safe='')}@127.0.0.1:5432/{db_of[binding]}"

api_doc = copy.deepcopy(pda)
api_doc["control"]["url"] = canonical("CONTROL_DB")
for holding in api_doc["holdings"]:
    upper = holding["holdingId"].upper()
    holding["database"]["url"] = canonical(f"{upper}_DB")
    holding["readDatabase"]["url"] = canonical(f"{upper}_READ_DB")
prepared["private-api.json"] = api_doc
prepared["worker.json"] = copy.deepcopy(api_doc)

def publish_new(path, data):
    tmp = path + ".tmp." + secrets.token_hex(8)
    fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    try:
        os.write(fd, data)
        os.fsync(fd)
    finally:
        os.close(fd)
    try:
        os.link(tmp, path)
    except FileExistsError:
        os.unlink(tmp)
        return "exists"
    os.unlink(tmp)
    return "created"

os.makedirs(cfg, mode=0o700, exist_ok=True)
if os.path.islink(cfg) or not os.path.isdir(cfg):
    fail("CONFIG_DIR_INVALID")
order = ["databases.json", "databases-jobs.json", "databases-migrations.json", "provisioning.json", "private-api.json", "worker.json"]
for name in order:
    path = cfg + "/" + name
    data = (json.dumps(prepared[name], indent=2) + "\n").encode("utf8")
    if os.path.lexists(path):
        if os.path.islink(path) or not os.path.isfile(path):
            fail(f"EXISTING_CONFIG_NOT_REGULAR:{name}")
        if os.stat(path).st_mode & 0o077:
            fail(f"EXISTING_CONFIG_MODE_INVALID:{name}")
        try:
            with open(path, encoding="utf8") as handle:
                current = json.load(handle)
        except Exception:
            fail(f"EXISTING_CONFIG_INVALID:{name}")
        if current != prepared[name]:
            fail(f"EXISTING_CONFIG_DIFFERS:{name}")
        print(f"PREPARE file={name} state=skip-identical")
    elif publish_new(path, data) != "created":
        fail(f"EXISTING_CONFIG_DIFFERS:{name}")
    else:
        print(f"PREPARE file={name} state=created")

auth_path = cfg + "/bootstrap-auth-secret"
if os.path.lexists(auth_path):
    if os.path.islink(auth_path) or not os.path.isfile(auth_path) or os.stat(auth_path).st_mode & 0o077:
        fail("AUTH_SECRET_INVALID")
    with open(auth_path, encoding="utf8") as handle:
        if not hex64.match(handle.read().strip()):
            fail("AUTH_SECRET_INVALID")
    print("PREPARE file=bootstrap-auth-secret state=present-valid")
elif publish_new(auth_path, secrets.token_hex(32).encode("ascii")) != "created":
    fail("AUTH_SECRET_INVALID")
else:
    print("PREPARE file=bootstrap-auth-secret state=created")

for slot in ("h001", "h002", "h003", "h004"):
    path = files_dir + "/" + slot
    if os.path.islink(path):
        fail(f"FILES_SLOT_INVALID:{slot}")
    if not os.path.lexists(path):
        os.makedirs(path, mode=0o700)
        print(f"PREPARE files={slot} state=created")
    elif not os.path.isdir(path):
        fail(f"FILES_SLOT_INVALID:{slot}")
    elif os.stat(path).st_mode & 0o777 != 0o700:
        os.chmod(path, 0o700)
        print(f"PREPARE files={slot} state=mode-fixed")
    else:
        print(f"PREPARE files={slot} state=present")

if os.path.islink(native_root):
    fail("NATIVE_FILES_ROOT_INVALID")
if not os.path.lexists(native_root):
    os.makedirs(native_root, mode=0o700)
    os.chown(native_root, 65532, 65532)
    print("PREPARE native-files-root state=created")
elif not os.path.isdir(native_root):
    fail("NATIVE_FILES_ROOT_INVALID")
else:
    info = os.stat(native_root)
    fixed = False
    if (info.st_uid, info.st_gid) != (65532, 65532):
        os.chown(native_root, 65532, 65532)
        fixed = True
    if info.st_mode & 0o777 != 0o700:
        os.chmod(native_root, 0o700)
        fixed = True
    print(f"PREPARE native-files-root state={'mode-fixed' if fixed else 'present'}")

print(f"PREPARE_OK runtime={volume} config={len(order) + 1} files=4 databases=10")
PYEOF
}
verify() {
python3 - "$config_dir" "$files_dir" "$native_root" "$volume_name" <<'PYEOF'
import json
import os
import re
import socket
import stat
import sys
import time
from urllib.parse import urlparse

cfg, files_dir, native_root, volume = sys.argv[1:5]
bindings = ["CONTROL_DB", "CONTROL_READ_DB", "H001_DB", "H001_READ_DB", "H002_DB", "H002_READ_DB", "H003_DB", "H003_READ_DB", "H004_DB", "H004_READ_DB"]
db_of = {"CONTROL_DB": "erpx_dev_control", "CONTROL_READ_DB": "erpx_dev_control_read"}
for n in ("001", "002", "003", "004"):
    db_of[f"H{n}_DB"] = f"erpx_dev_h{n}_write"
    db_of[f"H{n}_READ_DB"] = f"erpx_dev_h{n}_read"
dbs = [db_of[b] for b in bindings]
kinds = {"databases.json": "app", "databases-jobs.json": "jobs", "databases-migrations.json": "migration"}
expected_slots = [
    {"id": "h001", "write": "H001_DB", "read": "H001_READ_DB", "files": "H001_FILES"},
    {"id": "h002", "write": "H002_DB", "read": "H002_READ_DB", "files": "H002_FILES"},
    {"id": "h003", "write": "H003_DB", "read": "H003_READ_DB", "files": "H003_FILES", "internal": True},
    {"id": "h004", "write": "H004_DB", "read": "H004_READ_DB", "files": "H004_FILES"},
]
hex64 = re.compile(r"^[0-9a-f]{64}$")
blockers = []

def load(name):
    path = cfg + "/" + name
    if os.path.islink(path) or not os.path.isfile(path):
        blockers.append(f"missing:{name}")
        return None
    if os.stat(path).st_mode & 0o077:
        blockers.append(f"mode:{name}")
    try:
        with open(path, encoding="utf8") as handle:
            return json.load(handle)
    except Exception:
        blockers.append(f"invalid:{name}")
        return None

def url_ok(value, binding, kind, provisioning):
    if not isinstance(value, str):
        return False
    try:
        url = urlparse(value)
        port = url.port
    except Exception:
        return False
    db = db_of[binding]
    role = f"{db}_{kind}"
    return url.scheme in ("postgres", "postgresql") and url.hostname == "127.0.0.1" and port == 5432 and not url.query and not url.fragment and url.path == "/" + db and url.username == role and provisioning.get(role) == url.password

def components(value):
    url = urlparse(value)
    return (url.hostname, url.port, url.path, url.username, url.password)

provisioning = load("provisioning.json")
expected_roles = {f"{db}_{kind}" for db in dbs for kind in ("app", "jobs", "migration")}
if isinstance(provisioning, dict):
    for role in provisioning:
        if role.startswith("erpx_dev_rust_"):
            blockers.append(f"leased-database:provisioning:{role}")
        elif role in ("postgres", "erpx_test_admin", "erpx_dev_admin", "erpx_operator_admin"):
            blockers.append(f"shared-role:provisioning:{role}")
    if set(provisioning.keys()) != expected_roles or any(not isinstance(v, str) or not 16 <= len(v) <= 256 or any(c.isspace() or ord(c) < 32 for c in v) for v in provisioning.values()):
        blockers.append("provisioning-set")
else:
    provisioning = {}
manifests = {}
for name, kind in kinds.items():
    doc = load(name)
    manifests[name] = doc
    if doc is None:
        continue
    if doc.get("version") != 1 or not isinstance(doc.get("databases"), dict) or set(doc["databases"].keys()) != set(bindings) or doc.get("slots") != expected_slots:
        blockers.append(f"manifest-shape:{name}")
        continue
    for binding in bindings:
        raw = doc["databases"][binding]
        leased = False
        shared = False
        if isinstance(raw, str):
            try:
                parsed = urlparse(raw)
                leased = parsed.path.lstrip("/").startswith("erpx_dev_rust_") or (parsed.username or "").startswith("erpx_dev_rust_")
                shared = parsed.username in ("postgres", "erpx_test_admin", "erpx_dev_admin", "erpx_operator_admin")
            except Exception:
                leased = False
                shared = False
        if leased:
            blockers.append(f"leased-database:{name}:{binding}")
        elif shared:
            blockers.append(f"shared-role:{name}:{binding}")
        elif not url_ok(raw, binding, kind, provisioning):
            blockers.append(f"db-target:{name}:{binding}")
api = load("private-api.json")
worker = load("worker.json")
app_urls = (manifests.get("databases.json") or {}).get("databases", {})
if not isinstance(api, dict) or api.get("listen") != "127.0.0.1:3197" or api.get("mode") != "development" or api.get("transport") != "direct-loopback":
    blockers.append("private-api-shape")
else:
    try:
        if components(api["control"]["url"]) != components(app_urls["CONTROL_DB"]):
            blockers.append("private-api-control")
        seen = set()
        for holding in api["holdings"]:
            hid = holding["holdingId"]
            upper = hid.upper()
            seen.add(hid)
            if holding.get("writeBinding") != f"{upper}_DB" or holding.get("readBinding") != f"{upper}_READ_DB" or holding.get("filesBinding") != f"{upper}_FILES":
                blockers.append(f"private-api-binding:{hid}")
            if components(holding["database"]["url"]) != components(app_urls[f"{upper}_DB"]) or components(holding["readDatabase"]["url"]) != components(app_urls[f"{upper}_READ_DB"]):
                blockers.append(f"private-api-url:{hid}")
        if seen != {"h001", "h002", "h003", "h004"}:
            blockers.append("private-api-holdings")
    except Exception:
        blockers.append("private-api-shape")
if worker != api:
    blockers.append("worker-pair-mismatch")
auth_path = cfg + "/bootstrap-auth-secret"
if os.path.islink(auth_path) or not os.path.isfile(auth_path) or os.stat(auth_path).st_mode & 0o077:
    blockers.append("auth-secret")
else:
    with open(auth_path, encoding="utf8") as handle:
        if not hex64.match(handle.read().strip()):
            blockers.append("auth-secret")
for name in ("native-leases.json", "bootstrap-phase.json", "legal-runtime.json", "dev-container-credentials.json"):
    if os.path.lexists(cfg + "/" + name):
        blockers.append(f"leased-artifact:{name}")
for slot in ("h001", "h002", "h003", "h004"):
    path = files_dir + "/" + slot
    if os.path.islink(path) or not os.path.isdir(path) or os.stat(path).st_mode & 0o777 != 0o700:
        blockers.append(f"files-dir:{slot}")
info = os.lstat(native_root) if os.path.lexists(native_root) else None
if info is None or stat.S_ISLNK(info.st_mode) or not stat.S_ISDIR(info.st_mode) or info.st_mode & 0o777 != 0o700 or (info.st_uid, info.st_gid) != (65532, 65532):
    blockers.append("native-files-root")

def tcp_open(port):
    try:
        with socket.create_connection(("127.0.0.1", port), timeout=2):
            return True
    except OSError:
        return False

db_tcp = tcp_open(5432)
if not db_tcp:
    blockers.append("db-tcp-unreachable")
if tcp_open(3100):
    blockers.append("gateway-3100-occupied")
if tcp_open(3197):
    blockers.append("private-api-3197-occupied")
scanner = "ABSENT"
if stat.S_ISSOCK(os.stat("/run/erpx-scanner/clamd.sock").st_mode) if os.path.exists("/run/erpx-scanner/clamd.sock") else False:
    latest = 0
    for name in ("daily.cvd", "daily.cld", "main.cvd", "main.cld"):
        try:
            entry = os.stat("/run/erpx-clamav-definitions/" + name)
            if stat.S_ISREG(entry.st_mode):
                latest = max(latest, entry.st_mtime)
        except OSError:
            continue
    scanner = "READY" if latest and time.time() - latest <= 86400 else "STALE"
if blockers:
    for token in blockers:
        print(f"VERIFY_BLOCKED:{token}", file=sys.stderr)
    sys.exit(1)
print(f"VERIFY_OK runtime={volume} config=7 files=4 databases=10 db_tcp=ok gateway3100=free api3197=free scanner={scanner} db_attach=pending-transfer-final native_gate=blocked-expected")
PYEOF
}
case "$mode" in
  contract)
    echo "CONTRACT mode=contract|prepare|verify default=contract"
    echo "CONTRACT operator=ERPX_LOCAL_OPERATOR=1 required-for-all-modes"
    echo "CONTRACT runtime_volume=erpx-local-<ERPX_LOCAL_KEY>-runtime:/workspace/erpx/.runtime/local config=/workspace/erpx/.runtime/local/config files=/workspace/erpx/.runtime/local/files/{h001,h002,h003,h004}"
    echo "CONTRACT operator_project=erpx-3595247530-arm64-operator operator_volume=erpx-3595247530-arm64-operator-runtime:/workspace/erpx/.runtime/operator config=/workspace/erpx/.runtime/operator/config files=/workspace/erpx/.runtime/operator/files/{h001,h002,h003,h004} key=ERPX_OPERATOR_KEY-exact-if-present leased_env=ERPX_DEV_WORKSPACE_KEY-forbidden-for-operator"
    echo "CONTRACT native_files=/workspace/erpx-native-files mode=0700 owner=65532:65532 secrets_ro=/run/erpx-secrets scanner=/run/erpx-scanner/clamd.sock"
    echo "CONTRACT sources=.runtime/local-test/config/{databases.json,databases-jobs.json,databases-migrations.json,provisioning.json} .scratch/dev/pda-config.sso.json exact-paths-only"
    echo "CONTRACT databases=erpx_dev_control,erpx_dev_control_read,erpx_dev_h001_write,erpx_dev_h001_read,erpx_dev_h002_write,erpx_dev_h002_read,erpx_dev_h003_write,erpx_dev_h003_read,erpx_dev_h004_write,erpx_dev_h004_read"
    echo "CONTRACT roles=30x<db>_{app,jobs,migration} passwords=validated-in-process-never-printed leased=erpx_dev_rust-forbidden production-and-unrelated-forbidden"
    echo "CONTRACT refuse=leased-devdest-volume-erpx-devdest-*-forbidden leased-database-erpx_dev_rust_*-forbidden shared-role-postgres,erpx_test_admin,erpx_dev_admin,erpx_operator_admin-forbidden operator-key-mismatch-forbidden"
    echo "CONTRACT dest=databases.json,databases-jobs.json,databases-migrations.json,provisioning.json,private-api.json,worker.json mode=0600 bootstrap-auth-secret=fresh-64hex-only-if-absent worker=pair-copy-of-private-api"
    echo "CONTRACT writes=create-missing-only skip-identical differs-refuse-no-overwrite leased-artifacts=native-leases,bootstrap-phase,legal-runtime,dev-container-credentials-refuse"
    echo "CONTRACT db_policy=no-db-connection no-db-start no-live-db-change attach=lead-transfer-final-only"
    echo "CONTRACT routing=devdest-netns-loopback-only pg=127.0.0.1:5432 gateway=127.0.0.1:3100 private-api=127.0.0.1:3197 apps=127.0.0.1:3200-3299-unpublished published=none"
    echo "CONTRACT host_publish=cutover-only-later separate-bridge-relay 127.0.0.1:3100->3100 127.0.0.1:3197->3197 no-other-ports no-env-secrets forbidden=3000,3001,8080"
    echo "CONTRACT preservation=host-gateway-3100 host-private-api-3197 host-postgres-5432 devdest-postgres-vm-volumes-untouched strategy=prepare-and-verify-only"
    ;;
  prepare) prepare ;;
  verify) verify ;;
esac
