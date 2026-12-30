#!/usr/bin/env python3
import fcntl
import json
import os
import re
import shutil
import signal
import subprocess
import sys
import time
import zlib
from pathlib import Path

USAGE = "usage: workspace_build.py -- <command> [args...]\n       workspace_build.py --batch '<JSON list of argv vectors>'\n       workspace_build.py --batch - < batch.json\n       workspace_build.py --batch --markers '<JSON list of argv vectors>'"
BATCH_START = "ERPX_WORKSPACE_BUILD_BATCH_START:"
BATCH_END = "ERPX_WORKSPACE_BUILD_BATCH_END:"
TARGET_VARS = ("CARGO_TARGET_DIR", "CARGO_BUILD_TARGET_DIR")
BUILD_SUBCOMMANDS = ("check", "test", "build", "clippy")
DEDUP_SUBCOMMANDS = ("check", "test")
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
    if not inside(path, target_root):
        fail(f"{name} escapes workspace target: {raw}")
    return path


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


def main(argv):
    if argv in (["-h"], ["--help"]):
        print(USAGE)
        return 0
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
            if arg == "--target-dir" and i + 1 < len(cmd):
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
    try:
        fcntl.flock(lock_fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        print("workspace_build: queued waiting for build lock", file=sys.stderr, flush=True)
        fcntl.flock(lock_fd, fcntl.LOCK_EX)
        print(f"workspace_build: acquired build lock after {time.monotonic() - start:.1f}s", file=sys.stderr, flush=True)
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
    if need:
        ensure_sccache(env, sccache_dir)
    run_cmds = dedup(cmds) if batch else cmds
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
    for batch_index, cmd in enumerate(run_cmds):
        if markers:
            print(f"{BATCH_START}{batch_index}", flush=True)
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
            print(f"{BATCH_END}{batch_index}", flush=True)
        if rc != 0:
            os.close(lock_fd)
            return 128 + (-rc) if rc < 0 else rc
        if batch and delivered:
            os.close(lock_fd)
            return 128 + delivered[0]
    os.close(lock_fd)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
