#!/bin/sh
set -eu
ERPX_CUTOVER52_SCRIPT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
export ERPX_CUTOVER52_SCRIPT_DIR
exec python3 - "$@" <<'ERPX_CUTOVER52_PY'
import json
import os
import pwd
import re
import shlex
import shutil
import signal
import subprocess
import sys
import time
import urllib.error
import urllib.request
from datetime import datetime, timezone
from pathlib import Path

os.umask(0o077)
FORBIDDEN_PORTS = {3000, 3001, 8080}
FIXED_PORTS = {3100, 3197, 5432}
SECRETS = set()

TEN_DBS = (
    "erpx_dev_control",
    "erpx_dev_control_read",
    "erpx_dev_h001_write",
    "erpx_dev_h001_read",
    "erpx_dev_h002_write",
    "erpx_dev_h002_read",
    "erpx_dev_h003_write",
    "erpx_dev_h003_read",
    "erpx_dev_h004_write",
    "erpx_dev_h004_read",
)
RELAY_PUBLISHES = (("3100", "3100", "127.0.0.1"), ("3197", "3197", "127.0.0.1"))
STACK_PREFIXES = ("erpx-local-", "erpx-devdest-", "erpx-foundation-", "erpx-db39-")
_RENDERED_CACHE = {}


class Fail(Exception):
    pass


class Usage(Exception):
    pass


def scrub(text):
    out = str(text)
    for value in sorted(SECRETS, key=len, reverse=True):
        if value and len(value) > 3:
            out = out.replace(value, "***")
    out = re.sub(r"postgresql?://[^/\s:@]+:[^/\s@]+@", "postgresql://***@", out)
    return out


def clean_tail(text, limit=3):
    lines = []
    for line in scrub(text).splitlines():
        if "password" in line.lower():
            lines.append("REDACTED")
        elif line.strip():
            lines.append(line.strip())
    return " | ".join(lines[-limit:])


def emit(line):
    print(scrub(line), flush=True)


def find_repo():
    start = Path(os.environ.get("ERPX_CUTOVER52_SCRIPT_DIR", ".")).resolve()
    for cand in [start, *start.parents]:
        if (cand / "scripts/local/provision.ts").is_file() and (cand / "package.json").is_file():
            return cand
    raise Fail("REPO_ROOT_NOT_FOUND from script dir " + str(start))


def valid_key(value):
    return bool(re.fullmatch(r"[a-z0-9][a-z0-9-]*[a-z0-9]", value or "")) and len(value or "") >= 3


def operator_mode():
    raw = os.environ.get("ERPX_LOCAL_OPERATOR", "").strip()
    if raw not in ("", "1"):
        raise Usage("invalid ERPX_LOCAL_OPERATOR value")
    return raw == "1"


def require_operator():
    if not operator_mode():
        raise Fail("OPERATOR_REQUIRED set ERPX_LOCAL_OPERATOR=1 for mutating modes")


def env_hygiene():
    allowed = {"ERPX_DB39_FINAL_CONFIRM", "ERPX_LOCAL_OPERATOR"}
    for name in list(os.environ.keys()):
        if name in allowed:
            continue
        if re.search(r"SECRET|PASSWORD|PASSWD|PGPASSWORD|DATABASE_URL", name):
            raise Fail("ENV_SECRET_NAME_FORBIDDEN " + name)
    operator_mode()


def resolve_keys():
    local = os.environ.get("ERPX_CUTOVER_LOCAL_KEY", "").strip() or os.environ.get("ERPX_LOCAL_KEY", "").strip() or "erpx-3595247530-arm64-local"
    dev = os.environ.get("ERPX_CUTOVER_DEV_KEY", "").strip() or os.environ.get("ERPX_DEV_WORKSPACE_KEY", "").strip() or "erpx-3595247530-arm64-dest"
    found = os.environ.get("ERPX_CUTOVER_FOUNDATION_KEY", "").strip() or os.environ.get("ERPX_FOUNDATION_KEY", "").strip() or "erpx-3595247530-arm64"
    oper = os.environ.get("ERPX_CUTOVER_OPERATOR_KEY", "").strip() or os.environ.get("ERPX_OPERATOR_WORKSPACE_KEY", "").strip() or "erpx-3595247530-arm64-operator"
    ctx = os.environ.get("ERPX_CUTOVER_CONTEXT", "").strip() or os.environ.get("ERPX_DOCKER_CONTEXT", "").strip() or "colima-erpx-foundation"
    for label, value in (("ERPX_LOCAL_KEY", local), ("ERPX_DEV_WORKSPACE_KEY", dev), ("ERPX_FOUNDATION_KEY", found), ("ERPX_OPERATOR_WORKSPACE_KEY", oper)):
        if not valid_key(value):
            raise Fail("KEY_INVALID set " + label + " to a lowercase checkout-architecture key")
    if not local.endswith("-local"):
        raise Fail("KEY_INVALID ERPX_LOCAL_KEY must end with -local")
    if oper == dev:
        raise Fail("KEY_INVALID ERPX_OPERATOR_WORKSPACE_KEY must differ from leased ERPX_DEV_WORKSPACE_KEY")
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]*", ctx):
        raise Fail("CONTEXT_INVALID")
    return {"local": local, "dev": dev, "found": found, "oper": oper, "ctx": ctx}


def container_names(keys):
    dev = keys["dev"]
    local = keys["local"]
    project = "erpx-local-" + local
    return {
        "project": project,
        "foundation_ws": "erpx-foundation-" + keys["found"] + "-workspace-1",
        "devdest_ws": "erpx-devdest-" + dev + "-workspace-1",
        "devdest_pg": "erpx-devdest-" + dev + "-postgres-1",
        "operator_ws": keys["oper"] + "-workspace-1",
        "operator_pg": keys["oper"] + "-postgres-1",
        "full": {
            "web": project + "-web-1",
            "private-api": project + "-private-api-1",
            "jobs-native": project + "-jobs-native-1",
            "jobs": project + "-jobs-1",
            "relay-in": project + "-relay-in-1",
            "relay": project + "-relay-1",
        },
        "base": {
            "workspace": project + "-workspace-1",
            "scanner": project + "-scanner-1",
        },
    }


def assert_port(port):
    if port in FORBIDDEN_PORTS or (port not in FIXED_PORTS and not (3200 <= port <= 3299)):
        raise Fail("PORT_FORBIDDEN " + str(port))


def run_cap(args, env_extra=None, timeout=120, cwd=None):
    env = dict(os.environ)
    if env_extra:
        env.update(env_extra)
    return subprocess.run(args, capture_output=True, text=True, env=env, timeout=timeout, cwd=cwd)


def repo_head(repo):
    proc = run_cap(["git", "-C", str(repo), "rev-parse", "HEAD"], timeout=30)
    if proc.returncode != 0:
        return "unknown"
    return proc.stdout.strip() or "unknown"


def now_iso():
    return datetime.now(timezone.utc).isoformat()


def current_user():
    return pwd.getpwuid(os.getuid()).pw_name


def ps_identity(pid):
    proc = run_cap(["ps", "-p", str(pid), "-o", "pid=,ppid=,user=,command="], timeout=30)
    if proc.returncode != 0 or not proc.stdout.strip():
        return None
    line = proc.stdout.strip().splitlines()[0]
    parts = line.split(None, 3)
    if len(parts) < 4:
        return None
    started_proc = run_cap(["ps", "-p", str(pid), "-o", "lstart="], timeout=30)
    started = started_proc.stdout.strip() if started_proc.returncode == 0 else ""
    cwd_proc = run_cap(["lsof", "-a", "-p", str(pid), "-d", "cwd", "-Fn"], timeout=30)
    cwd = ""
    if cwd_proc.returncode == 0:
        for entry in cwd_proc.stdout.splitlines():
            if entry.startswith("n"):
                cwd = entry[1:]
                break
    try:
        tokens = shlex.split(parts[3])
    except ValueError:
        return None
    return {"pid": int(parts[0]), "ppid": int(parts[1]), "user": parts[2], "lstart": started, "cwd": cwd, "command": parts[3], "tokens": tokens}


def parse_start(value):
    for fmt in ("%a %b %d %H:%M:%S %Y", "%a %d %b %H:%M:%S %Y"):
        try:
            return datetime.strptime(str(value or "").strip(), fmt)
        except Exception:
            pass
    return None


def same_start(a, b):
    if a == b:
        return True
    pa = parse_start(a)
    pb = parse_start(b)
    return pa is not None and pa == pb


def listeners_map():
    proc = run_cap(["lsof", "-nP", "-iTCP", "-sTCP:LISTEN", "-F", "pcn"], timeout=60)
    if proc.returncode not in (0, 1):
        raise Fail("LSOF_LISTENERS_FAILED rc=" + str(proc.returncode))
    ports = {}
    current_pid = None
    for raw in proc.stdout.splitlines():
        if raw.startswith("p") and raw[1:].isdigit():
            current_pid = int(raw[1:])
        elif raw.startswith("n") and current_pid is not None:
            addr = raw[1:]
            tail = addr.rsplit(":", 1)[-1]
            if tail.isdigit():
                ports.setdefault(int(tail), [])
                if current_pid not in ports[int(tail)]:
                    ports[int(tail)].append(current_pid)
    return ports


def base_name(token):
    return token.rsplit("/", 1)[-1] if token else ""


def valid_gateway_node(repo, rec):
    tokens = rec["tokens"]
    return bool(tokens) and base_name(tokens[0]) == "node" and len(tokens) >= 2 and tokens[1] == str(repo / ".scratch/dev/gateway.mjs") and rec["cwd"] == str(repo)


def valid_private_api(repo, rec):
    tokens = rec["tokens"]
    if len(tokens) != 4 or base_name(tokens[0]) != "erpx-server":
        return False
    if tokens[1] != "private-api" or tokens[2] != "--development-config":
        return False
    cfg = Path(tokens[3])
    return cfg.is_absolute() and str(cfg).startswith(str(repo / ".scratch/dev/")) and tokens[0].startswith(str(repo / "target/")) and rec["cwd"] == str(repo)


def valid_jobs_node(repo, rec):
    tokens = rec["tokens"]
    if len(tokens) < 2 or base_name(tokens[0]) != "node":
        return False
    if tokens[-1] not in (str(repo / ".scratch/dev/worker/jobs.mjs"), ".scratch/dev/worker/jobs.mjs"):
        return False
    middle = tokens[1:-1]
    index = 0
    while index < len(middle):
        if middle[index] == "--env-file" and index + 1 < len(middle):
            index += 2
        elif middle[index].startswith("--env-file="):
            index += 1
        else:
            return False
    return rec["cwd"] == str(repo)


def valid_jobs_rust(repo, rec):
    tokens = rec["tokens"]
    if len(tokens) != 5 or base_name(tokens[0]) != "erpx-server":
        return False
    if tokens[1:4] != ["jobs", "--loop", "--database-manifest"]:
        return False
    manifest = tokens[4]
    expected_abs = str(repo / ".runtime/local-test/config/databases-jobs.json")
    if manifest != expected_abs and manifest != ".runtime/local-test/config/databases-jobs.json":
        return False
    return rec["cwd"] == str(repo)


def valid_gateway_parent(repo, rec):
    tokens = rec["tokens"]
    if not tokens:
        return False
    if any(token == str(repo / "scripts/local/dev.ts") or token.endswith("scripts/local/dev.ts") for token in tokens):
        return True
    return base_name(tokens[0]) == "bun" and "run" in tokens and "dev" in tokens


def valid_jobs_parent(repo, rec):
    return any(token == str(repo / "scripts/local/dev-jobs.ts") or token.endswith("scripts/local/dev-jobs.ts") for token in rec["tokens"])


def find_by_pgrep(pattern, validator, repo):
    proc = run_cap(["pgrep", "-f", pattern], timeout=30)
    if proc.returncode == 1:
        return []
    if proc.returncode != 0:
        raise Fail("PGREP_FAILED rc=" + str(proc.returncode))
    found = []
    for text in proc.stdout.split():
        if not text.isdigit():
            continue
        rec = ps_identity(int(text))
        if rec and validator(repo, rec):
            found.append(rec)
    return found


def ancestor_chain(pid):
    chain = []
    seen = set()
    current = ps_identity(pid)
    hops = 0
    while current and hops < 8:
        hops += 1
        ppid = current["ppid"]
        if ppid <= 1 or ppid in seen:
            break
        seen.add(ppid)
        parent = ps_identity(ppid)
        if not parent:
            break
        chain.append(parent)
        current = parent
    return chain


def read_pidfile(path):
    try:
        value = int(path.read_text().strip())
        return value if value > 1 else None
    except Exception:
        return None


def read_leases(repo):
    path = repo / ".scratch/dev/apps/leases.json"
    if not path.is_file():
        return {"gatewayPid": None, "apps": []}
    try:
        data = json.loads(path.read_text())
        apps = []
        for app in data.get("apps") or []:
            apps.append({"id": str(app.get("id") or ""), "pid": int(app.get("pid") or 0), "port": int(app.get("port") or 0), "identity": app.get("identity") or {}})
        gateway_pid = data.get("gatewayPid")
        return {"gatewayPid": int(gateway_pid) if isinstance(gateway_pid, int) else None, "apps": apps}
    except Exception:
        return {"gatewayPid": None, "apps": [], "invalid": True}


def host_inventory(repo):
    if sys.platform != "darwin":
        raise Fail("HOST_PLATFORM_REQUIRED darwin")
    if not shutil.which("lsof") or not shutil.which("ps") or not shutil.which("pgrep"):
        raise Fail("HOST_TOOLS_REQUIRED lsof,ps,pgrep")
    listeners = listeners_map()
    gateway = []
    for pid in listeners.get(3100, []):
        rec = ps_identity(pid)
        if rec and valid_gateway_node(repo, rec):
            gateway.append(rec)
    private_api = []
    for pid in listeners.get(3197, []):
        rec = ps_identity(pid)
        if rec and valid_private_api(repo, rec):
            private_api.append(rec)
    jobs_node = find_by_pgrep(r"worker/jobs\.mjs$", valid_jobs_node, repo)
    jobs_rust = find_by_pgrep(r"erpx-server jobs --loop --database-manifest", valid_jobs_rust, repo)
    relevant = {}
    for port in sorted(listeners.keys()):
        if port in FORBIDDEN_PORTS:
            continue
        if port in FIXED_PORTS or 3200 <= port <= 3299:
            relevant[str(port)] = listeners[port]
    return {
        "gateway": gateway,
        "private_api": private_api,
        "jobs_node": jobs_node,
        "jobs_rust": jobs_rust,
        "listeners": relevant,
        "gateway_pidfile": read_pidfile(repo / ".scratch/dev/gateway.pid"),
        "private_api_pidfile": read_pidfile(repo / ".scratch/dev/pda.pid"),
        "leases": read_leases(repo),
    }


def service_blockers(repo, inv):
    blockers = []
    user = current_user()
    groups = (("gateway", inv["gateway"]), ("private-api", inv["private_api"]), ("jobs-node", inv["jobs_node"]), ("jobs-rust", inv["jobs_rust"]))
    for label, records in groups:
        if len(records) > 1:
            blockers.append("duplicate-writer:" + label)
        if len(records) == 0:
            blockers.append("missing-host-writer:" + label)
        for rec in records:
            if rec["user"] != user:
                blockers.append("identity-user:" + label)
            if rec["cwd"] != str(repo):
                blockers.append("identity-cwd:" + label)
            if not rec["lstart"]:
                blockers.append("identity-lstart:" + label)
    valid_gateway = {rec["pid"] for rec in inv["gateway"]}
    valid_private = {rec["pid"] for rec in inv["private_api"]}
    for pid in inv["listeners"].get("3100", []):
        if pid not in valid_gateway:
            blockers.append("foreign-listener:3100")
    for pid in inv["listeners"].get("3197", []):
        if pid not in valid_private:
            blockers.append("foreign-listener:3197")
    if inv.get("gateway_pidfile") is not None and valid_gateway and inv["gateway_pidfile"] not in valid_gateway:
        blockers.append("pidfile-mismatch:gateway")
    if inv.get("private_api_pidfile") is not None and valid_private and inv["private_api_pidfile"] not in valid_private:
        blockers.append("pidfile-mismatch:private-api")
    leases = inv.get("leases") or {}
    if leases.get("invalid"):
        blockers.append("lease-invalid")
    if leases.get("gatewayPid") is not None and valid_gateway and leases["gatewayPid"] not in valid_gateway:
        blockers.append("lease-gateway-mismatch")
    leased_pids = {app["pid"] for app in leases.get("apps") or []}
    for app in leases.get("apps") or []:
        if not (3200 <= (app["port"] or 0) <= 3299):
            blockers.append("lease-port-invalid:" + (app["id"] or "app"))
        live = ps_identity(app["pid"]) if app["pid"] > 1 else None
        if live:
            ident = app.get("identity") or {}
            if live["command"] != ident.get("command") or live["cwd"] != ident.get("cwd") or not same_start(live["lstart"], ident.get("started")):
                blockers.append("lease-identity-mismatch:" + (app["id"] or "app"))
    for port_key, pids in (inv["listeners"] or {}).items():
        port = int(port_key)
        if 3200 <= port <= 3299:
            for pid in pids:
                if leased_pids and pid not in leased_pids:
                    continue
    return blockers


def docker_ok(keys, args, timeout=120):
    docker = shutil.which("docker")
    if not docker:
        return 127, "", "docker-missing"
    proc = run_cap([docker, "--context", keys["ctx"], *args], timeout=timeout)
    return proc.returncode, proc.stdout, proc.stderr


def inspect_container(keys, name):
    rc, out, _err = docker_ok(keys, ["container", "inspect", name])
    if rc != 0:
        return None
    try:
        data = json.loads(out)
        return data[0] if data else None
    except Exception:
        return None


def container_running(keys, name):
    info = inspect_container(keys, name)
    return bool(info and (info.get("State") or {}).get("Running"))


def full_running(keys):
    names = container_names(keys)
    return [label for label, name in names["full"].items() if container_running(keys, name)]


def target_blockers(repo, keys):
    blockers = []
    names = container_names(keys)
    if not shutil.which("docker"):
        return ["docker-cli-missing"]
    if names["operator_pg"] == names["devdest_pg"]:
        return ["target-is-leased-devdest"]
    pg = inspect_container(keys, names["operator_pg"])
    if pg is None:
        return ["target-container-missing:" + names["operator_pg"]]
    image = ((pg.get("Config") or {}).get("Image") or "")
    match = re.match(r"^postgres:(\d+)", image)
    if not match or int(match.group(1)) < 18:
        blockers.append("target-image-not-pg18")
    labels = (pg.get("Config") or {}).get("Labels") or {}
    if labels.get("erpx.db39.role") == "rehearsal":
        blockers.append("target-is-rehearsal-container")
    mounts = {}
    for mount in pg.get("Mounts") or []:
        mounts[mount.get("Destination") or ""] = mount.get("Name") or mount.get("Source") or ""
    if "/var/lib/postgresql" not in mounts:
        blockers.append("target-data-mount-missing")
    if "/run/erpx-secrets" not in mounts:
        blockers.append("target-secrets-mount-missing")
    host_cfg = pg.get("HostConfig") or {}
    if host_cfg.get("PortBindings"):
        blockers.append("target-publishes-ports")
    pg_net = str(host_cfg.get("NetworkMode") or "")
    ws_info = inspect_container(keys, names["operator_ws"]) or {}
    ws_id = str(ws_info.get("Id") or "")
    ws_name = str(ws_info.get("Name") or "").lstrip("/")
    net_target = pg_net[len("container:"):] if pg_net.startswith("container:") else ""
    netns_ok = bool(ws_info) and (pg_net == "service:workspace" or (bool(ws_name) and net_target == ws_name) or (bool(ws_id) and bool(net_target) and re.fullmatch(r"[0-9a-f]+", net_target) and ws_id.startswith(net_target)))
    if not netns_ok:
        blockers.append("target-netns-mismatch")
    if not (pg.get("State") or {}).get("Running"):
        blockers.append("target-not-running")
    return blockers


def container_blockers(repo, keys):
    blockers = []
    names = container_names(keys)
    if not shutil.which("docker"):
        return ["docker-cli-missing"]
    for label, name in (("foundation-workspace", names["foundation_ws"]), ("devdest-workspace", names["devdest_ws"]), ("operator-workspace", names["operator_ws"])):
        if inspect_container(keys, name) is None:
            blockers.append("container-missing:" + label)
    foundation = inspect_container(keys, names["foundation_ws"])
    if foundation is not None and not container_running(keys, names["foundation_ws"]):
        blockers.append("foundation-workspace-not-running")
    if foundation is not None:
        source_ok = False
        for mount in foundation.get("Mounts") or []:
            if mount.get("Destination") == "/workspace/erpx":
                src = mount.get("Source") or ""
                try:
                    source_ok = Path(src).resolve() == repo.resolve()
                except Exception:
                    source_ok = src == str(repo)
        if not source_ok:
            blockers.append("foundation-bind-mismatch")
    blockers.extend(target_blockers(repo, keys))
    return blockers


def file_blockers(repo):
    blockers = []
    required = [
        "scripts/local/docker-db-transfer.sh",
        "scripts/local/docker-native.sh",
        "scripts/local/docker-web.sh",
        "scripts/local/docker-web.ts",
        "ops/docker/erpx-local/compose.yaml",
        "ops/docker/erpx-local/run.sh",
        "ops/docker/erpx-local/Dockerfile",
        "scripts/local/dev-native-api.ts",
        "scripts/local/dev.ts",
        "scripts/local/dev-jobs.ts",
    ]
    for rel in required:
        if not (repo / rel).is_file():
            blockers.append("sibling-missing:" + rel)
    return blockers


def compose_base_args(repo, keys):
    docker = shutil.which("docker")
    if not docker:
        return None
    env_extra = {
        "ERPX_LOCAL_KEY": keys["local"],
        "ERPX_OPERATOR_KEY": keys["oper"],
        "ERPX_FOUNDATION_KEY": keys["found"],
        "COMPOSE_DISABLE_ENV_FILE": "1",
    }
    project_dir = str(repo / "ops/docker/erpx-local")
    compose_file = str(repo / "ops/docker/erpx-local/compose.yaml")
    plugin = run_cap([docker, "--context", keys["ctx"], "compose", "version"], timeout=60)
    if plugin.returncode == 0:
        return [docker, "--context", keys["ctx"], "compose", "--project-directory", project_dir, "-f", compose_file], env_extra
    standalone = shutil.which("docker-compose")
    if standalone:
        return [standalone, "--context", keys["ctx"], "--project-directory", project_dir, "-f", compose_file], env_extra
    return None


def rendered_config(repo, keys):
    cache_key = (keys["local"], keys["dev"], keys["ctx"])
    if cache_key in _RENDERED_CACHE:
        return _RENDERED_CACHE[cache_key]
    base = compose_base_args(repo, keys)
    if base is None:
        result = (None, ["docker-cli-missing"])
        _RENDERED_CACHE[cache_key] = result
        return result
    args, env_extra = base
    proc = run_cap([*args, "--profile", "full", "config", "--format", "json"], env_extra=env_extra, timeout=180)
    if proc.returncode != 0:
        result = (None, ["compose-render-failed"])
        _RENDERED_CACHE[cache_key] = result
        return result
    try:
        result = (json.loads(proc.stdout), [])
    except Exception:
        result = (None, ["compose-render-unparseable"])
    _RENDERED_CACHE[cache_key] = result
    return result


def relay_blockers_from_rendered(rendered):
    blockers = []
    services = (rendered or {}).get("services") or {}
    if "relay" not in services or "relay-in" not in services:
        blockers.append("rendered-relay-services-missing")
        return blockers, None
    owners = {}
    all_ports = []
    for svc_name, svc in sorted(services.items()):
        for entry in svc.get("ports") or []:
            published = str(entry.get("published") or "")
            target = str(entry.get("target") or "")
            host_ip = str(entry.get("host_ip") or "")
            protocol = str(entry.get("protocol") or "tcp")
            all_ports.append((svc_name, target, published, host_ip, protocol))
            owners.setdefault(svc_name, []).append((target, published, host_ip))
            if published.isdigit() and int(published) in FORBIDDEN_PORTS:
                blockers.append("compose-publishes-forbidden-port")
            if target.isdigit() and int(target) in FORBIDDEN_PORTS:
                blockers.append("compose-publishes-forbidden-port")
    pairs = sorted((target, published, host_ip) for (_svc, target, published, host_ip, _proto) in all_ports)
    if pairs != sorted(RELAY_PUBLISHES):
        blockers.append("rendered-relay-publish-mismatch")
        return blockers, None
    owner_services = sorted(owners.keys())
    if len(owner_services) != 1:
        blockers.append("rendered-relay-owner-ambiguous")
        return blockers, None
    owner = owner_services[0]
    if owner != "relay":
        blockers.append("rendered-relay-owner-not-dedicated")
        return blockers, None
    for (_svc, _target, _published, host_ip, protocol) in all_ports:
        if host_ip != "127.0.0.1" or protocol != "tcp":
            blockers.append("rendered-relay-publish-mismatch")
    return blockers, owner


def relay_info(repo, keys):
    rendered, errs = rendered_config(repo, keys)
    if rendered is None or errs:
        return None, None
    _blockers, owner = relay_blockers_from_rendered(rendered)
    if owner is None:
        return None, None
    return owner, container_names(keys)["project"] + "-" + owner + "-1"


def relay_running(repo, keys):
    _owner, relay_container = relay_info(repo, keys)
    return bool(relay_container and container_running(keys, relay_container))


def relay_in_running(keys):
    return container_running(keys, container_names(keys)["project"] + "-relay-in-1")


def run_sh_config_blockers(repo, keys):
    env = {
        "ERPX_LOCAL_KEY": keys["local"],
        "ERPX_OPERATOR_KEY": keys["oper"],
        "ERPX_DOCKER_CONTEXT": keys["ctx"],
        "COMPOSE_DISABLE_ENV_FILE": "1",
    }
    proc = run_cap(["sh", str(repo / "ops/docker/erpx-local/run.sh"), "config"], env_extra=env, timeout=180, cwd=str(repo))
    if proc.returncode == 0:
        return []
    token = clean_tail(proc.stderr or proc.stdout, limit=1).replace(" ", "-")[:80]
    if not token:
        token = "rc=" + str(proc.returncode)
    return ["run-sh-config-failed:" + token]


def transfer_env(keys):
    env = {"ERPX_DB39_CONTEXT": keys["ctx"]}
    if os.environ.get("ERPX_DB39_KEY", "").strip():
        env["ERPX_DB39_KEY"] = os.environ["ERPX_DB39_KEY"].strip()
    if os.environ.get("ERPX_DB39_SCRATCH", "").strip():
        env["ERPX_DB39_SCRATCH"] = os.environ["ERPX_DB39_SCRATCH"].strip()
    if os.environ.get("ERPX_PG_BIN", "").strip():
        env["ERPX_PG_BIN"] = os.environ["ERPX_PG_BIN"].strip()
    return env


def transfer_ten_blockers(repo, keys):
    proc = run_cap(["sh", str(repo / "scripts/local/docker-db-transfer.sh"), "contract"], env_extra=transfer_env(keys), timeout=120, cwd=str(repo))
    if proc.returncode != 0:
        return ["transfer-contract-failed"]
    match = re.search(r"^databases=([^\s]+)\s*$", proc.stdout, re.M)
    if not match:
        return ["transfer-contract-unparseable"]
    names = match.group(1).split(",")
    blockers = []
    if sorted(names) != sorted(TEN_DBS):
        blockers.append("transfer-ten-mismatch")
    if len(names) != len(set(names)):
        blockers.append("transfer-ten-duplicate")
    return blockers


def transfer_inventory_writers(repo, keys):
    proc = run_cap(["sh", str(repo / "scripts/local/docker-db-transfer.sh"), "inventory"], env_extra=transfer_env(keys), timeout=900, cwd=str(repo))
    if proc.returncode != 0:
        raise Fail("TRANSFER_INVENTORY_FAILED rc=" + str(proc.returncode) + " " + clean_tail(proc.stderr or proc.stdout, limit=2))
    match = re.search(r"^source_app_jobs_backends=(\d+)\s*$", proc.stdout, re.M)
    if not match:
        raise Fail("TRANSFER_INVENTORY_UNPARSEABLE")
    writer_lines = [line for line in proc.stdout.splitlines() if line.startswith("writers ")]
    return int(match.group(1)), writer_lines


def pg_exec(keys, container, sql, timeout=120):
    docker = shutil.which("docker")
    if not docker:
        raise Fail("DOCKER_CLI_MISSING")
    script = "PGPASSWORD=$(cat /run/erpx-secrets/postgres) exec psql -X -t -A -U postgres -d postgres -h 127.0.0.1 -v ON_ERROR_STOP=1 -c " + shlex.quote(sql)
    return run_cap([docker, "--context", keys["ctx"], "exec", container, "sh", "-c", script], timeout=timeout)


def target_ten_present(keys):
    names = container_names(keys)
    in_list = ",".join("'" + name + "'" for name in TEN_DBS)
    proc = pg_exec(keys, names["operator_pg"], "SELECT datname FROM pg_database WHERE datname IN (" + in_list + ") ORDER BY 1;")
    if proc.returncode != 0:
        raise Fail("TARGET_PG_QUERY_FAILED")
    return [line.strip() for line in proc.stdout.splitlines() if line.strip()]


def target_app_backends(keys):
    names = container_names(keys)
    in_list = ",".join("'" + name + "'" for name in TEN_DBS)
    proc = pg_exec(keys, names["operator_pg"], "SELECT count(*) FROM pg_stat_activity WHERE datname IN (" + in_list + ");")
    if proc.returncode != 0:
        raise Fail("TARGET_PG_QUERY_FAILED")
    text = proc.stdout.strip().splitlines()[-1].strip() if proc.stdout.strip() else ""
    if not text.isdigit():
        raise Fail("TARGET_PG_QUERY_UNPARSEABLE")
    return int(text)


def native_runtime_blockers(repo, keys):
    names = container_names(keys)
    workspace = names["base"]["workspace"]
    if not container_running(keys, workspace):
        return ["native-workspace-not-running"]
    docker = shutil.which("docker")
    if not docker:
        return ["docker-cli-missing"]
    inner_env = "PATH=/usr/local/cargo/bin:/usr/local/bin:/usr/bin:/bin HOME=/root ERPX_DEV_WORKSPACE_KEY=" + shlex.quote(keys["dev"])
    if operator_mode():
        inner_env += " ERPX_LOCAL_OPERATOR=1"
    script = "exec env -i " + inner_env + " sh scripts/local/docker-native.sh check"
    proc = run_cap([docker, "--context", keys["ctx"], "exec", "-w", "/workspace/erpx", workspace, "sh", "-c", script], timeout=180)
    output = (proc.stdout or "") + "\n" + (proc.stderr or "")
    if proc.returncode == 0 and "RESULT=READY" in output:
        return []
    token = ""
    for line in output.splitlines():
        if "DOCKER_NATIVE_NOT_READY:" in line:
            token = line.split("DOCKER_NATIVE_NOT_READY:", 1)[1].strip().split()[0] if line.split("DOCKER_NATIVE_NOT_READY:", 1)[1].strip() else ""
            break
    if not token:
        for line in output.splitlines():
            stripped = line.strip()
            if re.match(r"^[A-Z][A-Z_]+(:|=)", stripped):
                token = re.split(r"[:=]", stripped, maxsplit=1)[0]
                break
    if not token:
        token = "rc=" + str(proc.returncode)
    return ["native-check-failed:" + token[:80]]


def web_runtime_blockers(repo, keys):
    names = container_names(keys)
    workspace = names["base"]["workspace"]
    if not container_running(keys, workspace):
        return ["web-workspace-not-running"]
    docker = shutil.which("docker")
    if not docker:
        return ["docker-cli-missing"]
    inner_env = (
        "PATH=/usr/local/cargo/bin:/usr/local/bin:/usr/bin:/bin HOME=/root"
        " ERPX_LOCAL_OPERATOR=1"
        " ERPX_DATABASE_MANIFEST=/workspace/erpx/.runtime/local/config/databases.json"
        " ERPX_AUTH_SECRET_FILE=/workspace/erpx/.runtime/local/config/bootstrap-auth-secret"
        " ERPX_DEV_NATIVE_API=http://127.0.0.1:3197/"
    )
    script = "exec env -i " + inner_env + " sh scripts/local/docker-web.sh --check"
    proc = run_cap([docker, "--context", keys["ctx"], "exec", "-w", "/workspace/erpx", workspace, "sh", "-c", script], timeout=300)
    if proc.returncode == 0:
        return []
    tokens = []
    for line in ((proc.stdout or "") + "\n" + (proc.stderr or "")).splitlines():
        if "FAIL " in line:
            detail = line.split("FAIL ", 1)[1].strip()
            if detail:
                tokens.append(detail.split()[0])
    detail = ",".join(tokens[:6]) if tokens else "rc=" + str(proc.returncode)
    return ["web-check-failed:" + detail[:160]]


def stack_container_names(keys):
    docker = shutil.which("docker")
    if not docker:
        return []
    proc = run_cap([docker, "--context", keys["ctx"], "container", "ls", "-a", "--format", "{{.Names}}"], timeout=120)
    if proc.returncode != 0:
        return []
    names = []
    for line in proc.stdout.splitlines():
        name = line.strip().lstrip("/")
        if name.startswith(STACK_PREFIXES):
            names.append(name)
    return names


def published_map(keys):
    result = {}
    for name in stack_container_names(keys):
        info = inspect_container(keys, name)
        if info is None:
            continue
        entries = []
        bindings_by_port = (info.get("HostConfig") or {}).get("PortBindings") or {}
        for container_port, bindings in bindings_by_port.items():
            for binding in bindings or []:
                entries.append((str(binding.get("HostIp") or ""), str(binding.get("HostPort") or ""), str(container_port).split("/")[0]))
        if entries:
            result[name] = sorted(entries)
    return result


def stack_publish_blockers(keys):
    blockers = []
    for name, entries in published_map(keys).items():
        for host_ip, host_port, target in entries:
            if host_port.isdigit() and int(host_port) in FORBIDDEN_PORTS:
                blockers.append("stack-publishes-forbidden-port:" + name)
            if host_port in ("3100", "3197") or target in ("3100", "3197"):
                blockers.append("stack-publishes-host-ports:" + name)
    return blockers


def wiring_blockers(repo, keys):
    blockers = []
    blockers.extend(file_blockers(repo))
    rendered, render_errs = rendered_config(repo, keys)
    if render_errs:
        blockers.extend(render_errs)
    else:
        relay_blockers, _owner = relay_blockers_from_rendered(rendered)
        blockers.extend(relay_blockers)
    blockers.extend(run_sh_config_blockers(repo, keys))
    blockers.extend(container_blockers(repo, keys))
    if shutil.which("docker"):
        blockers.extend(stack_publish_blockers(keys))
    blockers.extend(transfer_ten_blockers(repo, keys))
    blockers.extend(native_runtime_blockers(repo, keys))
    deduped = []
    for blocker in blockers:
        if blocker not in deduped:
            deduped.append(blocker)
    return deduped


def state_root(repo):
    return repo / ".scratch/dev/cutover52"


def valid_run_id(run_id):
    return bool(re.fullmatch(r"[a-z0-9][a-z0-9-]{2,63}", run_id or ""))


def lock_path(repo):
    return state_root(repo) / "active"


def lock_acquire(repo, run_id):
    root = state_root(repo)
    root.mkdir(parents=True, exist_ok=True)
    try:
        root.chmod(0o700)
    except OSError:
        pass
    lock = lock_path(repo)
    try:
        lock.mkdir()
    except FileExistsError:
        owner = ""
        try:
            owner = (lock / "run_id").read_text().strip()
        except Exception:
            owner = "unknown"
        raise Fail("CUTOVER_LOCK_ACTIVE run=" + owner)
    (lock / "run_id").write_text(run_id + "\n")
    try:
        (lock / "run_id").chmod(0o600)
    except OSError:
        pass


def lock_release(repo):
    lock = lock_path(repo)
    if lock.is_dir():
        for child in lock.iterdir():
            try:
                child.unlink()
            except OSError:
                pass
        try:
            lock.rmdir()
        except OSError:
            pass


def lock_owner(repo):
    try:
        return (lock_path(repo) / "run_id").read_text().strip()
    except Exception:
        return None


def save_state(repo, state):
    run_dir = state_root(repo) / state["run_id"]
    run_dir.mkdir(parents=True, exist_ok=True)
    try:
        run_dir.chmod(0o700)
    except OSError:
        pass
    state["updated_at"] = now_iso()
    tmp = run_dir / "state.json.tmp"
    target = run_dir / "state.json"
    tmp.write_text(json.dumps(state, indent=2, sort_keys=True) + "\n")
    try:
        tmp.chmod(0o600)
    except OSError:
        pass
    tmp.replace(target)


def load_state(repo, run_id):
    if not valid_run_id(run_id):
        raise Usage("invalid --run value")
    path = state_root(repo) / run_id / "state.json"
    if not path.is_file():
        raise Fail("STATE_NOT_FOUND run=" + run_id)
    return json.loads(path.read_text())


def public_record(rec):
    return {"pid": rec["pid"], "ppid": rec["ppid"], "user": rec["user"], "lstart": rec["lstart"], "cwd": rec["cwd"], "command": rec["command"], "tokens": rec["tokens"]}


def record_from_state(data):
    return {"pid": int(data["pid"]), "ppid": int(data["ppid"]), "user": data.get("user") or "", "lstart": data.get("lstart") or "", "cwd": data.get("cwd") or "", "command": data.get("command") or "", "tokens": list(data.get("tokens") or [])}


def self_ancestors():
    chain = {os.getpid()}
    for rec in ancestor_chain(os.getpid()):
        chain.add(rec["pid"])
    return chain


def assert_same_identity(rec, label):
    current = ps_identity(rec["pid"])
    if current is None:
        raise Fail("PROCESS_ALREADY_EXITED " + label + " pid=" + str(rec["pid"]))
    if current["lstart"] != rec["lstart"] or current["cwd"] != rec["cwd"] or current["command"] != rec["command"] or current["user"] != rec["user"]:
        raise Fail("PROCESS_IDENTITY_CHANGED " + label + " pid=" + str(rec["pid"]))
    return current


def original_gone(rec):
    current = ps_identity(rec["pid"])
    return current is None or current["lstart"] != rec["lstart"]


def wait_original_dead(rec, label, timeout_s):
    deadline = time.time() + timeout_s
    while time.time() < deadline:
        if original_gone(rec):
            return True
        time.sleep(0.25)
    return original_gone(rec)


def stop_record(rec, label, timeout_s):
    if rec["pid"] <= 1:
        raise Fail("REFUSE_SIGNAL_PID1 " + label)
    if rec["pid"] == os.getpid() or rec["pid"] in self_ancestors():
        raise Fail("REFUSE_SIGNAL_SELF_ANCESTOR " + label)
    if rec["user"] != current_user():
        raise Fail("REFUSE_SIGNAL_OTHER_USER " + label)
    assert_same_identity(rec, label)
    os.kill(rec["pid"], signal.SIGTERM)
    if wait_original_dead(rec, label, timeout_s):
        return
    current = ps_identity(rec["pid"])
    if current and current["lstart"] == rec["lstart"]:
        raise Fail("STOP_TIMEOUT_IDENTITY_UNCHANGED_NO_KILL " + label + " pid=" + str(rec["pid"]))
    return


def captured_host_records(state):
    host = state.get("host") or {}
    records = []
    for svc in ("gateway", "private_api", "jobs_node", "jobs_rust"):
        group = host.get(svc)
        if isinstance(group, dict) and group.get("listener"):
            records.append((svc, record_from_state(group["listener"])))
        elif isinstance(group, dict) and group.get("record"):
            records.append((svc, record_from_state(group["record"])))
    for svc in ("gateway_signal", "jobs_signal"):
        group = host.get(svc)
        if isinstance(group, dict) and group.get("record"):
            records.append((svc, record_from_state(group["record"])))
    leases = host.get("leases") or {}
    for app in leases.get("apps") or []:
        ident = app.get("identity") or {}
        records.append(("lease:" + str(app.get("id") or "app"), {"pid": int(app.get("pid") or 0), "ppid": 0, "user": current_user(), "lstart": ident.get("started") or "", "cwd": ident.get("cwd") or "", "command": ident.get("command") or "", "tokens": []}))
    return records


def prove_frozen(repo, keys, state):
    for svc, rec in captured_host_records(state):
        if rec["pid"] > 1 and not original_gone(rec):
            raise Fail("FROZEN_PROOF_ALIVE " + svc + " pid=" + str(rec["pid"]))
    listeners = listeners_map()
    for port in (3100, 3197):
        assert_port(port)
        if listeners.get(port):
            raise Fail("FROZEN_PROOF_PORT_LISTENING port=" + str(port))
    foreign = []
    lease_pids = set()
    for app in (((state.get("host") or {}).get("leases") or {}).get("apps") or []):
        lease_pids.add(int(app.get("pid") or 0))
    for port, pids in sorted(listeners.items()):
        if 3200 <= port <= 3299:
            for pid in pids:
                if pid not in lease_pids:
                    foreign.append({"port": port, "pid": pid, "note": "preserved-foreign"})
    writers, writer_lines = transfer_inventory_writers(repo, keys)
    if writers != 0 or writer_lines:
        raise Fail("FROZEN_PROOF_WRITERS_ACTIVE backends=" + str(writers))
    return {"writers": writers, "foreign_preserved": foreign, "at": now_iso()}


def http_status(url):
    try:
        with urllib.request.urlopen(url, timeout=3) as resp:
            return int(resp.status)
    except urllib.error.HTTPError as exc:
        return int(exc.code)
    except Exception:
        return 0


def pinned_bun():
    bun = shutil.which("bun")
    if not bun:
        raise Fail("BUN_REQUIRED")
    proc = run_cap([bun, "--version"], timeout=30)
    if proc.returncode != 0 or proc.stdout.strip() != "1.4.3":
        raise Fail("BUN_PIN_1_4_3_REQUIRED")
    return bun


def wait_for(predicate, timeout_s, label):
    deadline = time.time() + timeout_s
    while time.time() < deadline:
        value = predicate()
        if value:
            return value
        time.sleep(0.5)
    raise Fail("WAIT_TIMEOUT " + label)


def restart_private_api(repo, keys, state):
    def present():
        inv = host_inventory(repo)
        return inv["private_api"][0] if len(inv["private_api"]) == 1 else None
    existing = present()
    if existing:
        return existing["pid"]
    host = state.get("host") or {}
    group = host.get("private_api") or {}
    rec_data = group.get("listener") or group.get("record") or {}
    tokens = list(rec_data.get("tokens") or [])
    if len(tokens) != 4:
        raise Fail("ROLLBACK_PRIVATE_API_CONFIG_UNCAPTURED")
    cfg = tokens[3]
    bun = pinned_bun()
    proc = run_cap([bun, str(repo / "scripts/local/dev-native-api.ts"), "--development-config", cfg], timeout=120, cwd=str(repo))
    if proc.returncode != 0:
        raise Fail("ROLLBACK_PRIVATE_API_START_FAILED rc=" + str(proc.returncode) + " " + clean_tail(proc.stderr or proc.stdout, limit=2))
    rec = wait_for(present, 45, "rollback-private-api-listener")
    return rec["pid"]


def restart_jobs(repo, keys, state):
    def present():
        inv = host_inventory(repo)
        if len(inv["jobs_node"]) == 1 and len(inv["jobs_rust"]) == 1:
            return (inv["jobs_node"][0]["pid"], inv["jobs_rust"][0]["pid"])
        return None
    existing = present()
    if existing:
        return existing
    tmux = shutil.which("tmux")
    if not tmux:
        raise Fail("ROLLBACK_JOBS_TMUX_REQUIRED")
    bun = pinned_bun()
    manifest = str(repo / ".runtime/local-test/config/databases-jobs.json")
    command = "cd " + shlex.quote(str(repo)) + " && ERPX_JOBS_DATABASE_MANIFEST=" + shlex.quote(manifest) + " " + shlex.quote(bun) + " scripts/local/dev-jobs.ts"
    has = run_cap([tmux, "has-session", "-t", "erpx-jobs-dev"], timeout=30)
    if has.returncode == 0:
        panes = run_cap([tmux, "list-panes", "-t", "erpx-jobs-dev", "-F", "#{pane_id}\t#{pane_dead}\t#{pane_current_command}"], timeout=30)
        lines = [line for line in panes.stdout.splitlines() if line.strip()]
        if panes.returncode != 0 or len(lines) != 1:
            raise Fail("ROLLBACK_JOBS_TMUX_PANE_UNPROVEN")
        fields = lines[0].split("\t")
        if len(fields) != 3 or fields[1] != "0" or fields[2] not in ("sh", "zsh", "bash", "fish", "login"):
            raise Fail("ROLLBACK_JOBS_TMUX_PANE_BUSY_OR_DEAD")
        proc = run_cap([tmux, "respawn-pane", "-k", "-t", fields[0], command], timeout=30)
        if proc.returncode != 0:
            raise Fail("ROLLBACK_JOBS_TMUX_RESPAWN_FAILED")
    else:
        proc = run_cap([tmux, "new-session", "-d", "-s", "erpx-jobs-dev", "-c", str(repo), command], timeout=30)
        if proc.returncode != 0:
            raise Fail("ROLLBACK_JOBS_TMUX_NEW_FAILED")
    return wait_for(present, 90, "rollback-jobs-pids")


def restart_gateway(repo, keys, state):
    def present():
        inv = host_inventory(repo)
        if len(inv["gateway"]) == 1 and http_status("http://127.0.0.1:3100/api/health") == 200:
            return inv["gateway"][0]["pid"]
        return None
    existing = present()
    if existing:
        return existing
    bun = pinned_bun()
    run_dir = state_root(repo) / state["run_id"]
    run_dir.mkdir(parents=True, exist_ok=True)
    log_path = run_dir / "gateway-restart.log"
    log_handle = open(log_path, "ab", buffering=0)
    try:
        log_handle.chmod(0o600)
    except OSError:
        pass
    import subprocess as sp
    child = sp.Popen([bun, "run", "dev"], cwd=str(repo), stdin=sp.DEVNULL, stdout=log_handle, stderr=sp.STDOUT, start_new_session=True, close_fds=True)
    state.setdefault("restarted", {})["gateway_launcher_pid"] = child.pid
    return wait_for(present, 120, "rollback-gateway-health")


def restart_host(repo, keys, state):
    restarted = {}
    restarted["private_api"] = restart_private_api(repo, keys, state)
    save_state(repo, state)
    job_pids = restart_jobs(repo, keys, state)
    restarted["jobs_node"] = job_pids[0]
    restarted["jobs_rust"] = job_pids[1]
    save_state(repo, state)
    restarted["gateway"] = restart_gateway(repo, keys, state)
    state["restarted"] = {**state.get("restarted", {}), **restarted}
    save_state(repo, state)
    return restarted


def confirm_value():
    return os.environ.get("ERPX_CUTOVER_CONFIRM", "").strip()


def require_confirm(expected):
    if confirm_value() != expected:
        raise Usage("confirm-required env ERPX_CUTOVER_CONFIRM=" + expected)


def cmd_contract(repo, keys):
    names = container_names(keys)
    lines = [
        "mode=contract scope=erpx-local-development-operator-cutover52",
        "operator_gate=ERPX_LOCAL_OPERATOR=1-required-for-freeze,final,cutover,rollback read-only-modes-never-mutate",
        "target_postgres=" + names["operator_pg"] + " isolated-operator-postgres18-never-leased-devdest",
        "exact_ten_databases=erpx_dev_control,erpx_dev_control_read,erpx_dev_h001_write,erpx_dev_h001_read,erpx_dev_h002_write,erpx_dev_h002_read,erpx_dev_h003_write,erpx_dev_h003_read,erpx_dev_h004_write,erpx_dev_h004_read",
        "leased_databases=erpx_dev_rust_*-excluded-by-omission-never-live-target",
        "topology=operator-netns-private-loopback(gateway3100,private-api3197,postgres5432)+dedicated-bridge-relay-publishes-only-127.0.0.1:3100,127.0.0.1:3197",
        "runtime_gates=rendered-compose-json-relay-owner,run.sh-config-exit,native-check-exit-in-workspace,transfer-contract-exact-ten,container-inspect-publish-map,target-pg-exact-ten,host-identity-exactly-one,transfer-inventory-writers-zero",
        "web_gate=post-start-only(docker-web-operator-check-inside-netns-after-native-listens)",
        "foundation_profile=" + names["foundation_ws"] + " reuse-bind-mount-read-only-inventory",
        "source_postgres=127.0.0.1:5432 shared-host-cluster never-signalled never-stopped no-grants no-host-deletion",
        "host_writers=exact-identity-gateway-node,private-api,jobs-node,jobs-rust each-exactly-one pid+lstart+cwd+command+user revalidated-before-SIGTERM",
        "preserved=host-postgres,leased-devdest-cluster,host-clamd,foreign-3200-3299-listeners,staging,production,_erpx,tunnel,other-projects,relay-unpublished-while-host-live",
        "forbidden=ports-3000-3001-8080-any-bind-or-signal,wildcard-publish,any-publish-besides-relay-pair,credentials-in-argv-logs-git-images,duplicate-writers,auto-kill,db-grants",
        "sequence=preflight-runtime-gates-before-any-signal,freeze-gateway-then-jobs-then-private-api(SIGTERM-only),prove-frozen-twice(processes-dead+ports-free+transfer-inventory-writers=0),final-transfer-exact-ten-verify,relay-up-verify-publish-map+netns-sockets+health+pg-ten-activity+web-check",
        "final_transfer=docker-db-transfer-final-target-operator-postgres-with-its-own-confirm-and-writers-gate",
        "rollback=allowed-only-before-container-started(private-api,jobs-tmux,gateway-reverse-order); after container writers start rollback-refused-reverse-transfer-required",
        "state=.scratch/dev/cutover52/<run>/state.json mode0600 dir0700 (identities and paths only, never secret values)",
        "confirms=freeze:ERPX_CUTOVER_CONFIRM=FREEZE_HOST_DEV final:FINAL_TRANSFER cutover:CUTOVER_CONTAINER_DEV rollback:ROLLBACK_TO_HOST_DEV all-require-ERPX_LOCAL_OPERATOR=1",
        "fail_closed=any-wiring-blocker,operator-missing,duplicate-writer,identity-change,stop-timeout-with-unchanged-identity,unproven-frozen,unproven-container,relay-mismatch,web-check-failed",
    ]
    for line in lines:
        emit(line)
    return 0


def cmd_check(repo, keys, label="check"):
    blockers = []
    platform = sys.platform
    emit("mode=" + label + " platform=" + platform + " repo_head=" + repo_head(repo))
    emit("target_postgres=" + container_names(keys)["operator_pg"])
    emit("operator=" + ("on" if operator_mode() else "off"))
    inv = None
    if platform != "darwin":
        blockers.append("host-platform-required")
    else:
        try:
            inv = host_inventory(repo)
            blockers.extend(service_blockers(repo, inv))
            emit("host_gateway=" + str(len(inv["gateway"])) + " host_private_api=" + str(len(inv["private_api"])) + " host_jobs_node=" + str(len(inv["jobs_node"])) + " host_jobs_rust=" + str(len(inv["jobs_rust"])))
            emit("host_listeners=" + ",".join(sorted(inv["listeners"].keys())) if inv["listeners"] else "host_listeners=none-relevant")
        except Fail as exc:
            blockers.append("host-inventory-failed:" + scrub(str(exc)).split()[0])
    for blocker in wiring_blockers(repo, keys):
        if blocker not in blockers:
            blockers.append(blocker)
    if shutil.which("docker"):
        running = full_running(keys)
        emit("erpx_local_full_running=" + (",".join(running) if running else "none"))
        relay_on = relay_running(repo, keys) or relay_in_running(keys)
        emit("relay_running=" + ("yes" if relay_on else "no"))
        if inv is not None:
            host_live = any(inv[key] for key in ("gateway", "private_api", "jobs_node", "jobs_rust"))
            if (running or relay_on) and host_live:
                blockers.append("duplicate-writers-host-and-container")
            if host_live and container_running(keys, container_names(keys)["operator_pg"]):
                try:
                    attached = target_app_backends(keys)
                    emit("target_app_backends=" + str(attached))
                    if attached > 0:
                        blockers.append("container-writers-attached-to-target")
                except Fail:
                    blockers.append("target-ten-query-failed")
    else:
        emit("erpx_local_full_running=unproven-no-docker-cli")
    for blocker in blockers:
        emit("BLOCKER " + blocker)
    emit("CUTOVER_READY=" + ("yes" if not blockers else "no") + " blockers=" + str(len(blockers)))
    return 0 if not blockers else 1


def cmd_status(repo, keys):
    emit("mode=status platform=" + sys.platform + " repo_head=" + repo_head(repo))
    owner = lock_owner(repo)
    emit("cutover_lock=" + (owner or "none"))
    root = state_root(repo)
    if root.is_dir():
        for child in sorted(root.iterdir()):
            state_file = child / "state.json"
            if child.is_dir() and state_file.is_file() and valid_run_id(child.name):
                try:
                    data = json.loads(state_file.read_text())
                    emit("run=" + child.name + " phase=" + str(data.get("phase") or "unknown") + " updated_at=" + str(data.get("updated_at") or ""))
                except Exception:
                    emit("run=" + child.name + " phase=unparseable")
    if sys.platform != "darwin":
        emit("BLOCKER host-platform-required")
        return 1
    inv = host_inventory(repo)
    emit("host_gateway=" + str(len(inv["gateway"])) + " host_private_api=" + str(len(inv["private_api"])) + " host_jobs_node=" + str(len(inv["jobs_node"])) + " host_jobs_rust=" + str(len(inv["jobs_rust"])))
    for blocker in service_blockers(repo, inv):
        emit("BLOCKER " + blocker)
    if shutil.which("docker"):
        running = full_running(keys)
        emit("erpx_local_full_running=" + (",".join(running) if running else "none"))
        _relay_owner, relay_container = relay_info(repo, keys)
        emit("relay_container=" + (relay_container or "unproven") + " relay_running=" + ("yes" if relay_running(repo, keys) else "no"))
    return 0


def nearest_ancestor(predicate, repo, rec):
    for parent in ancestor_chain(rec["pid"]):
        if parent["user"] == current_user() and predicate(repo, parent):
            return parent
    return None


def capture_host_state(repo, inv):
    gateway = inv["gateway"][0]
    jobs_node = inv["jobs_node"][0]
    gateway_parent = nearest_ancestor(valid_gateway_parent, repo, gateway)
    jobs_parent = nearest_ancestor(valid_jobs_parent, repo, jobs_node)
    return {
        "gateway": {"listener": public_record(gateway)},
        "gateway_signal": {"record": public_record(gateway_parent) if gateway_parent else public_record(gateway)},
        "private_api": {"listener": public_record(inv["private_api"][0])},
        "jobs_node": {"record": public_record(jobs_node)},
        "jobs_signal": {"record": public_record(jobs_parent) if jobs_parent else public_record(jobs_node)},
        "jobs_rust": {"record": public_record(inv["jobs_rust"][0])},
        "leases": inv["leases"],
        "pidfiles": {"gateway": inv["gateway_pidfile"], "private_api": inv["private_api_pidfile"]},
    }


def cmd_freeze(repo, keys, run_id):
    require_operator()
    require_confirm("FREEZE_HOST_DEV")
    if sys.platform != "darwin":
        raise Fail("HOST_PLATFORM_REQUIRED darwin")
    blockers = wiring_blockers(repo, keys)
    if blockers:
        raise Fail("FREEZE_REFUSED_NOT_WIRED blockers=" + ",".join(blockers))
    if not run_id:
        run_id = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ") + "-" + str(os.getpid())
    if not valid_run_id(run_id):
        raise Usage("invalid --run value")
    lock_acquire(repo, run_id)
    state = {
        "run_id": run_id,
        "phase": "prepared",
        "repo": str(repo),
        "repo_head": repo_head(repo),
        "keys": {"local": keys["local"], "dev": keys["dev"], "found": keys["found"], "oper": keys["oper"]},
        "context": keys["ctx"],
        "target_container": container_names(keys)["operator_pg"],
        "created_at": now_iso(),
        "host": {},
        "stopped": [],
    }
    try:
        inv = host_inventory(repo)
        blockers = service_blockers(repo, inv)
        running = full_running(keys) if shutil.which("docker") else []
        if running or (shutil.which("docker") and (relay_running(repo, keys) or relay_in_running(keys))):
            blockers.append("duplicate-writers-container-running")
        if blockers:
            raise Fail("FREEZE_REFUSED_UNSAFE blockers=" + ",".join(blockers))
        state["host"] = capture_host_state(repo, inv)
        state["phase"] = "captured"
        save_state(repo, state)
        host = state["host"]
        gateway_signal = record_from_state(host["gateway_signal"]["record"])
        gateway_listener = record_from_state(host["gateway"]["listener"])
        stop_record(gateway_signal, "gateway", 90)
        state["stopped"].append("gateway")
        save_state(repo, state)
        if not wait_original_dead(gateway_listener, "gateway-listener", 60):
            raise Fail("STOP_TIMEOUT_IDENTITY_UNCHANGED_NO_KILL gateway-listener pid=" + str(gateway_listener["pid"]))
        jobs_signal = record_from_state(host["jobs_signal"]["record"])
        jobs_node = record_from_state(host["jobs_node"]["record"])
        jobs_rust = record_from_state(host["jobs_rust"]["record"])
        stop_record(jobs_signal, "jobs", 60)
        if not wait_original_dead(jobs_node, "jobs-node", 60):
            raise Fail("STOP_TIMEOUT_IDENTITY_UNCHANGED_NO_KILL jobs-node pid=" + str(jobs_node["pid"]))
        if not wait_original_dead(jobs_rust, "jobs-rust", 30):
            stop_record(jobs_rust, "jobs-rust", 30)
        state["stopped"].append("jobs")
        save_state(repo, state)
        private_rec = record_from_state(host["private_api"]["listener"])
        stop_record(private_rec, "private-api", 60)
        state["stopped"].append("private-api")
        save_state(repo, state)
        proof1 = prove_frozen(repo, keys, state)
        time.sleep(2)
        proof2 = prove_frozen(repo, keys, state)
        state["frozen_proof"] = [proof1, proof2]
        state["phase"] = "frozen"
        save_state(repo, state)
        emit("FROZEN run=" + run_id + " writers=0 proofs=2 foreign_preserved=" + str(len(proof2.get("foreign_preserved") or [])))
        return 0
    except Fail as exc:
        state["phase"] = "freeze-failed"
        state["freeze_error"] = scrub(str(exc))[:300]
        try:
            save_state(repo, state)
        except Exception:
            pass
        if state.get("stopped"):
            try:
                restart_host(repo, keys, state)
                state["phase"] = "freeze-failed-rolled-back"
                save_state(repo, state)
                lock_release(repo)
                emit("FREEZE_FAILED_ROLLED_BACK run=" + run_id)
            except Exception as rollback_exc:
                state["phase"] = "freeze-failed-rollback-failed"
                state["rollback_error"] = scrub(str(rollback_exc))[:300]
                try:
                    save_state(repo, state)
                except Exception:
                    pass
                emit("FREEZE_FAILED_ROLLBACK_FAILED run=" + run_id + " manual-review-state-preserved")
                raise Fail(str(exc) + " ROLLBACK_FAILED_MANUAL_REVIEW")
        else:
            lock_release(repo)
        raise


def require_phase(state, expected, mode):
    if state.get("phase") != expected:
        raise Fail(mode + "_REFUSED phase=" + str(state.get("phase") or "unknown") + " expected=" + expected)


def require_lock(repo, run_id):
    if lock_owner(repo) != run_id:
        raise Fail("CUTOVER_LOCK_NOT_HELD_BY_RUN")


def cmd_final(repo, keys, run_id):
    require_operator()
    require_confirm("FINAL_TRANSFER")
    if not run_id:
        raise Usage("final requires --run <run-id>")
    if sys.platform != "darwin":
        raise Fail("HOST_PLATFORM_REQUIRED darwin")
    state = load_state(repo, run_id)
    require_phase(state, "frozen", "final")
    require_lock(repo, run_id)
    blockers = target_blockers(repo, keys)
    if blockers:
        raise Fail("FINAL_REFUSED_TARGET blockers=" + ",".join(blockers))
    proof = prove_frozen(repo, keys, state)
    state["final_frozen_proof"] = proof
    save_state(repo, state)
    env = transfer_env(keys)
    env["ERPX_DB39_FINAL_CONFIRM"] = "YES_RECREATE_TARGET_DEV_DATABASES"
    target = container_names(keys)["operator_pg"]
    if target == container_names(keys)["devdest_pg"]:
        raise Fail("FINAL_REFUSED_LEASED_DEVDEST_TARGET")
    args = ["sh", str(repo / "scripts/local/docker-db-transfer.sh"), "final", "--target-container", target, "--source-writers-stopped"]
    proc = run_cap(args, env_extra=env, timeout=3600, cwd=str(repo))
    if proc.returncode != 0:
        state["phase"] = "final-failed"
        state["final_error_tail"] = clean_tail(proc.stderr or proc.stdout, limit=3)
        save_state(repo, state)
        raise Fail("FINAL_TRANSFER_FAILED rc=" + str(proc.returncode) + " " + clean_tail(proc.stderr or proc.stdout, limit=2))
    run_dir_line = ""
    result_line = ""
    for line in proc.stdout.splitlines():
        if line.startswith("run_dir="):
            run_dir_line = line.split("=", 1)[1].strip()
        if line.startswith("RESULT "):
            result_line = line.strip()
    if not run_dir_line or not result_line:
        state["phase"] = "final-failed"
        save_state(repo, state)
        raise Fail("FINAL_TRANSFER_OUTPUT_UNPROVEN")
    manifest_path = Path(run_dir_line) / "manifest.json"
    if not manifest_path.is_file():
        state["phase"] = "final-failed"
        save_state(repo, state)
        raise Fail("FINAL_TRANSFER_MANIFEST_MISSING")
    manifest = json.loads(manifest_path.read_text())
    verify = manifest.get("verify") or {}
    if manifest.get("mode") != "final" or manifest.get("container") != target:
        state["phase"] = "final-failed"
        save_state(repo, state)
        raise Fail("FINAL_TRANSFER_MANIFEST_MISMATCH")
    if verify.get("matched_tables") != verify.get("compared_tables") or verify.get("count_drift"):
        state["phase"] = "final-failed"
        save_state(repo, state)
        raise Fail("FINAL_TRANSFER_VERIFY_MISMATCH")
    try:
        found_ten = target_ten_present(keys)
    except Fail:
        state["phase"] = "final-failed"
        save_state(repo, state)
        raise Fail("FINAL_TARGET_TEN_UNPROVEN")
    if sorted(found_ten) != sorted(TEN_DBS):
        state["phase"] = "final-failed"
        save_state(repo, state)
        raise Fail("FINAL_TARGET_TEN_MISMATCH found=" + str(len(found_ten)))
    state["transfer"] = {"run_dir": run_dir_line, "manifest": str(manifest_path), "result": scrub(result_line)}
    state["phase"] = "transferred"
    save_state(repo, state)
    emit("TRANSFERRED run=" + run_id + " container=" + target)
    emit(scrub(result_line))
    return 0


def docker_exec_shell(keys, container, script, timeout=120):
    docker = shutil.which("docker")
    if not docker:
        raise Fail("DOCKER_CLI_MISSING")
    return run_cap([docker, "--context", keys["ctx"], "exec", container, "sh", "-c", script], timeout=timeout)


def cmd_cutover(repo, keys, run_id):
    require_operator()
    require_confirm("CUTOVER_CONTAINER_DEV")
    if not run_id:
        raise Usage("cutover requires --run <run-id>")
    if sys.platform != "darwin":
        raise Fail("HOST_PLATFORM_REQUIRED darwin")
    state = load_state(repo, run_id)
    require_phase(state, "transferred", "cutover")
    require_lock(repo, run_id)
    blockers = wiring_blockers(repo, keys)
    if blockers:
        raise Fail("CUTOVER_REFUSED_NOT_WIRED blockers=" + ",".join(blockers))
    if full_running(keys) or relay_running(repo, keys) or relay_in_running(keys):
        raise Fail("CUTOVER_REFUSED_CONTAINER_ALREADY_RUNNING")
    proof = prove_frozen(repo, keys, state)
    state["cutover_frozen_proof"] = proof
    save_state(repo, state)
    env = {
        "ERPX_LOCAL_KEY": keys["local"],
        "ERPX_DEV_WORKSPACE_KEY": keys["dev"],
        "ERPX_FOUNDATION_KEY": keys["found"],
        "ERPX_LOCAL_CONFIRM_LAUNCH": "internal-only",
        "ERPX_LOCAL_OPERATOR": "1",
        "COMPOSE_DISABLE_ENV_FILE": "1",
    }
    proc = run_cap(["sh", str(repo / "ops/docker/erpx-local/run.sh"), "up"], env_extra=env, timeout=900, cwd=str(repo))
    running_after = full_running(keys) if shutil.which("docker") else []
    if shutil.which("docker") and relay_running(repo, keys) and "relay" not in running_after:
        running_after = running_after + ["relay"]
    if running_after:
        state["phase"] = "container-started"
        state["container_started_at"] = now_iso()
        save_state(repo, state)
    if proc.returncode != 0:
        raise Fail("CONTAINER_UP_FAILED rc=" + str(proc.returncode) + " " + clean_tail(proc.stderr or proc.stdout, limit=2))
    if not running_after:
        state["phase"] = "container-started"
        state["container_started_at"] = now_iso()
        save_state(repo, state)
        raise Fail("CONTAINER_UP_UNPROVEN no-full-service-running")
    names = container_names(keys)
    _relay_owner, relay_container = relay_info(repo, keys)
    if not relay_container or not container_running(keys, relay_container):
        raise Fail("CONTAINER_RELAY_NOT_RUNNING")
    if not relay_in_running(keys):
        raise Fail("CONTAINER_RELAY_IN_NOT_RUNNING")
    publish_map = published_map(keys)
    relay_entries = publish_map.get(relay_container) or []
    relay_pairs = sorted((target, published, host_ip) for (host_ip, published, target) in relay_entries)
    if relay_pairs != sorted(RELAY_PUBLISHES):
        raise Fail("CONTAINER_RELAY_PUBLISH_MISMATCH")
    unexpected = sorted(name for name in publish_map if name != relay_container)
    if unexpected:
        raise Fail("CONTAINER_UNEXPECTED_PUBLISHES " + ",".join(unexpected))
    probe_script = "python3 -c \"import socket; [socket.create_connection(('127.0.0.1', p), timeout=3).close() for p in (5432, 3100, 3197)]; print('NETNS_SOCKETS_OK')\""
    probe = docker_exec_shell(keys, names["operator_ws"], probe_script, timeout=60)
    if probe.returncode != 0 or "NETNS_SOCKETS_OK" not in probe.stdout:
        raise Fail("CONTAINER_NETNS_PROBE_FAILED")
    if http_status("http://127.0.0.1:3100/api/health") != 200:
        raise Fail("CONTAINER_GATEWAY_HEALTH_FAILED")
    if http_status("http://127.0.0.1:3197/") == 0:
        raise Fail("CONTAINER_PRIVATE_API_PROBE_FAILED")
    try:
        count_text = str(target_app_backends(keys))
    except Fail:
        raise Fail("CONTAINER_DB_ACTIVITY_PROBE_FAILED")
    if int(count_text) < 1:
        raise Fail("CONTAINER_DB_ACTIVITY_PROBE_FAILED")
    web_blockers = web_runtime_blockers(repo, keys)
    if web_blockers:
        raise Fail("CONTAINER_WEB_CHECK_FAILED blockers=" + ",".join(web_blockers))
    state["phase"] = "cutover-live"
    state["cutover_verified_at"] = now_iso()
    state["container_db_app_backends"] = int(count_text)
    save_state(repo, state)
    emit("CUTOVER_LIVE run=" + run_id + " gateway_health=200 private_api=responding container_db_app_backends=" + count_text)
    return 0


def cmd_rollback(repo, keys, run_id):
    require_operator()
    require_confirm("ROLLBACK_TO_HOST_DEV")
    if not run_id:
        raise Usage("rollback requires --run <run-id>")
    if sys.platform != "darwin":
        raise Fail("HOST_PLATFORM_REQUIRED darwin")
    state = load_state(repo, run_id)
    if state.get("phase") not in ("frozen", "transferred"):
        raise Fail("ROLLBACK_REFUSED phase=" + str(state.get("phase") or "unknown") + " container-writers-may-have-accepted-writes")
    require_lock(repo, run_id)
    if shutil.which("docker") and (full_running(keys) or relay_running(repo, keys) or relay_in_running(keys)):
        raise Fail("ROLLBACK_REFUSED_CONTAINER_RUNNING")
    proof = prove_frozen(repo, keys, state)
    state["rollback_frozen_proof"] = proof
    save_state(repo, state)
    restart_host(repo, keys, state)
    state["phase"] = "host-restored"
    save_state(repo, state)
    lock_release(repo)
    emit("ROLLBACK_OK run=" + run_id + " host=restored lock=released")
    return 0


def parse_run_option(args):
    run_id = os.environ.get("ERPX_CUTOVER_RUN_ID", "").strip() or None
    rest = []
    index = 0
    while index < len(args):
        arg = args[index]
        if arg == "--run":
            if index + 1 >= len(args):
                raise Usage("--run requires a value")
            run_id = args[index + 1]
            index += 2
        elif arg.startswith("--run="):
            run_id = arg.split("=", 1)[1]
            index += 1
        else:
            rest.append(arg)
            index += 1
    if rest:
        raise Usage("unknown-option")
    return run_id


def usage_text():
    return "Usage: sh scripts/local/docker-cutover.sh contract|check|preflight|status|freeze|final|cutover|rollback [--run <run-id>]"


def main(argv):
    if len(argv) < 1 or argv[0] in ("-h", "--help", "help"):
        print(usage_text(), file=sys.stderr)
        return 2
    mode = argv[0]
    if mode not in ("contract", "check", "preflight", "status", "freeze", "final", "cutover", "rollback"):
        print(usage_text(), file=sys.stderr)
        return 2
    try:
        env_hygiene()
        repo = find_repo()
        keys = resolve_keys()
        run_id = parse_run_option(argv[1:])
        if mode == "contract":
            if argv[1:]:
                raise Usage("contract takes no options")
            return cmd_contract(repo, keys)
        if mode in ("check", "preflight"):
            if argv[1:]:
                raise Usage(mode + " takes no options")
            return cmd_check(repo, keys, mode)
        if mode == "status":
            if argv[1:]:
                raise Usage("status takes no options")
            return cmd_status(repo, keys)
        if mode == "freeze":
            return cmd_freeze(repo, keys, run_id)
        if mode == "final":
            return cmd_final(repo, keys, run_id)
        if mode == "cutover":
            return cmd_cutover(repo, keys, run_id)
        return cmd_rollback(repo, keys, run_id)
    except Usage as exc:
        print("FAIL " + scrub(str(exc)), file=sys.stderr)
        print(usage_text(), file=sys.stderr)
        return 2
    except Fail as exc:
        print("FAIL " + scrub(str(exc)), file=sys.stderr)
        return 1
    except subprocess.TimeoutExpired:
        print("FAIL TIMEOUT", file=sys.stderr)
        return 1
    except BrokenPipeError:
        return 1
    except Exception as exc:
        print("FAIL UNEXPECTED " + type(exc).__name__ + " " + scrub(str(exc))[:300], file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))




ERPX_CUTOVER52_PY
