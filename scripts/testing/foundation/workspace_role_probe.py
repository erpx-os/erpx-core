#!/usr/bin/env python3
import argparse
import json
import os
import re
import secrets
import shutil
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import urllib.parse
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
PKG = "erpx-agent-server"
TARGET = "supplementary_menu_postgres"
TEST = "workspace_revision_app_role_activation_grant_boundary"
ADMIN = "erpx_probe_admin"
MIG = "erpx_probe_migration"
APP = "erpx_probe_app"
JOBS = "erpx_probe_jobs"
TMP_RE = re.compile(r"/tmp/erpx-wsrole-[A-Za-z0-9]{6,12}")
NAME_RE = re.compile(r"[A-Za-z0-9][A-Za-z0-9_.\-]{0,127}")
ID_RE = re.compile(r"[0-9a-f]{64}")
CTX = "colima-erpx-foundation"
PROJECT = "erpx-macdev"
BIN_RE = re.compile(r"supplementary_menu_postgres(?:-[0-9a-f]+)?")
URL_RE = re.compile(r"postgres(?:ql)?://[^\s'\"]+")
KV_RE = re.compile(r"(?i)\b(password|passwd|secret|token)\b\s*[:=]\s*\S+")
NATIVE_NAME_RE = re.compile(r"erpx-nt-[A-Za-z0-9]{6,12}")
NATIVE_PORT = 5432


class ProbeError(Exception):
    pass


class Halt(ProbeError):
    pass


def red(text, limit=800):
    text = URL_RE.sub("<redacted-url>", text or "")
    text = re.sub(
        r"(?i)\b[A-Za-z0-9_]*(?:password|passwd|secret|token)[A-Za-z0-9_]*=[^\s\",']+",
        "<redacted>", text or "",
    )
    text = KV_RE.sub(r"\1=<redacted>", text)
    return text.strip()[-limit:]


def clean_env():
    skip = ("PG", "ERPX_", "DATABASE_")
    env = {k: v for k, v in os.environ.items() if not k.startswith(skip)}
    env.pop("CARGO_TARGET_DIR", None)
    env.pop("DOCKER_HOST", None)
    env.pop("DOCKER_CONTEXT", None)
    return env


def kill_group(proc):
    try:
        os.killpg(proc.pid, signal.SIGKILL)
    except (ProcessLookupError, PermissionError, OSError):
        proc.kill()


def run(argv, timeout, label, inp=None, env=None, cwd=None):
    try:
        proc = subprocess.Popen(
            argv,
            stdin=subprocess.PIPE if inp is not None else subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            env=env,
            cwd=cwd,
            start_new_session=True,
        )
    except OSError as err:
        raise ProbeError(f"{label} could not start: {err.strerror or err}") from None
    try:
        stdout, stderr = proc.communicate(input=inp, timeout=timeout)
    except subprocess.TimeoutExpired:
        kill_group(proc)
        stdout, stderr = proc.communicate()
        raise ProbeError(f"{label} timed out after {timeout}s: {red((stdout or '') + (stderr or ''))}") from None
    except BaseException:
        kill_group(proc)
        proc.wait()
        raise
    return subprocess.CompletedProcess(argv, proc.returncode, stdout, stderr)


def out(argv, timeout, label, **kw):
    res = run(argv, timeout, label, **kw)
    if res.returncode != 0:
        raise ProbeError(f"{label} failed rc={res.returncode}: {red(res.stderr or res.stdout)}")
    return res.stdout.strip()


def check_binary(path):
    deps = (ROOT / "target" / "debug" / "deps").resolve()
    cand = path.resolve() if path.is_absolute() else (Path.cwd() / path).resolve()
    try:
        cand.relative_to(deps)
    except ValueError:
        raise ProbeError("test binary must be under target/debug/deps") from None
    if not cand.is_file() or not os.access(cand, os.X_OK):
        raise ProbeError("test binary is not an executable file under target/debug/deps")
    if not BIN_RE.fullmatch(cand.name):
        raise ProbeError("test binary name must be supplementary_menu_postgres[-hash]")
    return cand


def build_binary(timeout):
    cargo = shutil.which("cargo")
    if not cargo:
        raise ProbeError("cargo not found on PATH")
    print("workspace role probe: compiling exact test target natively", flush=True)
    argv = [
        cargo, "test", "-p", PKG, "--test", TARGET, "--no-run",
        "--locked", "--message-format=json",
    ]
    res = run(argv, timeout, "cargo build", env=clean_env(), cwd=str(ROOT))
    if res.returncode != 0:
        raise ProbeError(f"cargo build failed rc={res.returncode}: {red(res.stderr)}")
    found = None
    for line in res.stdout.splitlines():
        line = line.strip()
        if not line.startswith("{"):
            continue
        try:
            msg = json.loads(line)
        except json.JSONDecodeError:
            continue
        if msg.get("reason") != "compiler-artifact":
            continue
        tgt = msg.get("target") or {}
        exe = msg.get("executable")
        prof = msg.get("profile") or {}
        if tgt.get("name") == TARGET and exe and prof.get("test"):
            found = exe
    if not found:
        raise ProbeError("cargo build produced no supplementary_menu_postgres test executable")
    return check_binary(Path(found))


def docker_base():
    return ["docker", "--context", CTX]


def inspect_container(base, ident):
    res = run(base + ["inspect", ident], 30, "docker inspect")
    if res.returncode != 0:
        raise ProbeError(f"docker inspect failed rc={res.returncode}: {red(res.stderr)}")
    try:
        data = json.loads(res.stdout)
    except json.JSONDecodeError:
        raise ProbeError("docker inspect returned invalid JSON") from None
    if not isinstance(data, list) or len(data) != 1 or not isinstance(data[0], dict):
        raise ProbeError("docker inspect must resolve to exactly one container")
    entry = data[0]
    labels = ((entry.get("Config") or {}).get("Labels")) or {}
    if not isinstance(labels, dict):
        raise ProbeError("container labels missing")
    if labels.get("com.docker.compose.project") != PROJECT:
        raise ProbeError("container compose project must be erpx-macdev")
    if labels.get("com.docker.compose.service") != "postgres":
        raise ProbeError("container compose service must be postgres")
    oneoff = labels.get("com.docker.compose.oneoff")
    if oneoff not in (None, "False", "false"):
        raise ProbeError("container must not be a compose one-off container")
    image = ((entry.get("Config") or {}).get("Image")) or ""
    if not re.match(r"postgres:18(?:[.\-_@]|$)", image):
        raise ProbeError("container image must be postgres:18")
    state = entry.get("State") or {}
    if state.get("Running") is not True or state.get("Status") != "running":
        raise ProbeError("container must be running")
    cid = entry.get("Id") or ""
    if not ID_RE.fullmatch(cid):
        raise ProbeError("container Id must be a full docker ID")
    mode = ((entry.get("HostConfig") or {}).get("NetworkMode")) or ""
    if not mode or mode.lower() == "host" or mode.startswith(("container:", "service:")):
        raise ProbeError("container must not use host or shared container network")
    nets = ((entry.get("NetworkSettings") or {}).get("Networks")) or {}
    if not isinstance(nets, dict) or "host" in nets:
        raise ProbeError("container must not use host or shared container network")
    return cid


def exec_base(base, cid):
    return base + ["exec", "-u", "postgres", "-i", cid]


def setup_cluster(ex, tmp, state):
    data = tmp + "/cluster"
    state["data"] = data
    out(ex + ["initdb", "-D", data, "--auth-local=trust", "--auth-host=reject",
              "--no-locale", "-E", "UTF8", "-U", ADMIN], 120, "initdb")
    script = (
        'printf "%s\\n" "local all all trust" '
        '"host all erpx_probe_migration 127.0.0.1/32 trust" '
        '"host all all all reject" > "$1/pg_hba.conf"'
    )
    out(ex + ["sh", "-ec", script, "sh", data], 30, "pg_hba write")
    print("workspace role probe: starting disposable cluster on container loopback", flush=True)
    started = False
    port = 0
    last = ""
    for _ in range(5):
        port = 49152 + secrets.randbelow(16000)
        opts = (
            f"-k {tmp} -h 127.0.0.1 -p {port} "
            "-c shared_buffers=16MB -c max_connections=12"
        )
        try:
            res = run(ex + ["pg_ctl", "-D", data, "-l", tmp + "/probe.log",
                            "-o", opts, "-w", "start"], 60, "pg_ctl start")
        except ProbeError as err:
            status = run(ex + ["pg_ctl", "-D", data, "status"], 30, "pg_ctl status")
            if status.returncode == 0:
                started = True
                break
            raise err from None
        if res.returncode == 0:
            started = True
            break
        status = run(ex + ["pg_ctl", "-D", data, "status"], 30, "pg_ctl status")
        if status.returncode == 0:
            started = True
            break
        last = red(res.stderr or res.stdout)
    if not started:
        raise ProbeError(f"pg_ctl start failed after retries: {last}")
    state["started"] = True
    sql = (
        f"CREATE ROLE {MIG} LOGIN CREATEDB NOINHERIT; "
        f"CREATE ROLE {APP} NOLOGIN; CREATE ROLE {JOBS} NOLOGIN; "
        f"GRANT {APP} TO {MIG}; "
        f"CREATE DATABASE erpx_probe OWNER {MIG} TEMPLATE template0;"
    )
    out(ex + ["psql", "-h", tmp, "-p", str(port), "-U", ADMIN, "-d", "postgres",
              "-XqAt", "-v", "ON_ERROR_STOP=1"], 60, "role bootstrap", inp=sql)
    return data, port, started


def verify_inside(psql, sock, port, listen):
    sql = (
        "SELECT version() LIKE 'PostgreSQL 18.%';"
        "SELECT current_setting('listen_addresses');"
        "SELECT current_setting('port');"
        "SELECT rolname||'|'||(CASE WHEN rolcanlogin THEN 't' ELSE 'f' END)"
        "||'|'||(CASE WHEN rolsuper THEN 't' ELSE 'f' END)"
        "||'|'||(CASE WHEN rolcreaterole THEN 't' ELSE 'f' END)"
        "||'|'||(CASE WHEN rolcreatedb THEN 't' ELSE 'f' END) "
        f"FROM pg_roles WHERE rolname IN ('{APP}','{JOBS}','{MIG}') ORDER BY rolname;"
        f"SELECT EXISTS(SELECT 1 FROM pg_auth_members m "
        "JOIN pg_roles r ON r.oid=m.roleid JOIN pg_roles u ON u.oid=m.member "
        f"WHERE r.rolname='{APP}' AND u.rolname='{MIG}');"
        "SELECT pg_get_userbyid(datdba) FROM pg_database WHERE datname='erpx_probe';"
    )
    got = out(psql + ["-h", sock, "-p", str(port), "-U", ADMIN, "-d", "postgres",
                  "-XqAt", "-v", "ON_ERROR_STOP=1"], 60, "inside verification", inp=sql)
    want = [
        "t", listen, str(port),
        f"{APP}|f|f|f|f", f"{JOBS}|f|f|f|f", f"{MIG}|t|f|f|t",
        "t", MIG,
    ]
    if got.splitlines() != want:
        raise ProbeError("disposable cluster isolation verification mismatch")
    mode = "loopback only" if listen else "unix socket only"
    print(f"workspace role probe: isolated cluster verified (PG18, {mode}, roles)", flush=True)


def read_exact(sock, n):
    buf = b""
    while len(buf) < n:
        part = sock.recv(n - len(buf))
        if not part:
            raise ProbeError("relay connection closed during handshake")
        buf += part
    return buf


def handshake(sock_path):
    sock = socket.socket(socket.AF_UNIX)
    sock.settimeout(15)
    try:
        sock.connect(sock_path)
        body = struct.pack("!I", 196608)
        for key, val in (("user", MIG), ("database", "postgres")):
            body += key.encode() + b"\0" + val.encode() + b"\0"
        body += b"\0"
        sock.sendall(struct.pack("!I", len(body) + 4) + body)
        params = {}
        while True:
            kind = read_exact(sock, 1).decode(errors="replace")
            size = struct.unpack("!I", read_exact(sock, 4))[0]
            if size < 4 or size > 1048576:
                raise ProbeError("relay handshake returned invalid message size")
            payload = read_exact(sock, size - 4)
            if kind == "R":
                code = struct.unpack("!I", payload[:4])[0] if len(payload) >= 4 else -1
                if code != 0:
                    raise ProbeError("relay handshake requires non-trust authentication")
            elif kind == "S":
                bits = payload.rstrip(b"\0").split(b"\0")
                if len(bits) >= 2:
                    params[bits[0].decode(errors="replace")] = bits[1].decode(errors="replace")
            elif kind == "E":
                raise ProbeError(f"relay handshake rejected: {red(payload.decode(errors='replace'))}")
            elif kind == "Z":
                break
            elif kind in ("K", "N"):
                continue
            else:
                raise ProbeError("relay handshake returned unexpected message")
        ver = params.get("server_version", "")
        if not ver.startswith("18."):
            raise ProbeError("relay handshake did not reach a PostgreSQL 18 server")
        try:
            sock.sendall(b"X" + struct.pack("!I", 4))
        except OSError:
            pass
    except socket.timeout:
        raise ProbeError("relay handshake timed out") from None
    except OSError as err:
        raise ProbeError(f"relay handshake failed: {err.strerror or err}") from None
    finally:
        sock.close()
    print("workspace role probe: host socket relay verified", flush=True)


class Relay:
    def __init__(self, ex, port, host_dir):
        self.ex = ex
        self.port = port
        self.dir = host_dir
        self.path = os.path.join(host_dir, ".s.PGSQL.5432")
        self.srv = None
        self.live = set()
        self.lock = threading.Lock()
        self.thread = None

    def start(self):
        srv = socket.socket(socket.AF_UNIX)
        srv.bind(self.path)
        os.chmod(self.path, 0o600)
        srv.listen(16)
        srv.settimeout(0.5)
        self.srv = srv
        self.thread = threading.Thread(target=self._accept, daemon=True)
        self.thread.start()

    def _accept(self):
        srv = self.srv
        while True:
            try:
                conn, _ = srv.accept()
            except socket.timeout:
                continue
            except (OSError, AttributeError):
                return
            threading.Thread(target=self._bridge, args=(conn,), daemon=True).start()

    def _track(self, item, add=True):
        with self.lock:
            if add:
                self.live.add(item)
            else:
                self.live.discard(item)

    def _bridge(self, conn):
        proc = None
        try:
            proc = subprocess.Popen(
                self.ex + ["nc", "127.0.0.1", str(self.port)],
                stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                stderr=subprocess.DEVNULL,
            )
            self._track((conn, proc))

            def pump():
                try:
                    while True:
                        chunk = conn.recv(65536)
                        if not chunk:
                            break
                        proc.stdin.write(chunk)
                        proc.stdin.flush()
                except (OSError, ValueError):
                    pass
                finally:
                    try:
                        proc.stdin.close()
                    except (OSError, ValueError):
                        pass

            threading.Thread(target=pump, daemon=True).start()
            source = proc.stdout
            read1 = getattr(source, "read1", None)
            while True:
                chunk = read1(65536) if read1 else source.read(65536)
                if not chunk:
                    break
                conn.sendall(chunk)
        except (OSError, ValueError):
            pass
        finally:
            self._track((conn, proc), add=False)
            try:
                conn.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass
            conn.close()
            if proc is not None:
                try:
                    proc.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait(timeout=5)

    def stop(self):
        if self.srv is not None:
            try:
                self.srv.close()
            except OSError:
                pass
            self.srv = None
        with self.lock:
            live = list(self.live)
        for conn, proc in live:
            try:
                conn.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass
            if proc is not None and proc.poll() is None:
                proc.terminate()
        if self.thread is not None:
            self.thread.join(timeout=5)
            self.thread = None


def cleanup(ex, tmp, data, started):
    if tmp is None or not TMP_RE.fullmatch(tmp):
        return
    if started:
        res = run(ex + ["pg_ctl", "-D", data, "-m", "fast", "-w", "stop"], 60, "pg_ctl stop")
        if res.returncode != 0:
            raise ProbeError(f"pg_ctl stop failed rc={res.returncode}: {red(res.stderr)}")
        gone = run(ex + ["test", "!", "-f", data + "/postmaster.pid"], 30, "stop check")
        if gone.returncode != 0:
            raise ProbeError("disposable cluster stop unconfirmed; directory left in place")
    else:
        gone = run(ex + ["test", "!", "-f", data + "/postmaster.pid"], 30, "stop check")
        if gone.returncode != 0:
            raise ProbeError("pid file present but cluster not started by this probe; directory left in place")
    hold = run(ex + ["test", "-d", tmp], 30, "tmp check")
    if hold.returncode != 0:
        return
    res = run(ex + ["rm", "-rf", "--", tmp], 60, "tmp cleanup")
    if res.returncode != 0:
        raise ProbeError(f"validated tmp cleanup failed rc={res.returncode}: {red(res.stderr)}")
    print("workspace role probe: disposable cluster removed", flush=True)


def pg_tools(spec):
    raw = Path(spec)
    if not raw.is_absolute():
        raise ProbeError("--postgres-bin must be an absolute path")
    cand = raw.resolve()
    if cand.is_file() and cand.name == "postgres":
        bindir = cand.parent
    elif (cand / "bin" / "postgres").is_file():
        bindir = (cand / "bin").resolve()
    elif (cand / "postgres").is_file():
        bindir = cand
    else:
        raise ProbeError(
            "--postgres-bin must be a PostgreSQL bin directory, "
            "installation prefix, or postgres binary"
        )
    if "postgresql@18" not in bindir.parts:
        raise ProbeError("--postgres-bin must resolve into a Homebrew postgresql@18 installation")
    tools = {}
    for name in ("postgres", "initdb", "pg_ctl", "psql", "pg_config"):
        path = (bindir / name).resolve()
        if path.parent != bindir or not path.is_file() or not os.access(path, os.X_OK):
            raise ProbeError(f"--postgres-bin installation is missing executable {name}")
        tools[name] = path
    env = clean_env()
    for name in ("postgres", "initdb", "pg_config"):
        ver = out([str(tools[name]), "--version"], 30, f"{name} --version", env=env)
        if not re.search(r"PostgreSQL\)? 18\.", ver):
            raise ProbeError(f"{name} at --postgres-bin is not PostgreSQL 18")
    cfg = out([str(tools["pg_config"]), "--bindir"], 30, "pg_config --bindir", env=env)
    if Path(cfg.strip()).resolve() != bindir:
        raise ProbeError("pg_config --bindir does not match the --postgres-bin installation")
    return tools


def native_root():
    alphabet = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789"
    raw = None
    for _ in range(100):
        name = "erpx-nt-" + "".join(secrets.choice(alphabet) for _ in range(8))
        if not NATIVE_NAME_RE.fullmatch(name):
            continue
        try:
            os.mkdir(Path("/tmp") / name, 0o700)
        except FileExistsError:
            continue
        raw = Path("/tmp") / name
        break
    if raw is None:
        raise ProbeError("native socket directory could not be created")
    try:
        os.chmod(raw, 0o700)
        root = raw.resolve()
        if not NATIVE_NAME_RE.fullmatch(root.name):
            raise ProbeError("native socket directory name unvalidated")
        if root.parent != Path("/tmp").resolve():
            raise ProbeError("native socket directory must be directly under /tmp")
        if raw.is_symlink() or not root.is_dir():
            raise ProbeError("native socket directory must be a real directory")
        if root.stat().st_mode & 0o077:
            raise ProbeError("native socket directory must be owner-only (0700)")
        if "'" in str(root) or any(ch.isspace() for ch in str(root)):
            raise ProbeError("native socket directory path contains unsafe characters")
        if len(str(root)) > 90:
            raise ProbeError("native socket directory path too long for a Unix socket")
    except BaseException:
        if raw.is_dir() and not raw.is_symlink():
            try:
                os.rmdir(raw)
            except OSError:
                pass
        raise
    return root


def check_native_cluster(psql, root, data):
    sql = (
        "SELECT version() LIKE 'PostgreSQL 18.%';"
        "SELECT current_setting('server_version_num');"
        "SELECT current_setting('data_directory');"
        "SELECT current_setting('config_file');"
        "SELECT current_setting('unix_socket_directories');"
        "SELECT current_setting('listen_addresses');"
        "SELECT current_setting('port');"
        f"SELECT count(*) FROM pg_roles WHERE rolname IN ('{MIG}','{APP}','{JOBS}');"
    )
    got = out(psql + ["-h", str(root), "-p", str(NATIVE_PORT), "-U", ADMIN, "-d", "postgres",
                      "-XqAt", "-v", "ON_ERROR_STOP=1"], 60, "cluster identity check",
              inp=sql, env=clean_env())
    lines = got.splitlines()
    want_tail = [str(data), str(data / "postgresql.conf"), str(root), "", str(NATIVE_PORT), "0"]
    if len(lines) != 8 or lines[0] != "t" or lines[2:] != want_tail:
        raise ProbeError("disposable cluster identity mismatch before role creation")
    try:
        num = int(lines[1])
    except ValueError:
        raise ProbeError("cluster server_version_num unparsable") from None
    if not 180000 <= num < 190000:
        raise ProbeError("disposable cluster is not PostgreSQL 18 before role creation")
    print("workspace role probe: native PG18 cluster identity verified before role creation", flush=True)


def setup_native(tools, root, state):
    data = root / "cluster"
    state["data"] = str(data)
    env = clean_env()
    print("workspace role probe: starting disposable cluster on private unix socket", flush=True)
    out([str(tools["initdb"]), "-D", str(data), "--auth-local=trust", "--auth-host=reject",
         "--no-locale", "-E", "UTF8", "-U", ADMIN], 120, "initdb", env=env, cwd=str(root))
    hba = [
        f"local all {ADMIN} trust",
        f"local all {MIG} trust",
        "local all all reject",
        "host all all all reject",
    ]
    (data / "pg_hba.conf").write_text("\n".join(hba) + "\n", encoding="utf-8")
    if (data / "pg_hba.conf").read_text(encoding="utf-8").splitlines() != hba:
        raise ProbeError("pg_hba.conf verification mismatch")
    conf = [
        "listen_addresses = ''",
        f"unix_socket_directories = '{root}'",
        f"port = {NATIVE_PORT}",
        "unix_socket_permissions = 0700",
        "shared_buffers = '16MB'",
        "max_connections = 12",
    ]
    with (data / "postgresql.conf").open("a", encoding="utf-8") as fh:
        fh.write("\n".join(conf) + "\n")
    res = run([str(tools["pg_ctl"]), "-D", str(data), "-l", str(root / "probe.log"), "-w", "start"],
              60, "pg_ctl start", env=env)
    if res.returncode != 0:
        status = run([str(tools["pg_ctl"]), "-D", str(data), "status"], 30, "pg_ctl status", env=env)
        if status.returncode != 0:
            raise ProbeError(f"pg_ctl start failed rc={res.returncode}: {red(res.stderr or res.stdout)}")
    state["started"] = True
    psql = [str(tools["psql"])]
    check_native_cluster(psql, root, data)
    sql = (
        f"CREATE ROLE {MIG} LOGIN CREATEDB NOINHERIT; "
        f"CREATE ROLE {APP} NOLOGIN; CREATE ROLE {JOBS} NOLOGIN; "
        f"GRANT {APP} TO {MIG}; "
        f"CREATE DATABASE erpx_probe OWNER {MIG} TEMPLATE template0;"
    )
    out(psql + ["-h", str(root), "-p", str(NATIVE_PORT), "-U", ADMIN, "-d", "postgres",
                "-XqAt", "-v", "ON_ERROR_STOP=1"], 60, "role bootstrap", inp=sql, env=env)
    return data, NATIVE_PORT


def cleanup_native(tools, root, data, started):
    if root is None or root != root.resolve() or not NATIVE_NAME_RE.fullmatch(root.name):
        raise ProbeError("native directory unvalidated; left in place")
    if root.parent != Path("/tmp").resolve() or root.is_symlink() or not root.is_dir():
        raise ProbeError("native directory unvalidated; left in place")
    if root.stat().st_mode & 0o077:
        raise ProbeError("native directory not owner-only; left in place")
    if data != root / "cluster":
        raise ProbeError("native data directory unvalidated; left in place")
    env = clean_env()
    pid = data / "postmaster.pid"
    if started:
        res = run([str(tools["pg_ctl"]), "-D", str(data), "-m", "fast", "-w", "stop"],
                  60, "pg_ctl stop", env=env)
        if res.returncode != 0:
            raise ProbeError(f"pg_ctl stop failed rc={res.returncode}: {red(res.stderr)}")
        status = run([str(tools["pg_ctl"]), "-D", str(data), "status"], 30, "pg_ctl status", env=env)
        if status.returncode == 0 or pid.exists():
            raise ProbeError("disposable cluster stop unconfirmed; directory left in place")
    elif pid.exists():
        raise ProbeError("pid file present but cluster not started by this probe; directory left in place")
    shutil.rmtree(root)
    if root.exists():
        raise ProbeError("native directory cleanup unconfirmed")
    print("workspace role probe: disposable cluster removed", flush=True)


def run_exact(binary, fixture, args):
    env = clean_env()
    env["ERPX_PROBE_FIXTURE_URL"] = fixture
    print(f"workspace role probe: running only {TEST}", flush=True)
    try:
        res = run([str(binary), "--ignored", "--exact", TEST],
                  args.timeout, "test binary", env=env, cwd=str(ROOT))
    except ProbeError as err:
        print(f"error: {err}", file=sys.stderr)
        return 124
    shown = red((res.stdout or "") + (res.stderr or ""), limit=20000)
    if shown:
        print(shown, flush=True)
    if res.returncode != 0:
        return res.returncode if 0 < res.returncode < 256 else 1
    if re.search(rf"(?m)^test {re.escape(TEST)} \.\.\. ok$", res.stdout or "") and "1 passed; 0 failed" in (res.stdout or ""):
        print("workspace role probe: PASS", flush=True)
        return 0
    print("error: named test did not run exactly once (zero or mismatched tests)", file=sys.stderr)
    return 1


def parse_args(argv=None):
    parser = argparse.ArgumentParser(
        description=(
            "Opt-in workspace role probe: compile or reuse the exact "
            "supplementary_menu_postgres test binary, start a disposable "
            "PostgreSQL 18 cluster inside the Compose erpx-macdev "
            "postgres container on docker context colima-erpx-foundation "
            "(docker exec as postgres by exact container ID, unique mktemp "
            "directory, container loopback only, no exposed ports), relay "
            "it over a private host Unix socket, and run only the named "
            "ignored workspace role test. Never connects to the default "
            "PostgreSQL instance and never touches shared databases. "
            "With --native and --postgres-bin it instead runs a disposable "
            "PostgreSQL 18 cluster from the existing Homebrew installation "
            "on a private Unix socket only (TCP disabled) in a short "
            "owner-only socket directory directly under /tmp, with "
            "authentication limited to the probe admin and migration roles "
            "and every other local or host connection rejected."
        ),
        epilog=(
            "examples: workspace_role_probe.py "
            "--docker-context colima-erpx-foundation "
            "--container <id-or-name> "
            "(compiles the exact target first); workspace_role_probe.py "
            "--docker-context colima-erpx-foundation "
            "--container <id-or-name> --test-binary "
            "target/debug/deps/supplementary_menu_postgres-<hash> "
            "(skips compilation). Native mode: workspace_role_probe.py "
            "--native --postgres-bin /opt/homebrew/opt/postgresql@18/bin "
            "(reuses the exact test binary selection; private Unix socket "
            "only, TCP disabled). The precompiled binary must have been "
            "built from this checkout. Exit status propagates the test "
            "binary status; zero matched tests is a failure."
        ),
    )
    parser.add_argument(
        "--container",
        help="explicit Compose erpx-macdev postgres container name or ID, validated by docker inspect compose labels, postgres:18 image and network mode; required unless --native; no default",
    )
    parser.add_argument(
        "--docker-context",
        help="required docker context unless --native; only colima-erpx-foundation is accepted on this host",
    )
    parser.add_argument(
        "--native", action="store_true",
        help="run the disposable cluster natively from --postgres-bin on a private Unix socket only, without Docker",
    )
    parser.add_argument(
        "--postgres-bin",
        help="absolute path to an existing Homebrew PostgreSQL 18 bin directory, installation prefix, or postgres binary; required with --native, forbidden without it",
    )
    group = parser.add_mutually_exclusive_group()
    group.add_argument(
        "--build", action="store_true",
        help="compile the exact cargo test target natively before starting the cluster (default when --test-binary is omitted)",
    )
    group.add_argument(
        "--test-binary",
        help="precompiled test binary restricted to target/debug/deps/supplementary_menu_postgres[-hash]",
    )
    parser.add_argument(
        "--timeout", type=int, default=300,
        help="test binary timeout in seconds (default 300)",
    )
    parser.add_argument(
        "--compile-timeout", type=int, default=1800,
        help="cargo build timeout in seconds (default 1800)",
    )
    args = parser.parse_args(argv)
    if args.native:
        if args.container or args.docker_context:
            parser.error("--container and --docker-context are not allowed with --native")
        if not args.postgres_bin:
            parser.error("--postgres-bin is required with --native")
    else:
        if args.postgres_bin:
            parser.error("--postgres-bin requires --native")
        if not NAME_RE.fullmatch(args.container or ""):
            parser.error("--container must be a plain container name or ID")
        if args.docker_context != CTX:
            parser.error("--docker-context must be colima-erpx-foundation")
    if not 1 <= args.timeout <= 3600:
        parser.error("--timeout must be between 1 and 3600")
    if not 1 <= args.compile_timeout <= 7200:
        parser.error("--compile-timeout must be between 1 and 7200")
    return args


def main(argv=None):
    args = parse_args(argv)
    if not args.native and os.environ.get("DOCKER_HOST"):
        print("error: inherited DOCKER_HOST redirect refused; unset it and pass --docker-context colima-erpx-foundation", file=sys.stderr)
        return 1
    os.environ.pop("DOCKER_HOST", None)
    os.environ.pop("DOCKER_CONTEXT", None)
    if not (ROOT / "Cargo.toml").is_file():
        print("error: workspace Cargo.toml not found from script location", file=sys.stderr)
        return 1
    if not args.native and not shutil.which("docker"):
        print("error: docker not found on PATH", file=sys.stderr)
        return 1

    def halt(signum, frame):
        raise Halt(f"terminated by signal {signum}")

    signal.signal(signal.SIGTERM, halt)
    signal.signal(signal.SIGINT, halt)
    base = None if args.native else docker_base()
    tmp = None
    ex = None
    root = None
    tools = None
    state = {"started": False, "data": None}
    relay = None
    rc = 1
    try:
        if args.native:
            tools = pg_tools(args.postgres_bin)
        if args.test_binary:
            binary = check_binary(Path(args.test_binary))
        else:
            binary = build_binary(args.compile_timeout)
        if args.native:
            root = native_root()
            print("workspace role probe: creating disposable cluster on private unix socket", flush=True)
            data, port = setup_native(tools, root, state)
            verify_inside([str(tools["psql"])], str(root), port, "")
            handshake(str(root / f".s.PGSQL.{port}"))
            quoted = urllib.parse.quote(str(root), safe="/-_.")
            fixture = f"postgres://{MIG}@localhost/postgres?host={quoted}"
            rc = run_exact(binary, fixture, args)
        else:
            cid = inspect_container(base, args.container)
            print("workspace role probe: container validated, creating disposable cluster", flush=True)
            ex = exec_base(base, cid)
            tmp = out(ex + ["mktemp", "-d", "/tmp/erpx-wsrole-XXXXXXXX"], 30, "mktemp")
            if not TMP_RE.fullmatch(tmp):
                raise ProbeError("container mktemp returned an unvalidated path; refusing to proceed")
            data, port, started = setup_cluster(ex, tmp, state)
            verify_inside(ex + ["psql"], tmp, port, "127.0.0.1")
            host_parent = "/tmp" if Path("/tmp").is_dir() else None
            with tempfile.TemporaryDirectory(prefix="erpx-wsrole-", dir=host_parent) as host_dir:
                relay = Relay(ex, port, host_dir)
                relay.start()
                handshake(relay.path)
                quoted = urllib.parse.quote(host_dir, safe="/-_.")
                fixture = f"postgres://{MIG}@localhost/postgres?host={quoted}"
                try:
                    rc = run_exact(binary, fixture, args)
                finally:
                    relay.stop()
                    relay = None
    except ProbeError as err:
        print(f"error: {err}", file=sys.stderr)
        rc = 1
    finally:
        if relay is not None:
            relay.stop()
        if root is not None and tools is not None:
            try:
                cleanup_native(tools, root, Path(state["data"]) if state["data"] else root / "cluster", state["started"])
            except ProbeError as err:
                print(f"error: cleanup: {err}", file=sys.stderr)
                if rc == 0:
                    rc = 1
            except Exception as err:
                print(f"error: cleanup: {red(str(err))}", file=sys.stderr)
                if rc == 0:
                    rc = 1
        elif tmp is not None and ex is not None:
            try:
                cleanup(ex, tmp, state["data"] or tmp + "/cluster", state["started"])
            except ProbeError as err:
                print(f"error: cleanup: {err}", file=sys.stderr)
                if rc == 0:
                    rc = 1
            except Exception as err:
                print(f"error: cleanup: {red(str(err))}", file=sys.stderr)
                if rc == 0:
                    rc = 1
    return rc


if __name__ == "__main__":
    sys.exit(main())
