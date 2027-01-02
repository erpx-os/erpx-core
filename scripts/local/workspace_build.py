#!/usr/bin/env python3
import fcntl
import hashlib
import importlib.util
import json
import os
import re
import shlex
import shutil
import signal
import stat
import subprocess
import sys
import time
import zlib
from datetime import datetime, timezone
from pathlib import Path

USAGE = """usage: workspace_build.py -- <command> [args...]
       workspace_build.py --fresh-benchmark -- <cargo check|build|clippy ...>
       workspace_build.py --batch '<JSON list of argv vectors>'
       workspace_build.py --batch - < batch.json
       workspace_build.py --batch --markers '<JSON list of argv vectors>'
       workspace_build.py --cache <report|prune|next-prune> [args...]
human/CI (no worker marker): run without lease env, e.g. python3 scripts/local/workspace_build.py -- cargo check --locked -p <package>
coordination worker: export ERPX_VERIFICATION_LEASE=<task>:<fencing_token> (ERPX_WORKER_ID=<task> when set) ERPX_BUILD_PURPOSE=<assignment workflow> ERPX_BUILD_ACCEPTANCE=<acceptance> before the same command; the active assignment must carry a cargo resource lease, worker_id == task_id, base_sha == workspace HEAD, and a non-empty purpose/workflow plus acceptance
lead prompt worker: the lead launches the worker with --prompt-file <coordination-dir>[/<batch>]/<task>.prompt (default <workspace>/.scratch/dev/coordination/drain23/<task>.prompt; private 0600 file whose final JSON has worker_id == task_id == file stem, base_sha == workspace HEAD, and a cargo resource lease); then export ERPX_WORKER_ID=<task> ERPX_BUILD_PURPOSE=<assignment workflow> ERPX_BUILD_ACCEPTANCE=<acceptance>
prompt ancestry is same-uid process argv (ps/proc) and is forgeable by a same-uid parent process; without ps/proc prompt grants are unavailable and coordination leases remain the fallback
inline JSON, lease files, and PID leases are not accepted; cache prune/next-prune require the same verified lease whenever a worker marker is present"""
BATCH_START = "ERPX_WORKSPACE_BUILD_BATCH_START:"
BATCH_END = "ERPX_WORKSPACE_BUILD_BATCH_END:"
TARGET_VARS = ("CARGO_TARGET_DIR", "CARGO_BUILD_TARGET_DIR")
BUILD_SUBCOMMANDS = ("check", "test", "build", "clippy")
DEDUP_SUBCOMMANDS = ("check", "build", "clippy")
GIB = 1024 ** 3
RUSTFLAGS_ENV = ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "CARGO_BUILD_RUSTFLAGS", "RUSTDOCFLAGS", "CARGO_BUILD_RUSTDOCFLAGS")
COMP_ENV_PREFIX = ("CARGO_", "RUSTFLAGS", "RUSTC", "RUSTDOCFLAGS", "RUSTUP_", "SCCACHE_")
COMP_ENV_EXACT = {"PATH", "CC", "CXX", "AR", "LD", "RANLIB", "STRIP"}
PINNED_BASE_SHA = "7cdd0ddd62a78ecc735883261bf293d5220f61ce"
SHARED_SCCACHE_DIR = Path("/Volumes/NVME/erpx/target/sccache")
BUILD_LANE_JOBS = {"writer": 7, "verify": 5, "ui": 4, "test": 4}
TASK_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$")
MAX_BATCH_COMMANDS = 512
MAX_BATCH_ARGV = 512


def fail(msg):
    print(f"workspace_build: {msg}", file=sys.stderr, flush=True)
    raise SystemExit(2)


def root():
    here = Path(__file__).resolve()
    for parent in here.parents:
        if (parent / "Cargo.toml").is_file() and (parent / ".cargo" / "config.toml").is_file():
            return parent
    fail("cannot resolve workspace root")


def inside(path, base):
    return path == base or base in path.parents


def resolve(raw, cwd):
    p = Path(raw).expanduser()
    if not p.is_absolute():
        p = cwd / p
    return p.resolve()


def validated(raw, cwd, target_root, name):
    path = resolve(raw, cwd)
    if inside(path, target_root):
        return path
    shared = SHARED_SCCACHE_DIR.resolve()
    if name == "SCCACHE_DIR" and path == shared:
        return path
    if name == "SCCACHE_SERVER_UDS" and inside(path, shared):
        return path
    fail(f"{name} escapes workspace target: {raw}")


WRAPPER_KEYS = ("RUSTC_WORKSPACE_WRAPPER", "RUSTC_WRAPPER", "CARGO_BUILD_RUSTC_WRAPPER")


def is_sccache(value):
    parts = value.split()
    return bool(parts) and Path(parts[0]).name == "sccache"


def config_wrapper(ws):
    try:
        text = (ws / ".cargo" / "config.toml").read_text()
    except OSError:
        return None
    for line in text.splitlines():
        s = line.strip()
        if s.startswith("#"):
            continue
        m = re.match(r'rustc-wrapper\s*=\s*"([^"]*)"', s) or re.match(r"rustc-wrapper\s*=\s*'([^']*)'", s) or re.match(r"rustc-wrapper\s*=\s*(\S+)", s)
        if m:
            return m.group(1)
    return None


def needs_sccache(argv, env, ws):
    base = Path(argv[0]).name if argv else ""
    if base == "sccache":
        return True
    for key in WRAPPER_KEYS:
        if key in env:
            return is_sccache(env[key])
    if base in ("cargo", "rustc", "dx", "dioxus"):
        cfg = config_wrapper(ws)
        return bool(cfg and is_sccache(cfg))
    return False


def tail(*texts):
    joined = " ".join(t.strip() for t in texts if t and t.strip())
    return joined[-300:] if joined else "(no stderr)"


def cache_location(stdout):
    for line in stdout.splitlines():
        if line.lower().startswith("cache location"):
            v = line.split(":", 1)[-1].strip() if ":" in line else line[len("cache location"):].strip()
            if v.lower().startswith("local disk:"):
                v = v[len("local disk:"):].strip()
            if v.startswith('"'):
                out = []
                i = 1
                while i < len(v):
                    if v[i] == "\\" and i + 1 < len(v):
                        out.append(v[i + 1])
                        i += 2
                    elif v[i] == '"':
                        break
                    else:
                        out.append(v[i])
                        i += 1
                return "".join(out)
            if len(v) >= 2 and v[0] == "'" and v[-1] == "'":
                return v[1:-1]
            return v or None
    return None


def ensure_sccache(env, sccache_dir):
    exe = shutil.which("sccache", path=env.get("PATH"))
    if not exe:
        fail("sccache not found in PATH; required by rustc wrapper")
    sccache_dir.mkdir(parents=True, exist_ok=True)
    if sccache_dir.resolve() != resolve(str(sccache_dir), Path.cwd()):
        fail("sccache dir changed after creation")
    want = sccache_dir.resolve()
    run_env_base = dict(env)
    run_env_base.pop("SCCACHE_START_SERVER", None)

    def run_sccache(args, run_env):
        try:
            return subprocess.run([exe, *args], env=run_env, timeout=15, capture_output=True, text=True)
        except (OSError, subprocess.TimeoutExpired) as e:
            fail(f"sccache {args[0]} failed: {e}; {tail(str(e))}")

    def verified():
        run = run_sccache(["--show-stats"], run_env_base)
        if run.returncode != 0:
            return None, run
        actual = cache_location(run.stdout)
        if actual and resolve(actual, Path.cwd()) == want:
            return True, run
        if actual:
            fail(f"sccache cache location mismatch: {actual!r} != {want}; {tail(run.stderr, run.stdout)}")
        return None, run

    ok, first = verified()
    if ok:
        print("workspace_build: sccache server verified", file=sys.stderr, flush=True)
        return
    started = run_sccache(["--start-server"], run_env_base)
    ok, second = verified()
    if ok:
        print("workspace_build: sccache server verified", file=sys.stderr, flush=True)
        return
    fail(f"sccache server not verified for {want}: show-stats rc={second.returncode} {tail(second.stderr, second.stdout)}; --start-server rc={started.returncode} {tail(started.stderr, started.stdout)}")


def parse_batch(text):
    try:
        data = json.loads(text)
    except (TypeError, ValueError):
        fail("invalid --batch JSON")
    if not isinstance(data, list) or not data:
        fail("--batch requires a non-empty JSON list of argv vectors")
    if len(data) > MAX_BATCH_COMMANDS:
        fail(f"--batch exceeds {MAX_BATCH_COMMANDS} commands")
    subs = "|".join(BUILD_SUBCOMMANDS)
    for n, cmd in enumerate(data):
        if not isinstance(cmd, list) or not cmd:
            fail(f"--batch[{n}] must be a non-empty argv list")
        if len(cmd) > MAX_BATCH_ARGV:
            fail(f"--batch[{n}] exceeds {MAX_BATCH_ARGV} arguments")
        for tok in cmd:
            if not isinstance(tok, str) or not tok or "\x00" in tok:
                fail(f"--batch[{n}] argv tokens must be non-empty strings")
        if Path(cmd[0]).name != "cargo":
            fail(f"--batch[{n}] must invoke cargo")
        if len(cmd) < 2 or cmd[1] not in BUILD_SUBCOMMANDS:
            fail(f"--batch[{n}] subcommand must be cargo {subs}")
        locked = False
        for i, tok in enumerate(cmd):
            if tok == "--":
                break
            if tok in ("--locked", "--frozen"):
                locked = True
            if tok == "--target-dir" and (i + 1 >= len(cmd) or cmd[i + 1] == "--"):
                fail(f"--batch[{n}] --target-dir requires a value")
            if tok.startswith("--target-dir=") and not tok.split("=", 1)[1]:
                fail(f"--batch[{n}] --target-dir requires a value")
        if not locked:
            fail(f"--batch[{n}] requires --locked or --frozen before --")
    return [list(cmd) for cmd in data]


def dedup(cmds):
    out = []
    for cmd in cmds:
        if out and cmd[1] in DEDUP_SUBCOMMANDS and out[-1] == cmd:
            continue
        out.append(cmd)
    return out


storage_budget = None
UNSAFE_CACHE_TOKENS = ("--target-dir", "--sccache-dir", "--cache-dir", "--root", "--workspace")


def load_storage():
    mod = globals().get("storage_budget")
    if mod is not None:
        return mod
    path = Path(__file__).resolve().parent / "storage_budget.py"
    if path.is_file():
        try:
            st = os.lstat(path)
        except OSError:
            return None
        if stat.S_ISLNK(st.st_mode) or not stat.S_ISREG(st.st_mode) or st.st_size > 1048576 or (hasattr(os, "geteuid") and st.st_uid != os.geteuid()):
            return None
        spec = importlib.util.spec_from_file_location("erpx_storage_budget", path)
        if spec is None or spec.loader is None:
            return None
        mod = importlib.util.module_from_spec(spec)
        sys.modules["erpx_storage_budget"] = mod
        try:
            spec.loader.exec_module(mod)
        except Exception:
            sys.modules.pop("erpx_storage_budget", None)
            return None
    else:
        mod = sys.modules.get("storage_budget") or sys.modules.get("erpx_storage_budget")
        if mod is None:
            try:
                mod = importlib.import_module("storage_budget")
            except ImportError:
                return None
    globals()["storage_budget"] = mod
    return mod


def run_cache(rest):
    if not rest or any(not tok or "\x00" in tok for tok in rest):
        print(USAGE, file=sys.stderr)
        return 2
    for tok in rest:
        if tok.split("=", 1)[0] in UNSAFE_CACHE_TOKENS:
            fail(f"unsafe cache option: {tok}")
    mod = load_storage()
    fn = getattr(mod, "main", None) if mod is not None else None
    if fn is None:
        fail("storage_budget.py is unavailable; cache operations require it")
    ws = root()
    if rest[0] in ("prune", "next-prune"):
        try:
            check_lease(ws, dict(os.environ))
        except RuntimeError as e:
            fail(str(e))
    target_root = (ws / "target").resolve()
    target_root.mkdir(parents=True, exist_ok=True)
    fd = os.open(target_root / ".workspace-build.lock", os.O_CREAT | os.O_RDWR, 0o600)
    start = time.monotonic()
    saved = {k: os.environ.get(k) for k in ("ERPX_CACHE_LOCK_FD", "SCCACHE_DIR", "SCCACHE_CACHE_SIZE")}
    try:
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except OSError:
            print("workspace_build: queued waiting for build lock", file=sys.stderr, flush=True)
            fcntl.flock(fd, fcntl.LOCK_EX)
            print(f"workspace_build: acquired build lock after {time.monotonic() - start:.1f}s", file=sys.stderr, flush=True)
        target_root = (ws / "target").resolve()
        if rest[0] in ("prune", "next-prune"):
            try:
                check_lease(ws, dict(os.environ))
            except RuntimeError as e:
                fail(str(e))
        os.environ["ERPX_CACHE_LOCK_FD"] = str(fd)
        os.environ["SCCACHE_DIR"] = str((target_root / "sccache").resolve())
        if not os.environ.get("SCCACHE_CACHE_SIZE"):
            os.environ["SCCACHE_CACHE_SIZE"] = "120G"
        try:
            rc = fn(list(rest))
        finally:
            for key, value in saved.items():
                if value is None:
                    os.environ.pop(key, None)
                else:
                    os.environ[key] = value
        if rc is None:
            return 0
        try:
            return int(rc)
        except (TypeError, ValueError):
            fail("storage_budget main returned invalid status")
    except RuntimeError as e:
        fail(str(e))
    finally:
        os.close(fd)


def deny(msg):
    raise RuntimeError(msg)


def real_workspace(ws):
    return (ws / "Cargo.lock").is_file() or (ws / ".git").exists() or (Path(__file__).resolve().parent / "storage_budget.py").is_file()


def pinned_channel(ws):
    for rel in ("rust-toolchain.toml", "rust-toolchain"):
        path = ws / rel
        try:
            st = os.lstat(path)
        except OSError:
            continue
        if not stat.S_ISREG(st.st_mode) or st.st_size > 65536:
            continue
        try:
            text = path.read_text(encoding="utf-8")
        except OSError:
            continue
        if rel.endswith(".toml"):
            m = re.search(r'^\s*channel\s*=\s*"([^"]+)"', text, re.MULTILINE)
            if m:
                return m.group(1)
        elif text.strip():
            return text.strip().splitlines()[0].strip()
    return None


def check_env(env, ws):
    marker = env.get("ERPX_CI_CARGO_PROFILE") or None
    if marker is not None and marker != "compact-v1":
        deny("unknown ERPX_CI_CARGO_PROFILE; only compact-v1 is supported")
    if marker == "compact-v1":
        for key in ("CARGO_INCREMENTAL", "CARGO_PROFILE_DEV_DEBUG", "CARGO_PROFILE_TEST_DEBUG"):
            if env.get(key) not in (None, "", "0"):
                deny(f"{key} must be 0 with ERPX_CI_CARGO_PROFILE=compact-v1; unset it or set it to 0")
        for key in ("CARGO_PROFILE_DEV_INCREMENTAL", "CARGO_PROFILE_TEST_INCREMENTAL"):
            if (env.get(key) or "").lower() not in ("", "0", "false"):
                deny(f"{key} must be false with ERPX_CI_CARGO_PROFILE=compact-v1; unset it or set it to false")
        ssize_c = env.get("SCCACHE_CACHE_SIZE")
        if ssize_c:
            m_c = re.fullmatch(r"(\d+(?:\.\d+)?)\s*([KMGT])?B?", ssize_c.strip(), re.IGNORECASE)
            if not m_c:
                deny("SCCACHE_CACHE_SIZE has an invalid value")
            val_c = float(m_c.group(1))
            unit_c = (m_c.group(2) or "").upper()
            gib_c = val_c / 1048576 if unit_c == "K" else val_c / 1024 if unit_c == "M" else val_c * 1024 if unit_c == "T" else val_c if unit_c == "G" else val_c / GIB
            if gib_c <= 0 or gib_c > 120:
                deny("SCCACHE_CACHE_SIZE must be parseable and no larger than 120G with ERPX_CI_CARGO_PROFILE=compact-v1")
    inc = env.get("CARGO_INCREMENTAL")
    if inc and inc.lower() in ("1", "true"):
        deny("CARGO_INCREMENTAL=1 is not permitted through the central queue; unset it or set it to 0")
    if inc and inc.lower() not in ("0", "false"):
        deny("CARGO_INCREMENTAL must be 0")
    for key, value in list(env.items()):
        m = re.fullmatch(r"CARGO_PROFILE_[A-Z0-9]+_(DEBUG|INCREMENTAL)", key)
        if not m:
            continue
        if m.group(1) == "INCREMENTAL":
            if not value:
                env.pop(key, None)
                continue
            if value.lower() in ("1", "true"):
                deny(f"{key}=1 is not permitted through the central queue; unset it or set it to false")
            if value.lower() not in ("0", "false"):
                deny(f"{key} has an invalid value")
            env[key] = "false"
        elif value and value.lower() not in ("0", "1", "2", "true", "false"):
            deny(f"{key} has an invalid value")
    jobs = env.get("CARGO_BUILD_JOBS")
    if jobs and (not jobs.isdigit() or not 1 <= int(jobs) <= 1024):
        deny("CARGO_BUILD_JOBS requires a positive integer no larger than 1024")
    lane = env.get("ERPX_BUILD_LANE") or None
    if lane is not None:
        if lane not in BUILD_LANE_JOBS:
            deny("ERPX_BUILD_LANE must be one of writer, verify, ui, test")
        if jobs:
            if int(jobs) > BUILD_LANE_JOBS[lane]:
                deny(f"CARGO_BUILD_JOBS exceeds the {lane} lane budget of {BUILD_LANE_JOBS[lane]}")
        else:
            env["CARGO_BUILD_JOBS"] = str(BUILD_LANE_JOBS[lane])
    triple = env.get("CARGO_BUILD_TARGET")
    if triple and not re.fullmatch(r"[A-Za-z0-9_]+(?:-[A-Za-z0-9_.]+)+", triple):
        deny("CARGO_BUILD_TARGET requires a target triple")
    ssize = env.get("SCCACHE_CACHE_SIZE")
    if ssize:
        m = re.fullmatch(r"(\d+(?:\.\d+)?)\s*([KMGT])?B?", ssize.strip(), re.IGNORECASE)
        if not m:
            deny("SCCACHE_CACHE_SIZE has an invalid value")
        val = float(m.group(1))
        unit = (m.group(2) or "").upper()
        gib = val / 1048576 if unit == "K" else val / 1024 if unit == "M" else val * 1024 if unit == "T" else val if unit == "G" else val / GIB
        if gib <= 0 or gib > 120:
            deny("SCCACHE_CACHE_SIZE must be positive and no larger than 120G")
    pinned = pinned_channel(ws)
    if pinned and env.get("RUSTUP_TOOLCHAIN") and env["RUSTUP_TOOLCHAIN"] != pinned:
        deny("RUSTUP_TOOLCHAIN override differs from the pinned toolchain; unset it to use rust-toolchain.toml")
    for key in RUSTFLAGS_ENV:
        value = env.get(key)
        if not value:
            continue
        toks = [t for t in re.split(r"[\s\x1f]+", value) if t]
        for idx, tok in enumerate(toks):
            if tok == "-Z" or (tok.startswith("-Z") and len(tok) > 2):
                deny(f"{key} unstable -Z overrides are not permitted through the central queue")
            if tok == "--config" or tok.startswith("--config="):
                deny(f"{key} --config overrides are not permitted through the central queue")
            if "incremental" in tok and ("-C" in tok or tok.startswith("--codegen") or (idx > 0 and toks[idx - 1] in ("-C", "--codegen") and tok.startswith("incremental"))):
                deny(f"{key} incremental codegen overrides are not permitted; the central profile disables incremental builds")
            if marker == "compact-v1" and ("debuginfo=" in tok or tok == "-g" or (tok in ("-C", "--codegen") and idx + 1 < len(toks) and toks[idx + 1].startswith("debuginfo="))):
                deny(f"{key} debuginfo overrides conflict with compact-v1 debug=0")
    if marker == "compact-v1":
        for key in ("CARGO_INCREMENTAL", "CARGO_PROFILE_DEV_DEBUG", "CARGO_PROFILE_TEST_DEBUG"):
            env[key] = "0"
    if marker == "compact-v1" or not env.get("SCCACHE_CACHE_SIZE"):
        env["SCCACHE_CACHE_SIZE"] = "120G"


def check_disk(ws, cmds):
    if not any(Path(c[0]).name in ("cargo", "dx", "dioxus", "sccache") for c in cmds):
        return None
    try:
        free = shutil.disk_usage(ws).free
    except OSError:
        deny("cannot read free disk space through the central queue; check the workspace path and retry")
    if free < 40 * GIB:
        deny("less than 40 GiB free disk (emergency floor); prune caches through --cache prune under the central queue lock, then retry")
    if free < 80 * GIB:
        print(f"workspace_build: warning: free disk {free / GIB:.1f} GiB is below the 80 GiB critical floor", file=sys.stderr, flush=True)
    return free


def coord_dir(ws, env=None):
    env = os.environ if env is None else env
    raw = env.get("ERPX_COORDINATION_DIR")
    state_dir = Path(raw).expanduser() if raw and raw.strip() else ws / ".scratch" / "dev" / "coordination"
    if not state_dir.is_absolute():
        state_dir = (Path.cwd() / state_dir).resolve()
    return state_dir


def _capture(argv):
    if not hasattr(os, "fork") or not hasattr(os, "pipe"):
        return ""
    try:
        read_fd, write_fd = os.pipe()
        pid = os.fork()
    except OSError:
        return ""
    if pid == 0:
        try:
            os.close(read_fd)
            os.dup2(write_fd, 1)
            devnull = os.open(os.devnull, os.O_WRONLY)
            os.dup2(devnull, 2)
            os.execvp(argv[0], argv)
        except Exception:
            os._exit(127)
        os._exit(127)
    os.close(write_fd)
    chunks = []
    try:
        while True:
            chunk = os.read(read_fd, 65536)
            if not chunk:
                break
            chunks.append(chunk)
    except OSError:
        pass
    try:
        os.close(read_fd)
    except OSError:
        pass
    try:
        os.waitpid(pid, 0)
    except OSError:
        pass
    return b"".join(chunks).decode("utf-8", "replace")


def pinned_base(ws):
    if (ws / ".git").exists():
        value = _capture(["git", "-C", str(ws), "rev-parse", "HEAD"]).strip()
        if re.fullmatch(r"[0-9a-fA-F]{40}", value):
            return value
    return PINNED_BASE_SHA


def _expired(*records):
    for rec in records:
        if not isinstance(rec, dict):
            continue
        for key in ("expires_at", "expiry", "deadline", "heartbeat_expires_at"):
            value = rec.get(key)
            if value is None:
                continue
            try:
                if isinstance(value, (int, float)) and not isinstance(value, bool):
                    return time.time() > float(value)
                text = str(value).strip()
                if re.fullmatch(r"\d+(?:\.\d+)?", text):
                    return time.time() > float(text)
                when = datetime.fromisoformat(text.replace("Z", "+00:00"))
                if when.tzinfo is None:
                    when = when.replace(tzinfo=timezone.utc)
                return when.timestamp() < time.time()
            except (ValueError, OverflowError, OSError):
                return True
    return False


def coord_record(ws, task, token, holder, resource, env=None):
    state_dir = coord_dir(ws, env)
    try:
        lead = json.loads((state_dir / "lead.json").read_text(encoding="utf-8"))
        direct = state_dir / "assignments" / (task + ".json")
        if direct.is_file():
            path = direct
        else:
            matches = [p for p in sorted((state_dir / "assignments").glob("*.json")) if p.stem.casefold() == task.casefold()]
            if not matches:
                return None
            path = matches[0]
        rec = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return None
    if not isinstance(lead, dict) or not isinstance(rec, dict):
        return None
    if lead.get("state") != "active" or not isinstance(lead.get("holder"), str) or not lead["holder"].strip():
        return None
    if lead.get("fencing_token") != token or rec.get("fencing_token") != token:
        return None
    if rec.get("lead_holder") != lead["holder"]:
        return None
    if holder and rec.get("lead_holder") != holder:
        return None
    if rec.get("status") != "active" or str(rec.get("task_id", "")).casefold() != task.casefold():
        return None
    worker = rec.get("worker_id") or rec.get("worker")
    if not isinstance(worker, str) or worker.casefold() != task.casefold():
        return None
    base_sha = rec.get("base_sha")
    if not isinstance(base_sha, str) or base_sha.casefold() != pinned_base(ws).casefold():
        return None
    grant_purpose, grant_acceptances = _grant_fields(rec)
    if not grant_purpose or not grant_acceptances:
        return None
    if _expired(lead, rec):
        return None
    if resource and resource.casefold() not in [str(x).casefold() for x in rec.get("resource_leases", []) if isinstance(x, str)]:
        return None
    return rec


def coord_ok(ws, task, token, holder, resource):
    return coord_record(ws, task, token, holder, resource) is not None


def has_cargo(resources):
    return isinstance(resources, list) and any(isinstance(x, str) and "cargo" in x.casefold() for x in resources)


def _grant_fields(data):
    if not isinstance(data, dict):
        return "", ()
    purpose = data.get("purpose") or data.get("workflow") or ""
    purpose = purpose.strip() if isinstance(purpose, str) else ""
    acceptances = []
    for key in ("acceptance", "acceptance_criteria"):
        value = data.get(key)
        if isinstance(value, str) and value.strip():
            acceptances.append(value.strip())
        elif isinstance(value, list):
            for item in value:
                if isinstance(item, str) and item.strip():
                    acceptances.append(item.strip())
    return purpose, tuple(acceptances)


def _ancestors():
    table = {}
    lines = _capture(["ps", "-axo", "pid=,ppid=,command="]).splitlines()
    for line in lines:
        parts = line.strip().split(None, 2)
        if len(parts) == 3 and parts[0].isdigit() and parts[1].isdigit():
            table[int(parts[0])] = (int(parts[1]), parts[2])
    out = []
    pid = os.getpid()
    seen = set()
    while pid and pid > 0 and pid not in seen:
        seen.add(pid)
        row = table.get(pid)
        if row is None:
            if table:
                break
            try:
                stat_text = Path(f"/proc/{pid}/stat").read_text(encoding="utf-8", errors="replace")
                ppid = int(stat_text.rsplit(") ", 1)[-1].split()[1])
                cmdline = Path(f"/proc/{pid}/cmdline").read_bytes().replace(b"\0", b" ").decode("utf-8", "replace")
            except (OSError, ValueError, IndexError):
                break
            if pid != os.getpid():
                out.append(cmdline)
            pid = ppid
            continue
        if pid != os.getpid():
            out.append(row[1])
        pid = row[0]
    return out


def _prompt_candidates(ws, env):
    prompt_root = coord_dir(ws, env)
    try:
        prompt_root = prompt_root.resolve()
    except OSError:
        pass
    found = []
    present = False
    for cmd in _ancestors():
        try:
            tokens = shlex.split(cmd)
        except ValueError:
            tokens = cmd.split()
        for i, tok in enumerate(tokens):
            value = None
            if tok == "--prompt-file" and i + 1 < len(tokens):
                value = tokens[i + 1]
            elif tok.startswith("--prompt-file="):
                value = tok.split("=", 1)[1]
            if not value:
                continue
            path = Path(value).expanduser()
            for cand in ([path] if path.is_absolute() else [ws / path, Path.cwd() / path]):
                try:
                    resolved = cand.resolve()
                except OSError:
                    continue
                in_prompt_dir = resolved.parent == prompt_root or (resolved.parent.parent == prompt_root and resolved.parent.name not in ("", ".", ".."))
                if in_prompt_dir and resolved.suffix == ".prompt" and TASK_RE.fullmatch(resolved.stem) and ".." not in resolved.stem and resolved not in found:
                    found.append(resolved)
                    present = True
    return found, present


def _final_json(text):
    stripped = text.rstrip()
    decoder = json.JSONDecoder()
    for i, ch in enumerate(stripped):
        if ch != "{":
            continue
        try:
            obj, end = decoder.raw_decode(stripped[i:])
        except ValueError:
            continue
        if isinstance(obj, dict) and not stripped[i + end:].strip():
            return obj
    return None


def _prompt_grants(ws, env):
    found, present = _prompt_candidates(ws, env)
    grants = []
    for path in found:
        try:
            st = os.lstat(path)
        except OSError:
            continue
        if stat.S_ISLNK(st.st_mode) or not stat.S_ISREG(st.st_mode) or st.st_size > 1048576 or (st.st_mode & 0o077):
            continue
        if hasattr(os, "geteuid") and st.st_uid != os.geteuid():
            continue
        try:
            data = _final_json(path.read_text(encoding="utf-8"))
        except (OSError, ValueError, UnicodeDecodeError):
            continue
        if data is None:
            continue
        task = data.get("task_id")
        if not isinstance(task, str) or task != path.stem or ".." in task:
            continue
        if data.get("worker_id") != task:
            continue
        if not isinstance(data.get("base_sha"), str) or data["base_sha"].casefold() != pinned_base(ws).casefold():
            continue
        if not has_cargo(data.get("resource_leases")):
            continue
        purpose, acceptances = _grant_fields(data)
        grants.append({"task": task, "purpose": purpose, "acceptances": acceptances, "resources": [x for x in data.get("resource_leases", []) if isinstance(x, str)]})
    return grants, present


def check_lease(ws, env):
    env_purpose = (env.get("ERPX_BUILD_PURPOSE") or "").strip()
    env_acceptance = (env.get("ERPX_BUILD_ACCEPTANCE") or "").strip()
    raw = (env.get("ERPX_VERIFICATION_LEASE") or "").strip()
    want_worker = (env.get("ERPX_WORKER_ID") or "").strip()
    real = real_workspace(ws)
    grants, prompt_present = _prompt_grants(ws, env)
    if not (raw or want_worker or real):
        grants = []
        prompt_present = False
    lease_task = None
    lease_token = None
    if raw:
        if raw.startswith("{") or "/" in raw or raw.endswith(".json") or "\\" in raw:
            deny("inline, file, and PID verification leases are not accepted; use ERPX_VERIFICATION_LEASE=<task>:<fencing_token> or a lead prompt grant")
        m = re.fullmatch(r"([A-Za-z0-9][A-Za-z0-9._-]{0,127}):(\d+)", raw)
        if m and ".." not in m.group(1):
            lease_task, lease_token = m.group(1), int(m.group(2))
        elif TASK_RE.fullmatch(raw) and ".." not in raw:
            lease_task = raw
        else:
            deny("ERPX_VERIFICATION_LEASE must be <task>:<fencing_token> or <task> with a lead prompt grant")
    env_resource = (env.get("ERPX_VERIFICATION_RESOURCE") or "").strip()
    def _resource_ok(resources):
        return has_cargo(resources) and (not env_resource or env_resource.casefold() in [x.casefold() for x in resources if isinstance(x, str)])
    approved = None
    grant_incomplete = False
    if lease_task is not None and lease_token is not None:
        rec = coord_record(ws, lease_task, lease_token, None, None, env)
        if rec is not None and _resource_ok(rec.get("resource_leases")):
            purpose, acceptances = _grant_fields(rec)
            if purpose and acceptances:
                approved = ("coordination", lease_task, purpose, acceptances)
            else:
                grant_incomplete = True
    by_task = {g["task"].casefold(): g for g in grants if _resource_ok(g.get("resources"))}
    if approved is None and lease_task is not None and lease_task.casefold() in by_task:
        g = by_task[lease_task.casefold()]
        if g["purpose"] and g["acceptances"]:
            approved = ("prompt", lease_task, g["purpose"], g["acceptances"])
        else:
            grant_incomplete = True
    if approved is None and not raw and by_task:
        g = next(iter(by_task.values()))
        if g["purpose"] and g["acceptances"]:
            approved = ("prompt", g["task"], g["purpose"], g["acceptances"])
        else:
            grant_incomplete = True
    if grant_incomplete:
        deny("verified lease grant must carry a non-empty purpose/workflow and acceptance")
    worker_required = bool(raw or want_worker or (prompt_present and real))
    if approved is None:
        if worker_required:
            deny("worker builds require a verified lease: active coordination <task>:<fencing_token> with a cargo resource, or a lead prompt grant from a matching Muse ancestor process")
        return {"kind": "none", "task": None, "purpose": env_purpose, "acceptance": env_acceptance}
    kind, task, grant_purpose, grant_acceptances = approved
    if want_worker and want_worker.casefold() != task.casefold():
        deny("ERPX_WORKER_ID must equal the leased task_id")
    if not env_purpose or not env_acceptance:
        deny("verified worker leases require ERPX_BUILD_PURPOSE and ERPX_BUILD_ACCEPTANCE")
    if env_purpose != grant_purpose:
        deny("ERPX_BUILD_PURPOSE does not match the verified lease purpose/workflow")
    if env_acceptance not in grant_acceptances:
        deny("ERPX_BUILD_ACCEPTANCE does not match the verified lease acceptance")
    return {"kind": kind, "task": task, "purpose": env_purpose, "acceptance": env_acceptance}


def validate_cargo_config(ws, cmds):
    if not any(cmd and Path(cmd[0]).name in ("cargo", "dx", "dioxus", "sccache") for cmd in cmds):
        return
    try:
        text = (ws / ".cargo" / "config.toml").read_text(encoding="utf-8")
    except OSError:
        return
    in_alias = False
    for line in text.splitlines():
        s = line.strip()
        if not s or s.startswith("#"):
            continue
        if s.startswith("["):
            in_alias = s.strip("[]").strip() == "alias"
            continue
        key = s.split("=", 1)[0].strip().strip(chr(34)).strip("'")
        if in_alias:
            fail("cargo aliases in .cargo/config.toml are not permitted through the central queue")
        if key == "target-dir" or key.endswith(".target-dir") or key == "rustflags" or key.endswith(".rustflags"):
            fail(f".cargo/config.toml {key} is not permitted through the central queue; use the validated environment or --target-dir inside the workspace target")


def check_cmds(cmds, lease, fresh, ws=None):
    for cmd in cmds:
        base = Path(cmd[0]).name if cmd else ""
        if base == "cargo" and len(cmd) > 1 and cmd[1] == "clean":
            fail("cargo clean is not permitted through the central queue; use workspace_build.py --cache prune")
        if fresh and not (base == "cargo" and len(cmd) > 1 and cmd[1] in DEDUP_SUBCOMMANDS):
            fail("--fresh-benchmark requires cargo check, build, or clippy through the central queue")
        if base in ("cargo", "dx", "dioxus"):
            for i, tok in enumerate(cmd[1:], 1):
                if tok == "--":
                    break
                if tok == "-Z" or (tok.startswith("-Z") and len(tok) > 2 and not tok.startswith("--")) or tok == "--config" or tok.startswith("--config="):
                    fail("unstable -Z/--config overrides are not permitted through the central queue")
                if base == "cargo" and tok == "--target-dir" and (i + 1 >= len(cmd) or cmd[i + 1] == "--"):
                    fail("--target-dir requires a value")
                if base == "cargo" and tok.startswith("--target-dir=") and not tok.split("=", 1)[1]:
                    fail("--target-dir requires a value")
        if lease.get("kind") != "none" and base == "cargo" and len(cmd) > 1 and cmd[1] in BUILD_SUBCOMMANDS:
            locked = False
            scoped = False
            for tok in cmd[2:]:
                if tok == "--":
                    break
                if tok in ("--locked", "--frozen"):
                    locked = True
                if tok in ("-p", "--package", "--manifest-path", "--workspace") or tok.startswith(("--package=", "--manifest-path=")) or (tok.startswith("-p") and not tok.startswith("--")):
                    scoped = True
            if not locked:
                fail("lease-scoped cargo builds require --locked or --frozen before --")
            if not scoped:
                fail("lease-scoped cargo builds must name -p/--package, --manifest-path, or explicit --workspace; unscoped full-workspace builds are refused")
    if ws is not None:
        validate_cargo_config(ws, cmds)


def dedupable(cmd):
    return bool(cmd) and Path(cmd[0]).name == "cargo" and len(cmd) > 1 and cmd[1] in DEDUP_SUBCOMMANDS


def source_files(ws):
    git = shutil.which("git")
    if git and (ws / ".git").exists():
        try:
            run = subprocess.run([git, "-C", str(ws), "ls-files", "--cached", "--others", "--exclude-standard", "-z"], capture_output=True, timeout=60)
        except (OSError, subprocess.TimeoutExpired):
            run = None
        if run is not None and run.returncode == 0:
            out = []
            for name in run.stdout.decode("utf-8", "surrogateescape").split("\0"):
                if name and not name.startswith(("target/", ".scratch/", ".git/")):
                    out.append(ws / name)
            return out
    skip = {"target", ".git", ".scratch", "node_modules", ".next", "out"}
    out = []
    for dirpath, dirnames, filenames in os.walk(ws):
        dirnames[:] = sorted(d for d in dirnames if d not in skip)
        for name in sorted(filenames):
            out.append(Path(dirpath) / name)
    return out


def hash_file(h, path, seen=None):
    seen = set() if seen is None else seen
    try:
        st = os.lstat(path)
    except OSError:
        h.update(b"\0missing\0")
        return
    h.update(str(st.st_size).encode())
    h.update(b"\0")
    if stat.S_ISLNK(st.st_mode):
        try:
            link = os.readlink(path)
        except OSError as e:
            raise RuntimeError(f"fingerprint symlink unreadable: {path}") from e
        h.update(b"link:")
        h.update(link.encode("utf-8", "surrogateescape"))
        resolved = path.resolve()
        h.update(b"\0link-target:")
        h.update(str(resolved).encode("utf-8", "surrogateescape"))
        if resolved in seen:
            h.update(b"\0cycle\0")
            return
        seen.add(resolved)
        try:
            tst = os.lstat(resolved)
        except OSError as e:
            raise RuntimeError(f"fingerprint symlink target missing: {path}") from e
        if stat.S_ISDIR(tst.st_mode):
            try:
                names = sorted(os.listdir(resolved))
            except OSError as e:
                raise RuntimeError(f"fingerprint symlink directory unreadable: {path}") from e
            h.update(b"dir:")
            h.update(json.dumps(names).encode("utf-8", "surrogateescape"))
            return
        hash_file(h, resolved, seen)
        return
    if not stat.S_ISREG(st.st_mode):
        raise RuntimeError(f"fingerprint source is not a regular file: {path}")
    try:
        with open(path, "rb") as handle:
            while True:
                chunk = handle.read(262144)
                if not chunk:
                    break
                h.update(chunk)
    except OSError as e:
        raise RuntimeError(f"fingerprint source unreadable: {path}") from e


def comp_env(env):
    return {k: env[k] for k in sorted(env) if k.startswith(COMP_ENV_PREFIX) or k.startswith(("CC", "CXX")) or k in COMP_ENV_EXACT or k == "ERPX_CI_CARGO_PROFILE"}


def fingerprint(ws, env, cmds):
    h = hashlib.sha256()
    h.update(json.dumps([list(c) for c in cmds], ensure_ascii=False).encode("utf-8"))
    h.update(json.dumps(comp_env(env), sort_keys=True, ensure_ascii=False).encode("utf-8", "surrogateescape"))
    h.update(b"\0toolchain:")
    h.update((pinned_channel(ws) or "").encode("utf-8"))
    for name in ("cargo", "rustc"):
        exe = shutil.which(name, path=env.get("PATH"))
        if exe:
            h.update(b"\0bin:")
            h.update(name.encode())
            h.update(exe.encode("utf-8", "surrogateescape"))
            try:
                st = os.stat(exe)
            except OSError as e:
                raise RuntimeError(f"fingerprint binary unreadable: {name}") from e
            h.update(str(st.st_size).encode())
            h.update(str(st.st_mtime_ns).encode())
    for cmd in cmds:
        for i, tok in enumerate(cmd):
            if tok == "--":
                break
            manifest = None
            if tok == "--manifest-path" and i + 1 < len(cmd):
                manifest = cmd[i + 1]
            elif tok.startswith("--manifest-path="):
                manifest = tok.split("=", 1)[1]
            if manifest:
                mp = resolve(manifest, Path.cwd())
                h.update(b"\0manifest:")
                h.update(str(mp).encode("utf-8", "surrogateescape"))
                hash_file(h, mp)
    for rel in ("Cargo.lock", "rust-toolchain.toml", "rust-toolchain", ".cargo/config.toml"):
        path = ws / rel
        if path.is_file() or os.path.islink(path):
            h.update(b"\0file:")
            h.update(rel.encode())
            hash_file(h, path)
    for path in source_files(ws):
        try:
            rel = path.relative_to(ws).as_posix()
        except ValueError:
            rel = str(path)
        h.update(b"\0path:")
        h.update(rel.encode("utf-8", "surrogateescape"))
        hash_file(h, path)
    return h.hexdigest()


def safe_fingerprint(ws, env, cmds):
    try:
        return fingerprint(ws, env, cmds)
    except (RuntimeError, OSError, ValueError):
        return None


def emit_metrics(target_root, state):
    try:
        directory = target_root / ".workspace-build"
        directory.mkdir(parents=True, exist_ok=True)
        path = directory / "metrics.jsonl"
        prior = 0
        try:
            lines = path.read_text(encoding="utf-8").splitlines()[-2000:] if path.is_file() else []
        except OSError:
            lines = []
        for line in lines:
            try:
                if json.loads(line).get("variant_key") == state.get("variant_key"):
                    prior += 1
            except (ValueError, AttributeError):
                continue
        state["rebuild_frequency"] = prior + 1
        with open(path, "a", encoding="utf-8") as handle:
            handle.write(json.dumps(state, sort_keys=True) + "\n")
    except OSError as e:
        print(f"workspace_build: metrics unavailable: {e}", file=sys.stderr, flush=True)


def check_success_path(target_root):
    return target_root / ".workspace-build" / "check-success.jsonl"


def find_check_success(target_root, fp, target_dir, sccache_dir, profile, arrival):
    if not fp:
        return None
    try:
        lines = check_success_path(target_root).read_text(encoding="utf-8").splitlines()[-200:]
    except OSError:
        return None
    for line in lines:
        try:
            rec = json.loads(line)
        except ValueError:
            continue
        if rec.get("fingerprint") == fp and rec.get("target_dir") == str(target_dir) and rec.get("sccache_dir") == str(sccache_dir) and rec.get("profile", "") == (profile or "") and isinstance(rec.get("ts_end"), (int, float)) and rec["ts_end"] >= arrival:
            return rec
    return None


def record_check_success(target_root, fp, cmd, target_dir, sccache_dir, profile, ts_start, ts_end):
    if not fp:
        return
    try:
        path = check_success_path(target_root)
        path.parent.mkdir(parents=True, exist_ok=True)
        rec = {"fingerprint": fp, "cmd": list(cmd), "target_dir": str(target_dir), "sccache_dir": str(sccache_dir), "profile": profile or "", "ts_start": ts_start, "ts_end": ts_end}
        with open(path, "a", encoding="utf-8") as handle:
            handle.write(json.dumps(rec, sort_keys=True) + "\n")
    except OSError:
        pass


def main(argv):
    arrival_ts = time.time()
    if argv in (["-h"], ["--help"]):
        print(USAGE)
        return 0
    if argv[:1] == ["--cache"]:
        return run_cache(list(argv[1:]))
    fresh = False
    if "--fresh-benchmark" in argv:
        pos = argv.index("--fresh-benchmark")
        sep = argv.index("--") if "--" in argv else len(argv)
        if pos < sep:
            fresh = True
            argv = argv[:pos] + argv[pos + 1:]
    batch = bool(argv) and argv[0] == "--batch"
    markers = False
    if batch:
        rest = argv[1:]
        if rest[:1] == ["--markers"]:
            markers = True
            rest = rest[1:]
        if len(rest) != 1:
            print(USAGE, file=sys.stderr)
            return 2
        cmds = parse_batch(sys.stdin.read() if rest[0] == "-" else rest[0])
    else:
        if "--" not in argv:
            print(USAGE, file=sys.stderr)
            return 2
        cmd = argv[argv.index("--") + 1:]
        if not cmd:
            print(USAGE, file=sys.stderr)
            return 2
        cmds = [cmd]
    ws = root()
    target_root = (ws / "target").resolve()
    cwd = Path.cwd().resolve()
    env = dict(os.environ)
    env.pop("SCCACHE_START_SERVER", None)
    try:
        check_env(env, ws)
        check_disk(ws, cmds)
        lease_info = check_lease(ws, env)
    except RuntimeError as e:
        fail(str(e))
    if fresh and lease_info.get("kind") == "none":
        fail("--fresh-benchmark requires a validated ERPX_VERIFICATION_LEASE with purpose and acceptance")
    check_cmds(cmds, lease_info, fresh, ws)
    td_raw = env.get("CARGO_TARGET_DIR") or None
    cbd_raw = env.get("CARGO_BUILD_TARGET_DIR") or None
    sd_raw = env.get("SCCACHE_DIR") or None
    uds_raw = env.get("SCCACHE_SERVER_UDS") or None
    target_dir = target_root
    if td_raw:
        target_dir = validated(td_raw, cwd, target_root, "CARGO_TARGET_DIR")
    if cbd_raw:
        env["CARGO_BUILD_TARGET_DIR"] = str(validated(cbd_raw, cwd, target_root, "CARGO_BUILD_TARGET_DIR"))
    sccache_dir = target_root / "sccache"
    if sd_raw:
        sccache_dir = validated(sd_raw, cwd, target_root, "SCCACHE_DIR")
    if uds_raw:
        env["SCCACHE_SERVER_UDS"] = str(validated(uds_raw, cwd, target_root, "SCCACHE_SERVER_UDS"))
    need = any(needs_sccache(cmd, env, ws) for cmd in cmds)
    if need:
        if env.get("SCCACHE_SERVER_UDS"):
            env.pop("SCCACHE_SERVER_PORT", None)
        else:
            sock = sccache_dir / "server.sock"
            if len(str(sock)) <= 100:
                env["SCCACHE_SERVER_UDS"] = str(sock)
                env.pop("SCCACHE_SERVER_PORT", None)
            else:
                env["SCCACHE_SERVER_PORT"] = str(20000 + zlib.crc32(str(sccache_dir.resolve()).encode()) % 10000)
    all_td = []
    for cmd in cmds:
        td_args = []
        for i, arg in enumerate(cmd):
            if arg == "--":
                break
            if arg == "--target-dir" and (i + 1 >= len(cmd) or cmd[i + 1] == "--"):
                fail("--target-dir requires a value")
            elif arg == "--target-dir" and i + 1 < len(cmd):
                cmd[i + 1] = str(validated(cmd[i + 1], cwd, target_root, "--target-dir"))
                td_args.append((i + 1, False))
            elif arg.startswith("--target-dir="):
                cmd[i] = "--target-dir=" + str(validated(arg.split("=", 1)[1], cwd, target_root, "--target-dir"))
                td_args.append((i, True))
        all_td.append(td_args)
    target_dir.mkdir(parents=True, exist_ok=True)
    if not inside(target_dir.resolve(), target_root):
        fail("CARGO_TARGET_DIR escapes workspace target after creation")
    env["CARGO_TARGET_DIR"] = str(target_dir.resolve())
    env["SCCACHE_DIR"] = str(sccache_dir.resolve())
    lock_fd = os.open(target_root / ".workspace-build.lock", os.O_CREAT | os.O_RDWR, 0o600)
    start = time.monotonic()
    waited = 0.0
    try:
        fcntl.flock(lock_fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        print("workspace_build: queued waiting for build lock", file=sys.stderr, flush=True)
        fcntl.flock(lock_fd, fcntl.LOCK_EX)
        waited = time.monotonic() - start
        print(f"workspace_build: acquired build lock after {waited:.1f}s", file=sys.stderr, flush=True)
    target_root = (ws / "target").resolve()
    if td_raw:
        target_dir = validated(td_raw, cwd, target_root, "CARGO_TARGET_DIR")
    if cbd_raw:
        env["CARGO_BUILD_TARGET_DIR"] = str(validated(cbd_raw, cwd, target_root, "CARGO_BUILD_TARGET_DIR"))
    if sd_raw:
        sccache_dir = validated(sd_raw, cwd, target_root, "SCCACHE_DIR")
    if uds_raw:
        env["SCCACHE_SERVER_UDS"] = str(validated(uds_raw, cwd, target_root, "SCCACHE_SERVER_UDS"))
    for cmd, td_args in zip(cmds, all_td):
        for idx, eq_form in td_args:
            if eq_form:
                cmd[idx] = "--target-dir=" + str(validated(cmd[idx].split("=", 1)[1], cwd, target_root, "--target-dir"))
            else:
                cmd[idx] = str(validated(cmd[idx], cwd, target_root, "--target-dir"))
    if need and not uds_raw:
        sock = sccache_dir / "server.sock"
        if len(str(sock)) <= 100:
            env["SCCACHE_SERVER_UDS"] = str(sock)
            env.pop("SCCACHE_SERVER_PORT", None)
        else:
            env["SCCACHE_SERVER_PORT"] = str(20000 + zlib.crc32(str(sccache_dir.resolve()).encode()) % 10000)
    target_dir.mkdir(parents=True, exist_ok=True)
    if not inside(target_dir.resolve(), target_root):
        fail("CARGO_TARGET_DIR escapes workspace target after lock")
    env["CARGO_TARGET_DIR"] = str(target_dir.resolve())
    env["SCCACHE_DIR"] = str(sccache_dir.resolve())
    try:
        lease_info = check_lease(ws, env)
        check_disk(ws, cmds)
        validate_cargo_config(ws, cmds)
    except RuntimeError as e:
        os.close(lock_fd)
        fail(str(e))
    except SystemExit:
        os.close(lock_fd)
        raise
    need = any(needs_sccache(cmd, env, ws) for cmd in cmds)
    if need and not uds_raw:
        sock = sccache_dir / "server.sock"
        if len(str(sock)) <= 100:
            env["SCCACHE_SERVER_UDS"] = str(sock)
            env.pop("SCCACHE_SERVER_PORT", None)
        else:
            env["SCCACHE_SERVER_PORT"] = str(20000 + zlib.crc32(str(sccache_dir.resolve()).encode()) % 10000)
    mod = load_storage()
    guard = getattr(mod, "guard_build", None) if mod is not None else None
    if guard is not None:
        for cmd in (dedup(cmds) if batch else cmds):
            try:
                guard(ws, list(cmd))
            except RuntimeError as e:
                os.close(lock_fd)
                fail(str(e))
    elif real_workspace(ws):
        os.close(lock_fd)
        fail("storage_budget guard_build unavailable for real workspace; refusing build")
    if need:
        ensure_sccache(env, sccache_dir)
    try:
        disk_before = shutil.disk_usage(ws).free
    except OSError:
        disk_before = None
    exec_start = time.monotonic()
    fp = safe_fingerprint(ws, env, cmds)
    variant_src = json.dumps({"fp": fp, "target": str(target_dir.resolve()), "sccache": str(sccache_dir.resolve()), "profile": env.get("ERPX_CI_CARGO_PROFILE") or ""}, sort_keys=True)
    state = {
        "ts": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "mode": "fresh-benchmark" if fresh else ("batch" if batch else "single"),
        "purpose": lease_info.get("purpose", ""),
        "acceptance": lease_info.get("acceptance", ""),
        "lease_kind": lease_info.get("kind", "none"),
        "lease_task": lease_info.get("task"),
        "requests": len(cmds),
        "executed": 0,
        "deduped": 0,
        "coalesced": 0,
        "coalesced_waiting": 0,
        "reused": 0,
        "cache_hits": None,
        "wait_seconds": round(waited, 3),
        "duration_seconds": 0.0,
        "disk_free_before": disk_before,
        "disk_free_after": None,
        "disk_growth_bytes": None,
        "reclaimed_bytes": 0,
        "fingerprint": fp,
        "profile": env.get("ERPX_CI_CARGO_PROFILE") or "",
        "variant_key": hashlib.sha256(variant_src.encode()).hexdigest(),
        "rebuild_frequency": 1,
        "result_rc": 0,
        "target_dir": str(target_dir.resolve()),
        "sccache_dir": str(sccache_dir.resolve()),
    }
    executed = 0
    deduped = 0
    coalesced_waiting = 0

    def finish(rc):
        state["executed"] = executed
        state["deduped"] = deduped
        state["coalesced_waiting"] = coalesced_waiting
        state["coalesced"] = deduped + coalesced_waiting
        state["reused"] = 0
        state["duration_seconds"] = round(time.monotonic() - exec_start, 3)
        state["result_rc"] = rc
        try:
            state["disk_free_after"] = shutil.disk_usage(ws).free
        except OSError:
            state["disk_free_after"] = None
        if disk_before is not None and state["disk_free_after"] is not None:
            state["disk_growth_bytes"] = disk_before - state["disk_free_after"]
        emit_metrics(target_root, state)
        os.close(lock_fd)
        return rc

    child = {}
    pending = []

    def forward(signum, frame):
        proc = child.get("proc")
        if proc is None:
            pending.append(signum)
            return
        try:
            os.killpg(proc.pid, signum)
        except (ProcessLookupError, PermissionError):
            pass

    for sig in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP, signal.SIGQUIT):
        signal.signal(sig, forward)
    last_key = None
    last_fp = None
    for cmd in cmds:
        key = tuple(cmd) if dedupable(cmd) and not fresh else None
        fp_before = None
        if key is not None and key == last_key and last_fp is not None:
            fp_now = safe_fingerprint(ws, env, cmds)
            if fp_now is not None and fp_now == last_fp:
                deduped += 1
                continue
            fp_before = fp_now
        elif key is not None:
            fp_before = fp if executed == 0 else safe_fingerprint(ws, env, cmds)
        is_check = bool(cmd) and Path(cmd[0]).name == "cargo" and len(cmd) > 1 and cmd[1] == "check"
        cmd_fp = safe_fingerprint(ws, env, [cmd]) if is_check and not fresh else None
        cmd_ts_start = time.time()
        if cmd_fp is not None and waited > 0 and find_check_success(target_root, cmd_fp, target_dir.resolve(), sccache_dir.resolve(), env.get("ERPX_CI_CARGO_PROFILE") or "", arrival_ts) is not None:
            coalesced_waiting += 1
            last_key = key
            last_fp = fp_before
            continue
        if markers:
            print(f"{BATCH_START}{executed}", flush=True)
        proc = subprocess.Popen(cmd, env=env, start_new_session=True)
        child["proc"] = proc
        delivered = list(pending)
        pending.clear()
        for signum in delivered:
            try:
                os.killpg(proc.pid, signum)
            except (ProcessLookupError, PermissionError):
                pass
        while True:
            try:
                rc = proc.wait()
                break
            except InterruptedError:
                continue
        child["proc"] = None
        if markers:
            print(f"{BATCH_END}{executed}", flush=True)
        executed += 1
        last_key = key
        last_fp = fp_before
        if rc == 0 and cmd_fp is not None:
            record_check_success(target_root, cmd_fp, cmd, target_dir.resolve(), sccache_dir.resolve(), env.get("ERPX_CI_CARGO_PROFILE") or "", cmd_ts_start, time.time())
        if rc != 0:
            return finish(128 + (-rc) if rc < 0 else rc)
        if batch and delivered:
            return finish(128 + delivered[0])
    return finish(0)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
