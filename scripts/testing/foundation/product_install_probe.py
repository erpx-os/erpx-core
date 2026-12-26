#!/usr/bin/env python3
import argparse
import os
import re
import secrets
import shutil
import signal
import socket
import struct
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
TARGET = "product_install_postgres"
TEST = "product_install_via_probe"
ADMIN = "erpx_probe_admin"
MIG = "erpx_probe_migration"
APP = "erpx_probe_app"
JOBS = "erpx_probe_jobs"
NATIVE_PORT = 55482
PRODUCTS = (
    "apps", "pos", "pms", "finance", "people", "crm", "sales", "supply",
    "assets", "projects", "recruit", "learn", "support", "service",
    "legal", "manufacturing", "customer", "it",
)
BIN_RE = re.compile(r"product_install_postgres(?:-[0-9a-f]+)?")
SERVER_RE = re.compile(r"erpx-server(?:-[0-9a-f]+)?")
URL_RE = re.compile(r"postgres(?:ql)?://[^\s'\"]+")
KV_RE = re.compile(r"(?i)\b(password|passwd|secret|token)\b\s*[:=]\s*\S+")
NATIVE_NAME_RE = re.compile(r"erpx-nt-[A-Za-z0-9]{6,12}")


class ProbeError(Exception):
    pass


class Halt(ProbeError):
    pass


def app_role(product):
    return f"erpx_probe_{product}_app"


def app_roles():
    return [app_role(p) for p in PRODUCTS]


def red(text, limit=800):
    text = URL_RE.sub("<redacted-url>", text or "")
    text = re.sub(
        r"(?i)\b[A-Za-z0-9_]*(?:password|passwd|secret|token)[A-Za-z0-9_]*=[^\s\",']+",
        "<redacted>", text or "",
    )
    text = KV_RE.sub(r"\1=<redacted>", text)
    return text.strip()[-limit:]


def clean_env():
    skip = ("PG", "ERPX_", "DATABASE_", "LD_", "DYLD_")
    env = {k: v for k, v in os.environ.items() if not k.startswith(skip)}
    env.pop("CARGO_TARGET_DIR", None)
    env.pop("DOCKER_HOST", None)
    env.pop("DOCKER_CONTEXT", None)
    if not env.get("LC_ALL") and not env.get("LANG"):
        env["LC_ALL"] = "C.UTF-8"
        env["LANG"] = "C.UTF-8"
    return env


def log_reason(path):
    try:
        size = path.stat().st_size
        with path.open("rb") as fh:
            fh.seek(max(0, size - 16384))
            raw = fh.read(16384)
    except OSError:
        return ""
    text = raw.decode(errors="replace")
    lines = [
        red(line, limit=400)
        for line in text.splitlines()
        if re.search(r"\b(FATAL|PANIC|ERROR|HINT)\b", line)
    ]
    return red(" | ".join(lines) if lines else text, limit=800)


def sig_group(proc, signum):
    if proc.poll() is not None:
        return
    try:
        pgid = os.getpgid(proc.pid)
    except (ProcessLookupError, PermissionError, OSError):
        pgid = None
    if pgid is not None and pgid == proc.pid and pgid != os.getpgrp():
        try:
            os.killpg(pgid, signum)
            return
        except (ProcessLookupError, PermissionError, OSError):
            pass
    try:
        proc.send_signal(signum)
    except (ProcessLookupError, OSError):
        pass


def stop_group(proc):
    if proc.poll() is not None:
        return
    sig_group(proc, signal.SIGTERM)
    try:
        proc.wait(timeout=15)
        return
    except subprocess.TimeoutExpired:
        pass
    sig_group(proc, signal.SIGKILL)
    try:
        proc.wait(timeout=15)
    except subprocess.TimeoutExpired:
        raise ProbeError(
            "child process did not terminate after SIGTERM and SIGKILL to its process group"
        ) from None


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
        sig_group(proc, signal.SIGTERM)
        try:
            stdout, stderr = proc.communicate(timeout=15)
        except subprocess.TimeoutExpired:
            sig_group(proc, signal.SIGKILL)
            try:
                stdout, stderr = proc.communicate(timeout=15)
            except subprocess.TimeoutExpired:
                raise ProbeError(f"{label} timed out after {timeout}s and did not terminate") from None
        raise ProbeError(f"{label} timed out after {timeout}s: {red((stdout or '') + (stderr or ''))}") from None
    except BaseException:
        stop_group(proc)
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
        raise ProbeError("test binary name must be product_install_postgres[-hash]")
    return cand


def check_server_bin(raw):
    dbg = (ROOT / "target" / "debug").resolve()
    path = Path(raw)
    cand = path.resolve() if path.is_absolute() else (Path.cwd() / path).resolve()
    try:
        cand.relative_to(dbg)
    except ValueError:
        raise ProbeError("server binary must be under target/debug in this repo") from None
    if not cand.is_file() or not os.access(cand, os.X_OK):
        raise ProbeError("server binary is not an executable file under target/debug")
    if not SERVER_RE.fullmatch(cand.name):
        raise ProbeError("server binary name must be erpx-server[-hash]")
    return cand


def pg_allowed(bindir):
    if "postgresql@18" in bindir.parts:
        return True
    return bindir in (Path("/usr/lib/postgresql/18/bin"), Path("/usr/pgsql-18/bin"))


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
    if not pg_allowed(bindir):
        raise ProbeError(
            "--postgres-bin must resolve into a fixed Homebrew postgresql@18 "
            "or Linux system PostgreSQL 18 installation"
        )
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


def role_list():
    return ",".join(f"'{r}'" for r in [MIG, APP, JOBS] + app_roles())


def check_native_cluster(psql, root, data):
    sql = (
        "SELECT version() LIKE 'PostgreSQL 18.%';"
        "SELECT current_setting('server_version_num');"
        "SELECT current_setting('data_directory');"
        "SELECT current_setting('config_file');"
        "SELECT current_setting('unix_socket_directories');"
        "SELECT current_setting('listen_addresses');"
        "SELECT current_setting('port');"
        f"SELECT count(*) FROM pg_roles WHERE rolname IN ({role_list()});"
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
    print("product install probe: native PG18 cluster identity verified before role creation", flush=True)


def setup_native(tools, root, state):
    data = root / "cluster"
    state["data"] = str(data)
    env = clean_env()
    print("product install probe: starting disposable cluster on private unix socket", flush=True)
    out([str(tools["initdb"]), "-D", str(data), "--auth-local=trust", "--auth-host=reject",
         "--no-locale", "-E", "UTF8", "-U", ADMIN], 120, "initdb", env=env, cwd=str(root))
    hba = [f"local all {ADMIN} trust", f"local all {MIG} trust"]
    hba += [f"local all {role} trust" for role in app_roles()]
    hba += ["local all all reject", "host all all all reject"]
    (data / "pg_hba.conf").write_text("\n".join(hba) + "\n", encoding="utf-8")
    if (data / "pg_hba.conf").read_text(encoding="utf-8").splitlines() != hba:
        raise ProbeError("pg_hba.conf verification mismatch")
    conf = [
        "listen_addresses = ''",
        f"unix_socket_directories = '{root}'",
        f"port = {NATIVE_PORT}",
        "unix_socket_permissions = 0700",
        "shared_buffers = '16MB'",
        "max_connections = 32",
    ]
    with (data / "postgresql.conf").open("a", encoding="utf-8") as fh:
        fh.write("\n".join(conf) + "\n")
    try:
        res = run([str(tools["pg_ctl"]), "-D", str(data), "-l", str(root / "probe.log"), "-w", "start"],
                  60, "pg_ctl start", env=env)
    except ProbeError as err:
        reason = log_reason(root / "probe.log")
        if reason:
            raise ProbeError(f"{err}; server log: {reason}") from None
        raise
    if res.returncode != 0:
        status = run([str(tools["pg_ctl"]), "-D", str(data), "status"], 30, "pg_ctl status", env=env)
        if status.returncode != 0:
            reason = log_reason(root / "probe.log")
            detail = f"; server log: {reason}" if reason else ""
            raise ProbeError(f"pg_ctl start failed rc={res.returncode}: {red(res.stderr or res.stdout)}{detail}")
    state["started"] = True
    psql = [str(tools["psql"])]
    check_native_cluster(psql, root, data)
    parts = [f"CREATE ROLE {MIG} LOGIN CREATEDB NOINHERIT NOSUPERUSER NOCREATEROLE NOREPLICATION NOBYPASSRLS;"]
    for role in (APP, JOBS):
        parts.append(f"CREATE ROLE {role} NOLOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS;")
    for role in app_roles():
        parts.append(f"CREATE ROLE {role} LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS;")
    for role in app_roles():
        parts.append(f"GRANT {role} TO {MIG} WITH INHERIT FALSE;")
    parts.append(f"GRANT pg_read_all_settings TO {MIG} WITH INHERIT TRUE;")
    out(psql + ["-h", str(root), "-p", str(NATIVE_PORT), "-U", ADMIN, "-d", "postgres",
                "-XqAt", "-v", "ON_ERROR_STOP=1"], 60, "role bootstrap", inp=" ".join(parts), env=env)
    return data, NATIVE_PORT


def verify_inside(psql, root):
    apps = ",".join(f"'{r}'" for r in app_roles())
    sql = (
        "SELECT version() LIKE 'PostgreSQL 18.%';"
        "SELECT current_setting('server_version_num');"
        "SELECT current_setting('unix_socket_directories');"
        "SELECT current_setting('listen_addresses');"
        "SELECT current_setting('port');"
        "SELECT rolname||'|'||(CASE WHEN rolcanlogin THEN 't' ELSE 'f' END)"
        "||'|'||(CASE WHEN rolsuper THEN 't' ELSE 'f' END)"
        "||'|'||(CASE WHEN rolcreaterole THEN 't' ELSE 'f' END)"
        "||'|'||(CASE WHEN rolcreatedb THEN 't' ELSE 'f' END)"
        "||'|'||(CASE WHEN rolreplication THEN 't' ELSE 'f' END)"
        "||'|'||(CASE WHEN rolbypassrls THEN 't' ELSE 'f' END) "
        f"FROM pg_roles WHERE rolname IN ({role_list()}) ORDER BY rolname;"
        "SELECT count(*) FROM pg_auth_members m "
        "JOIN pg_roles r ON r.oid=m.roleid JOIN pg_roles u ON u.oid=m.member "
        f"WHERE u.rolname='{MIG}' AND r.rolname IN ({apps});"
        "SELECT count(*) FROM pg_roles WHERE left(rolname, 11) = 'erpx_probe_';"
        "SELECT count(*) FROM pg_database WHERE NOT datistemplate;"
        "SELECT count(*) FROM pg_auth_members m "
        "JOIN pg_roles r ON r.oid=m.roleid JOIN pg_roles u ON u.oid=m.member "
        f"WHERE u.rolname='{MIG}' AND r.rolname='pg_read_all_settings';"
        "SELECT count(*) FROM pg_auth_members m "
        "JOIN pg_roles r ON r.oid=m.roleid JOIN pg_roles u ON u.oid=m.member "
        f"WHERE u.rolname='{MIG}' AND r.rolname='pg_read_all_settings' AND m.inherit_option;"
        "SELECT count(*) FROM pg_auth_members m "
        "JOIN pg_roles r ON r.oid=m.roleid JOIN pg_roles u ON u.oid=m.member "
        f"WHERE r.rolname='pg_read_all_settings' AND u.rolname IN ({apps});"
        "SELECT count(*) FROM pg_auth_members m "
        "JOIN pg_roles r ON r.oid=m.roleid JOIN pg_roles u ON u.oid=m.member "
        f"WHERE u.rolname='{MIG}' AND r.rolname IN ({apps}) AND m.inherit_option;"
    )
    got = out(psql + ["-h", str(root), "-p", str(NATIVE_PORT), "-U", ADMIN, "-d", "postgres",
                      "-XqAt", "-v", "ON_ERROR_STOP=1"], 60, "inside verification",
              inp=sql, env=clean_env())
    lines = got.splitlines()
    rows = []
    for name in sorted([MIG, APP, JOBS] + app_roles()):
        if name == MIG:
            rows.append(f"{name}|t|f|f|t|f|f")
        elif name in (APP, JOBS):
            rows.append(f"{name}|f|f|f|f|f|f")
        else:
            rows.append(f"{name}|t|f|f|f|f|f")
    tail = [str(len(PRODUCTS)), str(len(PRODUCTS) + 4), "1", "1", "1", "0", "0"]
    try:
        num = int(lines[1]) if len(lines) > 1 else -1
    except ValueError:
        num = -1
    if (
        len(lines) != 5 + len(rows) + len(tail)
        or lines[0] != "t"
        or not 180000 <= num < 190000
        or lines[2] != str(root)
        or lines[3] != ""
        or lines[4] != str(NATIVE_PORT)
        or lines[5:5 + len(rows)] != rows
        or lines[5 + len(rows):] != tail
    ):
        raise ProbeError("disposable cluster isolation verification mismatch")
    mig_dirs = out(psql + ["-h", str(root), "-p", str(NATIVE_PORT), "-U", MIG, "-d", "postgres", "-XqAt", "-v", "ON_ERROR_STOP=1"], 60, "migration unix_socket_directories check", inp="SELECT current_setting('unix_socket_directories');", env=clean_env())
    if mig_dirs != str(root):
        raise ProbeError("migration role unix_socket_directories inspection mismatch")
    print(f"product install probe: isolated cluster verified (PG18, unix socket only, {len(rows)} roles)", flush=True)


def read_exact(sock, n):
    buf = b""
    while len(buf) < n:
        part = sock.recv(n - len(buf))
        if not part:
            raise ProbeError("socket connection closed during handshake")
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
                raise ProbeError("socket handshake returned invalid message size")
            payload = read_exact(sock, size - 4)
            if kind == "R":
                code = struct.unpack("!I", payload[:4])[0] if len(payload) >= 4 else -1
                if code != 0:
                    raise ProbeError("socket handshake requires non-trust authentication")
            elif kind == "S":
                bits = payload.rstrip(b"\0").split(b"\0")
                if len(bits) >= 2:
                    params[bits[0].decode(errors="replace")] = bits[1].decode(errors="replace")
            elif kind == "E":
                raise ProbeError(f"socket handshake rejected: {red(payload.decode(errors='replace'))}")
            elif kind == "Z":
                break
            elif kind in ("K", "N"):
                continue
            else:
                raise ProbeError("socket handshake returned unexpected message")
        ver = params.get("server_version", "")
        if not ver.startswith("18."):
            raise ProbeError("socket handshake did not reach a PostgreSQL 18 server")
        try:
            sock.sendall(b"X" + struct.pack("!I", 4))
        except OSError:
            pass
    except socket.timeout:
        raise ProbeError("socket handshake timed out") from None
    except OSError as err:
        raise ProbeError(f"socket handshake failed: {err.strerror or err}") from None
    finally:
        sock.close()
    print("product install probe: migration socket handshake verified", flush=True)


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
    sock = root / f".s.PGSQL.{NATIVE_PORT}"
    if started:
        res = run([str(tools["pg_ctl"]), "-D", str(data), "-m", "fast", "-w", "stop"],
                  60, "pg_ctl stop", env=env)
        if res.returncode != 0:
            raise ProbeError(f"pg_ctl stop failed rc={res.returncode}: {red(res.stderr)}")
        status = run([str(tools["pg_ctl"]), "-D", str(data), "status"], 30, "pg_ctl status", env=env)
        if status.returncode == 0 or pid.exists() or sock.exists():
            raise ProbeError("disposable cluster stop unconfirmed; directory left in place")
    elif pid.exists() or sock.exists():
        raise ProbeError("pid file present but cluster not started by this probe; directory left in place")
    shutil.rmtree(root)
    if root.exists():
        raise ProbeError("native directory cleanup unconfirmed")
    print("product install probe: disposable cluster removed", flush=True)


def run_exact(binary, server, root, selected, timeout):
    env = clean_env()
    env["ERPX_PRODUCT_PROBE_INNER"] = TEST
    env["ERPX_SERVER_BIN"] = str(server)
    env["ERPX_PRODUCT_PROBE_SOCKET"] = str(root)
    env["ERPX_PRODUCT_PROBE_PORT"] = str(NATIVE_PORT)
    env["ERPX_PRODUCT_PROBE_PRODUCTS"] = ",".join(selected)
    print(f"product install probe: running only {TEST} for {len(selected)} product(s)", flush=True)
    try:
        res = run([str(binary), "--exact", TEST],
                  timeout, "test binary", env=env, cwd=str(ROOT))
    except ProbeError as err:
        print(f"error: {err}", file=sys.stderr)
        return 124
    shown = red((res.stdout or "") + (res.stderr or ""), limit=20000)
    if shown:
        print(shown, flush=True)
    if res.returncode != 0:
        return res.returncode if 0 < res.returncode < 256 else 1
    if re.search(rf"(?m)^test {re.escape(TEST)} \.\.\. ok$", res.stdout or "") and "1 passed; 0 failed" in (res.stdout or ""):
        print("product install probe: PASS", flush=True)
        return 0
    print("error: named test did not run exactly once (zero or mismatched tests)", file=sys.stderr)
    return 1


def parse_args(argv=None):
    parser = argparse.ArgumentParser(
        description=(
            "Opt-in product install probe: start a disposable native "
            "PostgreSQL 18 cluster on port 55482 of a private Unix "
            "socket only (TCP disabled) in a short owner-only socket "
            "directory directly under /tmp, create erpx_probe_migration, "
            "the NOLOGIN nonprivileged erpx_probe_app and erpx_probe_jobs "
            "baseline roles migrations derive from it (no pg_hba line or "
            "membership grant), plus one nonprivileged LOGIN "
            "erpx_probe_<product>_app role for each of the 18 canonical "
            "products inside that cluster only, grant pg_read_all_settings "
            "with INHERIT to the migration role only inside that disposable "
            "cluster so it can inspect unix_socket_directories (app roles "
            "receive no such grant), allow each LOGIN generated role only "
            "through its own per-role local Unix-socket pg_hba rule (no "
            "broad trust, "
            "all other local and host connections rejected), verify "
            "cluster identity, roles, grants and socket handshake, then "
            "run only the precompiled product_install_postgres test "
            "product_install_via_probe with ERPX_SERVER_BIN, "
            "ERPX_PRODUCT_PROBE_INNER, ERPX_PRODUCT_PROBE_SOCKET, "
            "ERPX_PRODUCT_PROBE_PORT and "
            "ERPX_PRODUCT_PROBE_PRODUCTS set. This probe never compiles, "
            "never connects to a shared cluster, creates no database, "
            "and stops and removes its disposable cluster afterwards. "
            "Database creation, migrations, the signed fixture and all "
            "assertions belong to the Rust test."
        ),
        epilog=(
            "example: product_install_probe.py "
            "--postgres-bin /opt/homebrew/opt/postgresql@18/bin "
            "--test-binary target/debug/deps/product_install_postgres-<hash> "
            "--server-bin target/debug/erpx-server "
            "(--products finance,crm restricts the Rust test to a subset; "
            "default is all 18 canonical products). Inherited "
            "ERPX_PRODUCT_PROBE_INNER, ERPX_PRODUCT_PROBE_SOCKET or "
            "ERPX_PRODUCT_PROBE_PORT is refused so the test can only "
            "reach this probe-generated "
            "disposable cluster. Exit status propagates the test binary "
            "status; zero matched tests is a failure."
        ),
    )
    parser.add_argument(
        "--postgres-bin",
        required=True,
        help="absolute path to a fixed Homebrew postgresql@18 or Linux system PostgreSQL 18 bin directory (for example /usr/lib/postgresql/18/bin or /usr/pgsql-18/bin), installation prefix, or postgres binary",
    )
    parser.add_argument(
        "--test-binary",
        required=True,
        help="precompiled test binary restricted to target/debug/deps/product_install_postgres[-hash]; this probe never compiles",
    )
    parser.add_argument(
        "--server-bin", required=True,
        help="prebuilt erpx-server binary restricted to target/debug/erpx-server[-hash] in this repo, passed to the Rust test as ERPX_SERVER_BIN",
    )
    parser.add_argument(
        "--products",
        help="comma-separated subset of the 18 canonical products passed as ERPX_PRODUCT_PROBE_PRODUCTS (default all 18)",
    )
    parser.add_argument(
        "--timeout", type=int, default=1800,
        help="test binary timeout in seconds (default 1800)",
    )
    args = parser.parse_args(argv)
    if not 1 <= args.timeout <= 3600:
        parser.error("--timeout must be between 1 and 3600")
    raw = args.products
    if raw is None or raw == "":
        selected = list(PRODUCTS)
    else:
        tokens = [t.strip() for t in raw.split(",")]
        if any(not t for t in tokens):
            parser.error("--products must not contain empty entries")
        unknown = [t for t in tokens if t not in PRODUCTS]
        if unknown:
            parser.error(f"--products contains unknown canonical products: {','.join(unknown)}")
        if len(set(tokens)) != len(tokens):
            parser.error("--products must not contain duplicates")
        chosen = set(tokens)
        selected = [p for p in PRODUCTS if p in chosen]
    args.selected = selected
    return args


def main(argv=None):
    args = parse_args(argv)
    if any(name in os.environ for name in ("ERPX_PRODUCT_PROBE_INNER", "ERPX_PRODUCT_PROBE_SOCKET", "ERPX_PRODUCT_PROBE_PORT", "ERPX_PRODUCT_PROBE_PRODUCTS", "ERPX_SERVER_BIN")):
        print("error: inherited ERPX_PRODUCT_PROBE_INNER, ERPX_PRODUCT_PROBE_SOCKET, ERPX_PRODUCT_PROBE_PORT, ERPX_PRODUCT_PROBE_PRODUCTS or ERPX_SERVER_BIN refused; this probe generates its own disposable cluster socket", file=sys.stderr)
        return 1
    if not (ROOT / "Cargo.toml").is_file():
        print("error: workspace Cargo.toml not found from script location", file=sys.stderr)
        return 1

    def halt(signum, frame):
        raise Halt(f"terminated by signal {signum}")

    for signum in (signal.SIGTERM, signal.SIGINT, signal.SIGHUP):
        signal.signal(signum, halt)
    root = None
    tools = None
    state = {"started": False, "data": None}
    rc = 1
    try:
        tools = pg_tools(args.postgres_bin)
        binary = check_binary(Path(args.test_binary))
        server = check_server_bin(args.server_bin)
        root = native_root()
        print("product install probe: creating disposable cluster on private unix socket", flush=True)
        data, port = setup_native(tools, root, state)
        verify_inside([str(tools["psql"])], root)
        handshake(str(root / f".s.PGSQL.{port}"))
        rc = run_exact(binary, server, root, args.selected, args.timeout)
    except ProbeError as err:
        print(f"error: {err}", file=sys.stderr)
        rc = 1
    finally:
        for signum in (signal.SIGTERM, signal.SIGINT, signal.SIGHUP):
            signal.signal(signum, signal.SIG_IGN)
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
    return rc


if __name__ == "__main__":
    sys.exit(main())
