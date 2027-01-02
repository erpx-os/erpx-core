#!/usr/bin/env python3
import fcntl
import json
import os
import pathlib
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import time
from contextlib import contextmanager

GIB = 1024 ** 3
RUST_SOFT_GIB = 450
RUST_HARD_GIB = 550
SCCACHE_MAX_GIB = 120
SCRATCH_SOFT_GIB = 30
SCRATCH_HARD_GIB = 60
NEXT_SOFT_GIB = 5
NEXT_HARD_GIB = 10
SSD_WARN_GIB = 150
SSD_CRIT_GIB = 80
SSD_EMERG_GIB = 40
SHARED_SCCACHE_DIR = pathlib.Path("/Volumes/NVME/erpx/target/sccache")
BUILD_LANE_JOBS = {"writer": 7, "verify": 5, "ui": 4, "test": 4}
STATE_FILE = ".storage-budget.json"
STATE_MAX_AGE = 24 * 3600
MARKER = ".erpx-disposable.json"
STALE_SECONDS = 24 * 3600
LOCK_NAME = ".workspace-build.lock"
LOCK_ENV = "ERPX_CACHE_LOCK_FD"
SCOPES = ("--rust", "--scratch", "--all")
PROTECTED_NAMES = {"credentials", ".env"}
NESTED_MAX_DEPTH = 2
USAGE = "usage: storage_budget.py [--cache] report [--rust|--scratch|--all]\n       storage_budget.py [--cache] prune (--rust|--scratch|--all|--next <id>) [--apply]\n       storage_budget.py [--cache] next-prune <id> [--apply]"
BUILD_SUBS = {"check", "test", "build", "clippy", "rustc", "doc", "bench"}
LARGE_SUBS = {"build", "test", "rustc", "bench"}
COMPILERS = {"cargo", "rustc", "dx", "dioxus"}
APP_ID = re.compile(r"[A-Za-z0-9][A-Za-z0-9_-]{0,63}\Z")
NAME = re.compile(r"[A-Za-z0-9_][A-Za-z0-9_-]*\Z")
FILE_NAME = re.compile(r"[A-Za-z0-9_][A-Za-z0-9_.-]*\Z")
TRIPLE = re.compile(r"[A-Za-z0-9_][A-Za-z0-9_.-]*\Z")
PROFILE_NAME = re.compile(r"[A-Za-z0-9][A-Za-z0-9_-]*\Z")


class UsageError(Exception):
    pass


def _rel(root, path):
    try:
        return str(path.relative_to(root))
    except ValueError:
        return path.name


def _gib(nbytes):
    return f"{nbytes / GIB:.2f} GiB"


def _inside(path, base):
    return path == base or base in path.parents


def _lstat(path):
    try:
        return os.lstat(path)
    except OSError:
        return None


def _is_dir(path):
    st = _lstat(path)
    if st is None or not stat.S_ISDIR(st.st_mode) or stat.S_ISLNK(st.st_mode):
        return False
    return path.resolve() == path


def _is_file(path):
    st = _lstat(path)
    return st is not None and stat.S_ISREG(st.st_mode) and not stat.S_ISLNK(st.st_mode)


def _entries(path):
    try:
        with os.scandir(path) as it:
            return [pathlib.Path(e.path) for e in it]
    except OSError:
        return []


def _entries_strict(path):
    try:
        with os.scandir(path) as it:
            return [pathlib.Path(e.path) for e in it]
    except OSError:
        return None


def _identity(path):
    st = _lstat(path)
    return (st.st_dev, st.st_ino) if st is not None else None


def _read_json_small(path):
    try:
        fd = os.open(path, os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0))
    except OSError:
        return None
    try:
        st = os.fstat(fd)
        if not stat.S_ISREG(st.st_mode) or st.st_size > 65536:
            return None
        chunks = []
        total = 0
        while total <= 65536:
            chunk = os.read(fd, min(8192, 65537 - total))
            if not chunk:
                break
            chunks.append(chunk)
            total += len(chunk)
        if total > 65536:
            return None
        return json.loads(b"".join(chunks).decode("utf-8")), st.st_mtime
    except (OSError, ValueError):
        return None
    finally:
        os.close(fd)


def _alloc(st):
    blocks = getattr(st, "st_blocks", 0)
    return blocks * 512 if blocks else 0


def _size_of(path, seen):
    top = _lstat(path)
    top_dev = top.st_dev if top is not None else None
    total = 0
    stack = [path]
    while stack:
        cur = stack.pop()
        st = _lstat(cur)
        if st is None:
            continue
        if stat.S_ISREG(st.st_mode):
            key = (st.st_dev, st.st_ino)
            if key in seen:
                continue
            seen.add(key)
            total += _alloc(st) or st.st_size
        elif stat.S_ISDIR(st.st_mode):
            if cur != path and top_dev is not None and st.st_dev != top_dev:
                continue
            total += _alloc(st)
            stack.extend(_entries(cur))
        else:
            total += _alloc(st) or st.st_size
    return total


def _marker_info(candidate):
    got = _read_json_small(candidate / MARKER)
    if got is None:
        return None
    data, marker_mtime = got
    if not isinstance(data, dict):
        return None
    legacy = set(data) == {"owner", "completed", "disposable"}
    current = set(data) == {"owner", "task", "completed", "disposable", "created_at"}
    if not (legacy or current):
        return None
    owner = data["owner"]
    identity = data["task"] if current else owner
    if not isinstance(owner, str) or APP_ID.fullmatch(owner) is None:
        return None
    if not isinstance(identity, str) or identity != candidate.name or APP_ID.fullmatch(identity) is None:
        return None
    if data["completed"] is not True or data["disposable"] is not True:
        return None
    created = marker_mtime
    if current:
        created = data["created_at"]
        if not isinstance(created, int) or isinstance(created, bool) or not 0 <= created <= int(time.time()):
            return None
    return {"owner": owner, "created_at": created, "marker_mtime": marker_mtime}


def _marker_valid(candidate):
    return _marker_info(candidate) is not None


def _marker_stale(candidate):
    info = _marker_info(candidate)
    if info is None:
        return False
    cutoff = time.time() - STALE_SECONDS
    return info["created_at"] <= cutoff and info["marker_mtime"] <= cutoff


def _scratch_candidates(root):
    dev = root / ".scratch" / "dev"
    if not _is_dir(dev):
        return []
    out = []
    for path in _entries(dev):
        if path.name in PROTECTED_NAMES or not _is_dir(path):
            continue
        if _marker_valid(path):
            out.append(path)
    return sorted(out, key=str)


def _nested_marked(root, marked):
    coord = root / ".scratch" / "dev" / "coordination"
    if coord in marked or not _is_dir(coord):
        return []
    cst = _lstat(coord)
    out = []
    stack = [(coord, 0)]
    while stack:
        cur, depth = stack.pop()
        if depth >= NESTED_MAX_DEPTH:
            continue
        for path in _entries(cur):
            if path.name in PROTECTED_NAMES or not _is_dir(path):
                continue
            st = _lstat(path)
            if st is None or cst is None or st.st_dev != cst.st_dev:
                continue
            if _marker_valid(path):
                if not _tree_unsafe(path):
                    out.append(path)
                continue
            if depth + 1 < NESTED_MAX_DEPTH:
                stack.append((path, depth + 1))
    return sorted(out, key=str)


def _coord_sizes(coord, nested, seen):
    nested_set = set(nested)
    cst = _lstat(coord)
    nested_bytes = 0
    other_bytes = _alloc(cst) if cst is not None else 0
    stack = [(coord, 0)]
    while stack:
        cur, depth = stack.pop()
        for path in _entries(cur):
            if path in nested_set:
                nested_bytes += _size_of(path, seen)
            elif path.name in PROTECTED_NAMES:
                other_bytes += _size_of(path, seen)
            elif _is_dir(path):
                st = _lstat(path)
                if st is None or cst is None or st.st_dev != cst.st_dev:
                    continue
                if depth + 1 < NESTED_MAX_DEPTH:
                    other_bytes += _alloc(st)
                    stack.append((path, depth + 1))
                else:
                    other_bytes += _size_of(path, seen)
            else:
                other_bytes += _size_of(path, seen)
    return nested_bytes, other_bytes


def _sizes(root):
    sizes = {"rust": 0, "sccache": 0, "incremental": 0, "dx": 0, "wasm": 0, "next": 0, "scratch_marked": 0, "scratch_other": 0, "scratch_nested": 0, "lanes": {}, "lanes_total": 0}
    seen = set()
    target = root / "target"
    tst = _lstat(target)
    if tst is not None and stat.S_ISDIR(tst.st_mode) and not stat.S_ISLNK(tst.st_mode):
        for path in _entries(target):
            if path.name == "sccache":
                sizes["sccache"] += _size_of(path, seen)
            elif path.name == "dx":
                sizes["dx"] += _size_of(path, seen)
            elif path.name == "wasm32-unknown-unknown":
                sizes["wasm"] += _size_of(path, seen)
            elif path.name == "lanes":
                lst = _lstat(path)
                if lst is not None and stat.S_ISDIR(lst.st_mode) and not stat.S_ISLNK(lst.st_mode):
                    lane_sizes = {}
                    for lane in _entries(path):
                        lane_sizes[lane.name] = _size_of(lane, seen)
                    lanes_total = _alloc(lst) + sum(lane_sizes.values())
                    sizes["lanes"] = lane_sizes
                    sizes["lanes_total"] = lanes_total
                    sizes["rust"] += lanes_total
                else:
                    sizes["rust"] += _size_of(path, seen)
            elif path.name == "debug":
                dst = _lstat(path)
                if dst is not None and stat.S_ISDIR(dst.st_mode) and not stat.S_ISLNK(dst.st_mode):
                    for sub in _entries(path):
                        key = "incremental" if sub.name == "incremental" else "rust"
                        sizes[key] += _size_of(sub, seen)
                else:
                    sizes["rust"] += _size_of(path, seen)
            else:
                sizes["rust"] += _size_of(path, seen)
    apps = root / "apps"
    ast = _lstat(apps)
    if ast is not None and stat.S_ISDIR(ast.st_mode) and not stat.S_ISLNK(ast.st_mode):
        for app in _entries(apps):
            nxt = app / ".next"
            nst = _lstat(nxt)
            if nst is not None and stat.S_ISDIR(nst.st_mode) and not stat.S_ISLNK(nst.st_mode):
                sizes["next"] += _size_of(nxt, seen)
    dev = root / ".scratch" / "dev"
    dst = _lstat(dev)
    if dst is not None and stat.S_ISDIR(dst.st_mode) and not stat.S_ISLNK(dst.st_mode):
        marked = set(_scratch_candidates(root))
        coord = dev / "coordination"
        nested = _nested_marked(root, marked)
        for path in _entries(dev):
            if path.name in PROTECTED_NAMES:
                continue
            if path == coord and nested:
                nested_bytes, other_bytes = _coord_sizes(coord, nested, seen)
                sizes["scratch_nested"] += nested_bytes
                sizes["scratch_other"] += other_bytes
            else:
                sizes["scratch_marked" if path in marked else "scratch_other"] += _size_of(path, seen)
    sizes["rust_total"] = sizes["rust"] + sizes["sccache"] + sizes["incremental"] + sizes["dx"] + sizes["wasm"]
    return sizes


def _write_state(root, sizes):
    target = root / "target"
    if not _is_dir(target):
        return
    data = {
        "rust_bytes": sizes["rust_total"],
        "sccache_bytes": sizes["sccache"],
        "scratch_bytes": sizes["scratch_marked"] + sizes.get("scratch_nested", 0),
        "scratch_other_bytes": sizes["scratch_other"],
        "next_bytes": sizes["next"],
        "recorded_at": int(time.time()),
    }
    tmp = None
    try:
        fd, tmp_name = tempfile.mkstemp(prefix=STATE_FILE + ".tmp.", dir=str(target))
        tmp = pathlib.Path(tmp_name)
        with os.fdopen(fd, "w", encoding="utf-8") as fh:
            fh.write(json.dumps(data) + "\n")
        os.replace(tmp, target / STATE_FILE)
        tmp = None
    except OSError:
        if tmp is not None:
            try:
                tmp.unlink()
            except OSError:
                pass


def _read_state(root):
    got = _read_json_small(root / "target" / STATE_FILE)
    if got is None:
        return None
    data = got[0]
    if not isinstance(data, dict):
        return None
    recorded = data.get("recorded_at")
    if not isinstance(recorded, int) or not 0 <= time.time() - recorded <= STATE_MAX_AGE:
        return None
    out = {}
    for key in ("rust_bytes", "sccache_bytes", "scratch_bytes", "scratch_other_bytes", "next_bytes"):
        value = data.get(key)
        if not isinstance(value, int) or isinstance(value, bool) or value < 0:
            return None
        out[key] = value
    return out


def _status(nbytes, soft_gib, hard_gib):
    if hard_gib is not None and nbytes > hard_gib * GIB:
        return "over hard budget"
    if soft_gib is not None and nbytes > soft_gib * GIB:
        return "over soft budget"
    return "within budget"


def _print_report(root, sizes, scope):
    free = shutil.disk_usage(root).free
    if free < SSD_EMERG_GIB * GIB:
        disk = "emergency"
    elif free < SSD_CRIT_GIB * GIB:
        disk = "critical"
    elif free < SSD_WARN_GIB * GIB:
        disk = "warning"
    else:
        disk = "ok"
    print(f"Disk available  {_gib(free)} ({disk}; warning < {SSD_WARN_GIB} GiB, critical < {SSD_CRIT_GIB} GiB, emergency < {SSD_EMERG_GIB} GiB)")
    if scope in ("--rust", "--all"):
        print(f"Rust target (including sccache)  {_gib(sizes['rust_total'])}  soft {RUST_SOFT_GIB} GiB / hard {RUST_HARD_GIB} GiB ({_status(sizes['rust_total'], RUST_SOFT_GIB, RUST_HARD_GIB)})")
        print(f"  {_gib(sizes['sccache'])}  target/sccache (max {SCCACHE_MAX_GIB} GiB, {_status(sizes['sccache'], None, SCCACHE_MAX_GIB)})")
        print(f"  {_gib(sizes['incremental'])}  target/debug/incremental")
        print(f"  {_gib(sizes['dx'])}  target/dx")
        print(f"  {_gib(sizes['wasm'])}  target/wasm32-unknown-unknown")
        print(f"  {_gib(sizes['rust'])}  target (other)")
        lanes = sizes.get("lanes") or {}
        lanes_total = sizes.get("lanes_total", 0)
        if lanes or lanes_total:
            print(f"  {_gib(lanes_total)}  target/lanes (included in target (other))")
            for lane_name in sorted(lanes):
                print(f"    {_gib(lanes[lane_name])}  target/lanes/{lane_name}")
    if scope == "--all":
        print(f"Next.js total  {_gib(sizes['next'])}  soft {NEXT_SOFT_GIB} GiB / hard {NEXT_HARD_GIB} GiB ({_status(sizes['next'], NEXT_SOFT_GIB, NEXT_HARD_GIB)})")
    if scope in ("--scratch", "--all"):
        nested = sizes.get("scratch_nested", 0)
        disposable = sizes["scratch_marked"] + nested
        scratch_total = disposable + sizes["scratch_other"]
        print(f"Scratch .scratch/dev (excluding credentials)  {_gib(scratch_total)}  total including unmarked (disposable budget applies to marked top-level and nested below coordination)")
        print(f"  {_gib(disposable)}  disposable (marked complete, identity-bound)  soft {SCRATCH_SOFT_GIB} GiB / hard {SCRATCH_HARD_GIB} GiB ({_status(disposable, SCRATCH_SOFT_GIB, SCRATCH_HARD_GIB)})")
        print(f"  {_gib(nested)}  nested disposable below coordination (marked complete, counted in disposable budget only; never pruned by scratch scope)")
        print(f"  {_gib(sizes['scratch_other'])}  .scratch/dev (unmarked/unclassified, never pruned by scratch scope; excluded from disposable budget)")


def _run_text(argv, timeout):
    try:
        return subprocess.run(argv, capture_output=True, text=True, timeout=timeout)
    except (OSError, subprocess.TimeoutExpired):
        raise RuntimeError("cannot verify active processes; refusing prune until ps/lsof succeed") from None


def _processes():
    run = _run_text(["ps", "-ax", "-o", "pid=", "-o", "command="], 15)
    if run.returncode != 0:
        raise RuntimeError("cannot verify active processes (ps failed); refusing prune")
    out = []
    for line in run.stdout.splitlines():
        m = re.match(r"\s*(\d+)\s+(.*)\Z", line)
        if m and int(m.group(1)) != os.getpid():
            out.append((int(m.group(1)), m.group(2)))
    if not out:
        raise RuntimeError("cannot verify active processes (ps returned none); refusing prune")
    return out


def _cwd_map():
    run = _run_text(["lsof", "-a", "-d", "cwd", "-Fpn"], 30)
    if run.returncode != 0:
        raise RuntimeError("cannot verify process working directories (lsof failed); refusing prune")
    out = {}
    pid = None
    for line in run.stdout.splitlines():
        if line.startswith("p") and line[1:].isdigit():
            pid = int(line[1:])
        elif line.startswith("n") and pid is not None:
            out[pid] = line[1:]
    return out


def _open_pids(candidate):
    run = _run_text(["lsof", "+D", str(candidate), "-Fpn"], 30)
    if run.returncode not in (0, 1) or (run.returncode == 1 and run.stderr.strip()):
        raise RuntimeError("cannot verify open files (lsof failed); refusing prune")
    return [int(line[1:]) for line in run.stdout.splitlines() if line.startswith("p") and line[1:].isdigit()]


def _bases(command):
    return [pathlib.Path(tok).name for tok in command.split()]


def _compiler_active(root):
    root_s = str(root)
    cwds = _cwd_map()
    for pid, command in _processes():
        if not COMPILERS.intersection(_bases(command)):
            continue
        if root_s in command:
            return True
        cwd = cwds.get(pid)
        if cwd is None or cwd == root_s or cwd.startswith(root_s + "/"):
            return True
    return False


def _ref_active(candidate):
    cand_s = str(candidate)
    procs = _processes()
    for _pid, command in procs:
        if cand_s in command:
            return True
        for tok in command.split():
            clean = tok.strip("\"'").lstrip("-")
            if clean == candidate.name or clean.startswith(candidate.name + "/"):
                return True
    cwds = _cwd_map()
    for pid, _command in procs:
        cwd = cwds.get(pid)
        if cwd is None or cwd == cand_s or cwd.startswith(cand_s + "/"):
            return True
    return bool(_open_pids(candidate))


def _newest_mtime(path):
    top = _lstat(path)
    if top is None:
        return None
    newest = 0.0
    stack = [path]
    while stack:
        cur = stack.pop()
        st = _lstat(cur)
        if st is None:
            return None
        newest = max(newest, st.st_mtime)
        if stat.S_ISDIR(st.st_mode) and not stat.S_ISLNK(st.st_mode):
            if st.st_dev != top.st_dev:
                return None
            entries = _entries_strict(cur)
            if entries is None:
                return None
            stack.extend(entries)
    return newest


def _tree_unsafe(path):
    top = _lstat(path)
    if top is None or not stat.S_ISDIR(top.st_mode) or stat.S_ISLNK(top.st_mode):
        return True
    stack = [path]
    while stack:
        entries = _entries_strict(stack.pop())
        if entries is None:
            return True
        for child in entries:
            if child.name in PROTECTED_NAMES:
                return True
            st = _lstat(child)
            if st is None or stat.S_ISLNK(st.st_mode):
                return True
            if stat.S_ISDIR(st.st_mode):
                if st.st_dev != top.st_dev:
                    return True
                stack.append(child)
            elif not stat.S_ISREG(st.st_mode):
                return True
    return False


def _stale_ok(candidate, kind):
    newest = _newest_mtime(candidate)
    if newest is None or newest >= time.time() - STALE_SECONDS:
        return False
    return kind != "scratch" or _marker_stale(candidate)


def _candidate_ok(root, candidate, kind, ident):
    if ident is None or _identity(candidate) != ident or not _is_dir(candidate):
        return False
    if kind == "scratch":
        if candidate.parent != root / ".scratch" / "dev" or candidate.name in PROTECTED_NAMES:
            return False
    elif candidate != root / "target" / "debug" / "incremental":
        return False
    return _stale_ok(candidate, kind) and not _tree_unsafe(candidate)


def _remove(root, candidate, kind, ident):
    dev = root / ".scratch" / "dev"
    dst = _lstat(dev)
    if dst is None:
        dev.mkdir(parents=True, mode=0o700)
    elif not _is_dir(dev):
        raise RuntimeError("unsafe scratch directory; refusing to prune")
    if not _candidate_ok(root, candidate, kind, ident):
        raise RuntimeError(f"candidate {_rel(root, candidate)} changed or is unsafe; refusing to remove it")
    cst = _lstat(candidate)
    dst = _lstat(dev)
    if cst is None or dst is None or cst.st_dev != dst.st_dev:
        raise RuntimeError(f"candidate {_rel(root, candidate)} is on another device than the prune trash; refusing in-place deletion")
    trash = pathlib.Path(tempfile.mkdtemp(prefix="storage-prune-", dir=str(dev)))
    dest = trash / candidate.name
    try:
        os.rename(candidate, dest)
    except OSError as exc:
        try:
            trash.rmdir()
        except OSError:
            pass
        raise RuntimeError(f"failed to move {_rel(root, candidate)} into prune trash ({exc.strerror or type(exc).__name__}); refusing in-place deletion") from None
    if _identity(dest) != ident or not _is_dir(dest) or dest.parent != trash:
        raise RuntimeError(f"moved {_rel(root, candidate)} but its identity changed; inspect {_rel(root, dest)} manually")
    try:
        shutil.rmtree(dest)
    except OSError as exc:
        raise RuntimeError(f"moved {_rel(root, candidate)} to {_rel(root, dest)} but failed to delete it ({exc.strerror or type(exc).__name__}); remove that directory manually") from None
    finally:
        try:
            trash.rmdir()
        except OSError:
            pass


def _reclaim_plan(candidates):
    files = {}
    rows = []
    for cand in candidates:
        top = _lstat(cand)
        top_dev = top.st_dev if top is not None else None
        stack = [cand]
        dirs = 0
        keys = []
        here = set()
        while stack:
            cur = stack.pop()
            st = _lstat(cur)
            if st is None:
                continue
            if stat.S_ISREG(st.st_mode):
                key = (st.st_dev, st.st_ino)
                if key not in files:
                    files[key] = [_alloc(st) or st.st_size, st.st_nlink, 0]
                files[key][2] += 1
                if key not in here:
                    here.add(key)
                    keys.append(key)
            elif stat.S_ISDIR(st.st_mode):
                if cur != cand and top_dev is not None and st.st_dev != top_dev:
                    continue
                dirs += _alloc(st)
                stack.extend(_entries(cur))
            else:
                dirs += _alloc(st) or st.st_size
        rows.append((cand, dirs, keys))
    freed = {key for key, val in files.items() if val[1] == val[2]}
    bound = sum(val[0] for key, val in files.items() if key in freed) + sum(row[1] for row in rows)
    attrib = {}
    claimed = set()
    for cand, dirs, keys in rows:
        total = dirs
        for key in keys:
            if key in claimed:
                continue
            claimed.add(key)
            if key in freed:
                total += files[key][0]
        attrib[cand] = total
    return bound, attrib


def _prune_rust(root, apply_flag):
    inc = root / "target" / "debug" / "incremental"
    if not _is_dir(inc):
        print("No Cargo incremental cache found under target/debug.")
        return 0, False
    size = _size_of(inc, set())
    ident = _identity(inc)
    if _tree_unsafe(inc):
        if not apply_flag:
            print(f"Would skip {_rel(root, inc)} ({_gib(size)}): unsafe tree (mount, link, protected name, or unreadable entry).")
            return size, False
        raise RuntimeError(f"unsafe tree at {_rel(root, inc)} (mount, link, protected name, or unreadable entry); refusing to prune")
    if not _stale_ok(inc, "rust"):
        print(f"Skipped {_rel(root, inc)} ({_gib(size)}): modified within the last 24 hours, not stale.")
        return size, False
    if _compiler_active(root):
        if not apply_flag:
            print(f"Would skip {_rel(root, inc)} ({_gib(size)}): active compiler process.")
            return size, False
        raise RuntimeError("active compiler process detected; stop builds run through the central queue, then retry pruning")
    if not apply_flag:
        print(f"Would remove {_rel(root, inc)} ({_gib(size)}). Add --apply to remove it.")
        return size, False
    _remove(root, inc, "rust", ident)
    print(f"Removed {_rel(root, inc)} (reclaimed {_gib(size)}).")
    return size, True


def _prune_scratch(root, apply_flag):
    candidates = _scratch_candidates(root)
    if not candidates:
        print("No marked disposable scratch directories found.")
        return 0, False
    planned = []
    blocked = None
    for cand in candidates:
        size = _size_of(cand, set())
        if _tree_unsafe(cand):
            if not apply_flag:
                print(f"Would skip {_rel(root, cand)} ({_gib(size)}): unsafe tree (mount, link, protected name, or unreadable entry).")
                continue
            blocked = blocked or f"unsafe tree at {_rel(root, cand)} (mount, link, protected name, or unreadable entry); refusing to prune"
            continue
        if not _stale_ok(cand, "scratch"):
            if _marker_valid(cand):
                print(f"Skipped {_rel(root, cand)} ({_gib(size)}): not stale (marker and tree must both be over 24 hours old).")
            else:
                print(f"Skipped {_rel(root, cand)} ({_gib(size)}): disposable marker invalid or not stale.")
            continue
        if _ref_active(cand):
            if not apply_flag:
                print(f"Would skip {_rel(root, cand)} ({_gib(size)}): active process reference.")
                continue
            blocked = blocked or f"active process reference to {_rel(root, cand)}; stop it, then retry pruning"
            continue
        planned.append((cand, _identity(cand)))
    if blocked is not None:
        raise RuntimeError(blocked)
    bound, attrib = _reclaim_plan([cand for cand, _ident in planned])
    removed = False
    free_before = None
    if apply_flag and planned:
        try:
            free_before = shutil.disk_usage(root).free
        except OSError:
            free_before = None
    try:
        for cand, ident in planned:
            if not apply_flag:
                print(f"Would remove {_rel(root, cand)} ({_gib(attrib[cand])}). Add --apply to remove it.")
                continue
            _remove(root, cand, "scratch", ident)
            print(f"Removed {_rel(root, cand)}.")
            removed = True
    except BaseException:
        if apply_flag and removed:
            _write_state(root, _sizes(root))
        raise
    if not apply_flag:
        if planned:
            print(f"Would reclaim {_gib(bound)} (inode-freed bound; retained hardlinks excluded; CoW clones counted at apparent size).")
        return 0, False
    if not planned:
        return 0, False
    delta = None
    if free_before is not None:
        try:
            delta = shutil.disk_usage(root).free - free_before
        except OSError:
            delta = None
    measured = delta if delta is not None and 0 < delta <= bound else 0
    if measured:
        print(f"Reclaimed {_gib(measured)} (free-space delta {delta} bytes; inode-freed bound {_gib(bound)}).")
    else:
        print(f"Reclaimed {_gib(0)} (free-space delta unavailable or implausible; measured gain not claimed).")
        print(f"Estimated {_gib(bound)} (inode-freed bound; retained hardlinks excluded; CoW clones counted at apparent size).")
    return measured, removed


def _prune(root, scope, apply_flag):
    removed = False
    try:
        if scope in ("--rust", "--all"):
            _, hit = _prune_rust(root, apply_flag)
            removed = removed or hit
        if scope in ("--scratch", "--all"):
            _, hit = _prune_scratch(root, apply_flag)
            removed = removed or hit
        if scope == "--all":
            print("Next.js caches are pruned per app through cache:prune --next=<app> under the same queue lock.")
    finally:
        if apply_flag and removed:
            _write_state(root, _sizes(root))
    return 0


def _app_id(value):
    if not isinstance(value, str) or APP_ID.fullmatch(value) is None:
        raise UsageError("invalid app id")
    return value


def _parse(tokens):
    if tokens[:1] == ["--cache"]:
        tokens = tokens[1:]
    if tokens in (["-h"], ["--help"]):
        return "help", None, False, None
    if not tokens:
        return "report", "--all", False, None
    mode, rest = tokens[0], tokens[1:]
    if mode == "report":
        if not rest:
            return "report", "--all", False, None
        if len(rest) == 1 and rest[0] in SCOPES:
            return "report", rest[0], False, None
        raise UsageError("invalid report arguments")
    if mode == "next-prune":
        app_id = None
        apply_flag = False
        for tok in rest:
            if tok == "--apply":
                if apply_flag:
                    raise UsageError("duplicate --apply")
                apply_flag = True
            elif app_id is None:
                app_id = _app_id(tok)
            else:
                raise UsageError("invalid next-prune arguments")
        if app_id is None:
            raise UsageError("next-prune requires an app id")
        return "next-prune", None, apply_flag, app_id
    if mode == "prune":
        scopes = []
        apply_flag = False
        app_id = None
        i = 0
        while i < len(rest):
            tok = rest[i]
            if tok == "--apply":
                if apply_flag:
                    raise UsageError("duplicate --apply")
                apply_flag = True
                i += 1
            elif tok in SCOPES:
                scopes.append(tok)
                i += 1
            elif tok == "--next":
                if app_id is not None or i + 1 >= len(rest):
                    raise UsageError("prune --next requires one app id")
                app_id = _app_id(rest[i + 1])
                i += 2
            elif tok.startswith("--next="):
                if app_id is not None:
                    raise UsageError("duplicate --next")
                app_id = _app_id(tok[len("--next="):])
                i += 1
            else:
                raise UsageError("invalid prune arguments")
        if app_id is not None:
            if scopes:
                raise UsageError("prune takes one scope")
            return "next-prune", None, apply_flag, app_id
        if len(scopes) != 1:
            raise UsageError("prune requires exactly one scope")
        return "prune", scopes[0], apply_flag, None
    raise UsageError("unknown mode")


def _root():
    here = pathlib.Path(__file__).resolve()
    for parent in here.parents:
        if _is_file(parent / "Cargo.toml") and _is_file(parent / ".cargo" / "config.toml"):
            return parent
    raise RuntimeError("cannot resolve workspace root; run through scripts/local/workspace_build.py --cache")


def _verify_fd_held(fd, lock_path):
    try:
        probe = os.open(lock_path, os.O_RDWR | getattr(os, "O_NOFOLLOW", 0))
    except OSError:
        raise RuntimeError("cannot verify inherited queue lock is held; refusing cache operation") from None
    try:
        try:
            fcntl.flock(probe, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            return
        except OSError:
            raise RuntimeError("cannot verify inherited queue lock is held; refusing cache operation") from None
        raise RuntimeError(f"{LOCK_ENV} lock is not held; refusing cache operation without a held queue lock")
    finally:
        os.close(probe)


@contextmanager
def _queue_lock(root, create=True):
    lock_path = root / "target" / LOCK_NAME
    raw = os.environ.get(LOCK_ENV)
    if raw:
        try:
            fd = int(raw)
            fd_stat = os.fstat(fd)
        except (ValueError, OSError):
            raise RuntimeError(f"{LOCK_ENV} is invalid; refusing cache operation without a verified queue lock fd") from None
        path_stat = _lstat(lock_path)
        if path_stat is None or not stat.S_ISREG(path_stat.st_mode) or (fd_stat.st_dev, fd_stat.st_ino) != (path_stat.st_dev, path_stat.st_ino):
            raise RuntimeError(f"{LOCK_ENV} does not match the workspace build lock; refusing cache operation")
        _verify_fd_held(fd, lock_path)
        yield fd
        return
    target = root / "target"
    tst = _lstat(target)
    if tst is not None and stat.S_ISLNK(tst.st_mode):
        raise RuntimeError("unsafe target directory; refusing cache operation")
    if not create and _lstat(lock_path) is None:
        yield None
        return
    target.mkdir(parents=True, exist_ok=True)
    flags = os.O_RDWR | getattr(os, "O_NOFOLLOW", 0)
    if create:
        flags |= os.O_CREAT
    try:
        fd = os.open(lock_path, flags, 0o600)
    except OSError:
        raise RuntimeError("unsafe or unavailable workspace build lock; refusing cache operation") from None
    start = time.monotonic()
    try:
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except OSError:
            print("storage_budget: queued waiting for build lock", file=sys.stderr, flush=True)
            fcntl.flock(fd, fcntl.LOCK_EX)
            print(f"storage_budget: acquired build lock after {time.monotonic() - start:.1f}s", file=sys.stderr, flush=True)
        yield fd
    finally:
        try:
            fcntl.flock(fd, fcntl.LOCK_UN)
        except OSError:
            pass
        os.close(fd)


def _next_prune(root, app_id, apply_flag, lock_fd):
    script = root / "scripts" / "local" / "build-cache.ts"
    if not _is_file(script):
        raise RuntimeError("legacy Next cache entry point scripts/local/build-cache.ts is unavailable; refusing next-prune")
    if shutil.which("bun") is None:
        raise RuntimeError("bun is not available in PATH; refusing next-prune")
    argv = ["bun", "scripts/local/build-cache.ts", "__next-locked", app_id]
    if apply_flag:
        argv.append("--apply")
    env = dict(os.environ)
    env[LOCK_ENV] = str(lock_fd)
    run = subprocess.run(argv, cwd=str(root), env=env, pass_fds=(lock_fd,))
    return run.returncode


def main(argv):
    if not isinstance(argv, (list, tuple)) or any(not isinstance(t, str) or not t or "\x00" in t for t in argv):
        print(USAGE, file=sys.stderr)
        return 2
    try:
        mode, scope, apply_flag, app_id = _parse(list(argv))
    except UsageError:
        print(USAGE, file=sys.stderr)
        return 2
    if mode == "help":
        print(USAGE)
        return 0
    try:
        root = _root()
        with _queue_lock(root, create=(mode != "prune" or apply_flag)) as lock_fd:
            if mode == "report":
                sizes = _sizes(root)
                _write_state(root, sizes)
                _print_report(root, sizes, scope)
                return 0
            if mode == "prune":
                return _prune(root, scope, apply_flag)
            return _next_prune(root, app_id, apply_flag, lock_fd)
    except RuntimeError as exc:
        print(f"storage_budget: {exc}", file=sys.stderr, flush=True)
        return 1
    except OSError as exc:
        print(f"storage_budget: operation failed ({exc.strerror or type(exc).__name__})", file=sys.stderr, flush=True)
        return 1


BOOL_FLAGS = {
    "--locked", "--frozen", "--offline", "--release", "--all-targets",
    "--all-features", "--no-default-features", "--lib", "--bins", "--tests",
    "--examples", "--benches", "--workspace", "--all", "--quiet", "--verbose",
    "--keep-going", "--future-incompat-report", "--doc", "--no-run",
    "--no-fail-fast", "--no-deps", "--fix", "--allow-dirty", "--allow-staged",
    "--allow-no-vcs", "--broken-code", "--help", "--version",
    "--document-private-items",
}
OPT_VALUE_FLAGS = {"--timings", "--unit-graph"}
VALUE_FLAGS = {
    "--jobs", "--package", "--manifest-path", "--target", "--target-dir",
    "--features", "--profile", "--message-format", "--color", "--exclude",
    "--bin", "--example", "--test", "--bench", "--crate-type",
}
SINGLE_VALUE_FLAGS = {"--jobs", "--manifest-path", "--target", "--target-dir", "--profile", "--message-format", "--color"}
SHORT_VALUE = {"p": "--package", "j": "--jobs", "F": "--features"}
SHORT_BOOL = {"q", "v", "r", "h"}
MESSAGE_FORMATS = {"human", "short", "json", "json-rendered-diagnostics", "json-diagnostic-short", "json-diagnostic-rendered-ansi"}
TARGET_ENV = ("CARGO_TARGET_DIR", "CARGO_BUILD_TARGET_DIR", "SCCACHE_DIR", "SCCACHE_SERVER_UDS")
WRAPPER_ENV = ("RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "CARGO_BUILD_RUSTC_WRAPPER")
RUSTFLAGS_ENV = ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS", "CARGO_BUILD_RUSTFLAGS", "RUSTDOCFLAGS", "CARGO_BUILD_RUSTDOCFLAGS")


def _denied(msg):
    return RuntimeError(f"denied build: {msg}")


def _resolve_from(value, cwd):
    path = pathlib.Path(value).expanduser()
    if not path.is_absolute():
        path = cwd / path
    return path.resolve()


def _check_target_dir(root, value, cwd, name="--target-dir"):
    resolved = _resolve_from(value, cwd)
    if not _inside(resolved, root / "target"):
        raise _denied(f"{name} must stay inside the workspace target directory; remove the override or use a path under target/")


def _check_manifest(root, value, cwd):
    resolved = _resolve_from(value, cwd)
    if not _inside(resolved, root):
        raise _denied("--manifest-path must stay inside the workspace; build the workspace member instead")


def _validate_value(root, name, value, cwd):
    if not value or value.startswith("-"):
        raise _denied(f"{name} requires a value")
    if "\x00" in value:
        raise _denied(f"{name} has an invalid value")
    if name == "--target-dir":
        _check_target_dir(root, value, cwd)
    elif name == "--manifest-path":
        _check_manifest(root, value, cwd)
    elif name == "--target":
        if TRIPLE.fullmatch(value) is None:
            raise _denied("--target requires a target triple")
    elif name == "--profile":
        if PROFILE_NAME.fullmatch(value) is None:
            raise _denied("--profile requires a profile name")
    elif name == "--color":
        if value not in ("auto", "always", "never"):
            raise _denied("--color requires auto, always, or never")
    elif name == "--jobs":
        if not value.isdigit() or not 1 <= int(value) <= 1024:
            raise _denied("--jobs requires a positive integer no larger than 1024")
    elif name == "--message-format":
        parts = value.split(",")
        if not all(p in MESSAGE_FORMATS or p.startswith("json") for p in parts):
            raise _denied("--message-format has an unsupported value")
    elif name == "--features":
        parts = [p for p in re.split(r"[,\s]+", value) if p]
        if not parts or not all(re.fullmatch(r"[A-Za-z0-9_][A-Za-z0-9_+.:-]*", p) for p in parts):
            raise _denied("--features has an invalid value")
    elif name in ("--package", "--exclude"):
        if NAME.fullmatch(value) is None:
            raise _denied(f"{name} requires a package name")
    elif name in ("--bin", "--example", "--test", "--bench"):
        if FILE_NAME.fullmatch(value) is None:
            raise _denied(f"{name} requires a target name")
    elif name == "--crate-type":
        if re.fullmatch(r"[A-Za-z0-9_]+", value) is None:
            raise _denied("--crate-type has an invalid value")


def _flag_value(root, name, value, cwd, seen):
    if name in SINGLE_VALUE_FLAGS:
        if name in seen:
            raise _denied(f"{name} may be given only once")
        seen.add(name)
    _validate_value(root, name, value, cwd)


def _validate_flags(root, tokens, cwd):
    seen = set()
    i = 0
    while i < len(tokens):
        tok = tokens[i]
        if tok == "--":
            break
        if tok.startswith("--"):
            name, eq, val = tok.partition("=")
            if name == "--config":
                raise _denied("--config overrides are not permitted through the central queue; use workspace files")
            if name in BOOL_FLAGS:
                if eq:
                    raise _denied(f"{name} does not take a value")
                i += 1
                continue
            if name in OPT_VALUE_FLAGS:
                if eq and not val:
                    raise _denied(f"{name} requires a value after =")
                i += 1
                continue
            if name in VALUE_FLAGS:
                if eq:
                    if not val:
                        raise _denied(f"{name} requires a value")
                    _flag_value(root, name, val, cwd, seen)
                    i += 1
                else:
                    if i + 1 >= len(tokens) or tokens[i + 1] == "--" or tokens[i + 1].startswith("-"):
                        raise _denied(f"{name} requires a value")
                    _flag_value(root, name, tokens[i + 1], cwd, seen)
                    i += 2
                continue
            raise _denied(f"unknown cargo flag {name}; remove it or extend the central guard allowlist")
        if tok.startswith("-") and tok != "-":
            chars = tok[1:]
            j = 0
            consumed_next = False
            while j < len(chars):
                ch = chars[j]
                if ch == "Z":
                    raise _denied("-Z unstable overrides are not permitted through the central queue")
                if ch in SHORT_BOOL:
                    j += 1
                    continue
                if ch in SHORT_VALUE:
                    name = SHORT_VALUE[ch]
                    if j + 1 < len(chars):
                        value = chars[j + 1:]
                        if value.startswith("="):
                            value = value[1:]
                        if not value:
                            raise _denied(f"{name} requires a value")
                    else:
                        if i + 1 >= len(tokens) or tokens[i + 1] == "--" or tokens[i + 1].startswith("-"):
                            raise _denied(f"{name} requires a value")
                        value = tokens[i + 1]
                        consumed_next = True
                    _flag_value(root, name, value, cwd, seen)
                    j = len(chars)
                    break
                raise _denied(f"unknown cargo flag -{ch}; remove it or extend the central guard allowlist")
            i += 2 if consumed_next else 1
            continue
        i += 1


def _size_gib(value):
    m = re.fullmatch(r"(\d+(?:\.\d+)?)\s*([KMGT])?B?", value.strip(), re.IGNORECASE)
    if m is None:
        return None
    unit = (m.group(2) or "").upper()
    if unit == "K":
        return float(m.group(1)) / 1048576
    if unit == "M":
        return float(m.group(1)) / 1024
    if unit == "G":
        return float(m.group(1))
    if unit == "T":
        return float(m.group(1)) * 1024
    return float(m.group(1)) / GIB


def _pinned_channel(root):
    for rel in ("rust-toolchain.toml", "rust-toolchain"):
        path = root / rel
        st = _lstat(path)
        if st is None or not stat.S_ISREG(st.st_mode) or st.st_size > 65536:
            continue
        try:
            text = path.read_text(encoding="utf-8")
        except OSError:
            continue
        if rel.endswith(".toml"):
            m = re.search(r'^\s*channel\s*=\s*"([^"]+)"', text, re.MULTILINE)
            if m:
                return m.group(1)
        else:
            first = text.strip().splitlines()
            if first and first[0].strip():
                return first[0].strip()
    return None


def _validate_env(root, cwd):
    env = os.environ
    for key in TARGET_ENV:
        value = env.get(key)
        if value:
            resolved = _resolve_from(value, cwd)
            if _inside(resolved, root / "target"):
                continue
            shared = SHARED_SCCACHE_DIR.resolve()
            if key == "SCCACHE_DIR" and resolved == shared:
                continue
            if key == "SCCACHE_SERVER_UDS" and _inside(resolved, shared):
                continue
            raise _denied(f"{key} escapes the workspace target directory; unset it or point it under target/")
    for key in WRAPPER_ENV:
        value = env.get(key)
        if value and value.strip():
            toks = value.split()
            if len(toks) != 1 or pathlib.Path(toks[0]).name != "sccache":
                raise _denied(f"{key} override is not permitted through the central queue; only the bare sccache wrapper is allowed")
    rustc_env = env.get("RUSTC")
    if rustc_env and rustc_env.strip():
        toks = rustc_env.split()
        if len(toks) != 1 or pathlib.Path(toks[0]).name not in ("rustc", "sccache"):
            raise _denied("RUSTC override is not permitted through the central queue; unset it to use the pinned rustc or sccache")
    sport = env.get("SCCACHE_SERVER_PORT")
    if sport and (not sport.isdigit() or not 1 <= int(sport) <= 65535):
        raise _denied("SCCACHE_SERVER_PORT must be a numeric TCP port")
    marker = env.get("ERPX_CI_CARGO_PROFILE") or None
    if marker is not None and marker != "compact-v1":
        raise _denied("unknown ERPX_CI_CARGO_PROFILE; the only supported central profile is compact-v1")
    if marker == "compact-v1":
        for key in ("CARGO_INCREMENTAL", "CARGO_PROFILE_DEV_DEBUG", "CARGO_PROFILE_TEST_DEBUG"):
            if env.get(key) not in (None, "", "0"):
                raise _denied(f"{key} must be 0 with ERPX_CI_CARGO_PROFILE=compact-v1; unset it or set it to 0")
    inc = env.get("CARGO_INCREMENTAL")
    if inc and inc.lower() in ("1", "true"):
        raise _denied("CARGO_INCREMENTAL=1 is not permitted through the central queue; unset it or set it to 0")
    if inc and inc.lower() not in ("0", "false"):
        raise _denied("CARGO_INCREMENTAL must be 0")
    for key, value in env.items():
        m = re.fullmatch(r"CARGO_PROFILE_[A-Z0-9]+_(DEBUG|INCREMENTAL)", key)
        if m and value:
            if m.group(1) == "INCREMENTAL" and value.lower() in ("1", "true"):
                raise _denied(f"{key}=1 is not permitted through the central queue; unset it or set it to 0")
            allowed = ("0", "1", "2", "true", "false") if m.group(1) == "DEBUG" else ("0", "false")
            if value.lower() not in allowed:
                raise _denied(f"{key} has an invalid value")
    jobs = env.get("CARGO_BUILD_JOBS")
    if jobs and (not jobs.isdigit() or not 1 <= int(jobs) <= 1024):
        raise _denied("CARGO_BUILD_JOBS requires a positive integer no larger than 1024")
    lane = env.get("ERPX_BUILD_LANE") or None
    if lane is not None:
        if lane not in BUILD_LANE_JOBS:
            raise _denied("ERPX_BUILD_LANE must be one of writer, verify, ui, test")
        if jobs and int(jobs) > BUILD_LANE_JOBS[lane]:
            raise _denied(f"CARGO_BUILD_JOBS exceeds the {lane} lane budget of {BUILD_LANE_JOBS[lane]}")
    triple = env.get("CARGO_BUILD_TARGET")
    if triple and TRIPLE.fullmatch(triple) is None:
        raise _denied("CARGO_BUILD_TARGET requires a target triple")
    ssize = env.get("SCCACHE_CACHE_SIZE")
    if ssize:
        gib = _size_gib(ssize)
        if gib is None or gib <= 0 or gib > SCCACHE_MAX_GIB:
            raise _denied(f"SCCACHE_CACHE_SIZE must be a positive size no larger than {SCCACHE_MAX_GIB}G; central policy caps sccache")
    toolchain = env.get("RUSTUP_TOOLCHAIN")
    if toolchain:
        pinned = _pinned_channel(root)
        if pinned is not None and toolchain != pinned:
            raise _denied("RUSTUP_TOOLCHAIN override differs from the pinned toolchain; unset it to use rust-toolchain.toml")
    for key in RUSTFLAGS_ENV:
        value = env.get(key)
        if not value:
            continue
        toks = [t for t in re.split(r"[\s\x1f]+", value) if t]
        for idx, tok in enumerate(toks):
            if tok == "-Z" or tok.startswith("-Z") and len(tok) > 2:
                raise _denied(f"{key} unstable -Z overrides are not permitted through the central queue")
            if tok == "--config" or tok.startswith("--config="):
                raise _denied(f"{key} --config overrides are not permitted through the central queue")
            if "incremental" in tok and ("-C" in tok or tok.startswith("--codegen") or (idx > 0 and toks[idx - 1] in ("-C", "--codegen") and tok.startswith("incremental"))):
                raise _denied(f"{key} incremental codegen overrides are not permitted; the central profile disables incremental builds")
            if marker == "compact-v1" and ("debuginfo=" in tok or tok == "-g" or (tok in ("-C", "--codegen") and idx + 1 < len(toks) and toks[idx + 1].startswith("debuginfo="))):
                raise _denied(f"{key} debuginfo overrides conflict with compact-v1 debug=0")


def _check_disk(root, sub):
    try:
        free = shutil.disk_usage(root).free
    except OSError:
        raise _denied("cannot read free disk space through the central queue; check the workspace path and retry") from None
    if free < SSD_EMERG_GIB * GIB:
        raise _denied(f"less than {SSD_EMERG_GIB} GiB free disk (emergency floor); prune caches through cache:prune under the central queue lock, then retry")
    large = sub in LARGE_SUBS
    if large and free < SSD_CRIT_GIB * GIB:
        raise _denied(f"less than {SSD_CRIT_GIB} GiB free disk (critical floor) restricts large builds; prune caches through cache:prune under the central queue lock, then retry")
    state = _read_state(root)
    if state is None and large:
        raise _denied("recorded storage budget state is absent, invalid, or stale (over 24 hours); run cache:report through the central queue to refresh it, then retry")
    over_hard = []
    over_soft = []
    if state is not None:
        if state["rust_bytes"] > RUST_HARD_GIB * GIB:
            over_hard.append("Rust target including sccache")
        elif state["rust_bytes"] > RUST_SOFT_GIB * GIB:
            over_soft.append("Rust target including sccache")
        if state["scratch_bytes"] > SCRATCH_HARD_GIB * GIB:
            over_hard.append("disposable scratch")
        elif state["scratch_bytes"] > SCRATCH_SOFT_GIB * GIB:
            over_soft.append("disposable scratch")
        if state["next_bytes"] > NEXT_HARD_GIB * GIB:
            over_hard.append("Next.js caches")
        elif state["next_bytes"] > NEXT_SOFT_GIB * GIB:
            over_soft.append("Next.js caches")
        if state["sccache_bytes"] > SCCACHE_MAX_GIB * GIB:
            over_soft.append("sccache")
    if large and over_hard:
        raise _denied(f"recorded size exceeds the hard budget for {', '.join(over_hard)}; run cache:prune under the central queue lock, then retry")
    warnings = []
    if state is None:
        warnings.append("recorded storage budget state is absent, invalid, or stale (over 24 hours); hard-budget gate unavailable, run cache:report")
    if free < SSD_WARN_GIB * GIB:
        warnings.append(f"free disk {_gib(free)} is below the {SSD_WARN_GIB} GiB warning floor")
    if over_soft:
        warnings.append(f"recorded size is over the soft budget for {', '.join(over_soft)}")
    if warnings:
        print("storage_budget: warning: " + "; ".join(warnings), file=sys.stderr, flush=True)


def _cargo_subcommand(root, args, cwd):
    i = 0
    while i < len(args):
        tok = args[i]
        if tok.startswith("+"):
            raise _denied("toolchain override (cargo +toolchain) is not permitted; use the pinned rust-toolchain.toml toolchain")
        if tok in ("-h", "--help", "-V", "--version"):
            return None, i
        if tok == "--config" or tok.startswith("--config="):
            raise _denied("--config overrides are not permitted through the central queue; use workspace files")
        if tok == "-Z" or tok.startswith("-Z"):
            raise _denied("-Z unstable overrides are not permitted through the central queue")
        if tok == "--target-dir":
            if i + 1 >= len(args):
                raise _denied("--target-dir requires a value")
            _check_target_dir(root, args[i + 1], cwd)
            i += 2
            continue
        if tok.startswith("--target-dir="):
            _check_target_dir(root, tok.split("=", 1)[1], cwd)
            i += 1
            continue
        if tok == "--color":
            if i + 1 >= len(args):
                raise _denied("--color requires a value")
            _validate_value(root, "--color", args[i + 1], cwd)
            i += 2
            continue
        if tok.startswith("--color="):
            _validate_value(root, "--color", tok.split("=", 1)[1], cwd)
            i += 1
            continue
        if tok in ("-v", "--verbose", "-q", "--quiet", "--locked", "--frozen", "--offline"):
            i += 1
            continue
        if tok.startswith("-"):
            if re.fullmatch(r"-[vq]+", tok):
                i += 1
                continue
            raise _denied(f"unknown cargo flag {tok.split('=', 1)[0]} before the subcommand; remove it or extend the central guard allowlist")
        return tok, i
    return None, i


def _check_path_flags(root, args, cwd):
    i = 0
    while i < len(args):
        tok = args[i]
        matched = None
        for name in ("--manifest-path", "--target-dir"):
            if tok == name:
                if i + 1 >= len(args):
                    raise _denied(f"{name} requires a value")
                matched = (name, args[i + 1])
                i += 2
                break
            if tok.startswith(name + "="):
                matched = (name, tok.split("=", 1)[1])
                i += 1
                break
        if matched is not None:
            if matched[0] == "--manifest-path":
                _check_manifest(root, matched[1], cwd)
            else:
                _check_target_dir(root, matched[1], cwd)
            continue
        i += 1


def _guard_dx(root, args, cwd):
    for tok in args:
        if tok.startswith("-"):
            continue
        if tok == "serve":
            raise _denied("dx serve is not permitted through the central queue; use dx build through scripts/local/workspace_build.py")
        break
    i = 0
    while i < len(args):
        tok = args[i]
        if tok.startswith("+"):
            raise _denied("toolchain override is not permitted; use the pinned rust-toolchain.toml toolchain")
        if tok == "--config" or tok.startswith("--config=") or tok == "-Z" or tok.startswith("-Z"):
            raise _denied("config and unstable overrides are not permitted through the central queue")
        if tok == "--target-dir":
            if i + 1 >= len(args):
                raise _denied("--target-dir requires a value")
            _check_target_dir(root, args[i + 1], cwd)
            i += 2
            continue
        if tok.startswith("--target-dir="):
            _check_target_dir(root, tok.split("=", 1)[1], cwd)
        matched = None
        for name in ("--output", "--output-dir", "--out-dir"):
            if tok == name:
                if i + 1 >= len(args):
                    raise _denied(f"{name} requires a value")
                matched = (name, args[i + 1])
                break
            if tok.startswith(name + "="):
                matched = (name, tok.split("=", 1)[1])
                break
        if matched is not None:
            _check_target_dir(root, matched[1], cwd, name=matched[0])
        i += 1
    _validate_env(root, cwd)
    _check_disk(root, "build")


def guard_build(root: pathlib.Path, argv: list[str]) -> None:
    if not isinstance(argv, (list, tuple)) or not argv or any(not isinstance(t, str) or not t or "\x00" in t for t in argv):
        raise _denied("empty or invalid command; invoke builds through scripts/local/workspace_build.py")
    base = pathlib.Path(argv[0]).name
    args = list(argv[1:])
    if base == "sccache":
        if args and pathlib.Path(args[0]).name in ("cargo", "dx", "dioxus"):
            base = pathlib.Path(args[0]).name
            args = args[1:]
        elif args and pathlib.Path(args[0]).name == "rustc":
            raise _denied("sccache-wrapped rustc bypasses the central Cargo queue; invoke cargo through scripts/local/workspace_build.py")
        else:
            return None
    if base == "rustc":
        raise _denied("bare rustc bypasses the central Cargo queue; invoke cargo through scripts/local/workspace_build.py")
    if base in ("dx", "dioxus"):
        root_path = pathlib.Path(root).resolve()
        if not root_path.is_dir():
            raise _denied("workspace root not found; invoke builds through scripts/local/workspace_build.py")
        _guard_dx(root_path, args, pathlib.Path.cwd().resolve())
        return None
    if base != "cargo":
        return None
    root_path = pathlib.Path(root).resolve()
    if not root_path.is_dir():
        raise _denied("workspace root not found; invoke builds through scripts/local/workspace_build.py")
    cwd = pathlib.Path.cwd().resolve()
    sub, idx = _cargo_subcommand(root_path, args, cwd)
    if sub is None:
        return None
    if sub in ("fmt", "metadata", "help"):
        _check_path_flags(root_path, args[idx + 1:], cwd)
        return None
    if sub not in BUILD_SUBS:
        raise _denied(f"cargo {sub} is not permitted through the central queue; use cargo check, test, build, clippy, rustc, doc, or bench through scripts/local/workspace_build.py")
    locked = False
    for tok in args[idx + 1:]:
        if tok == "--":
            break
        if tok in ("--locked", "--frozen"):
            locked = True
    if not locked:
        raise _denied(f"cargo {sub} requires --locked or --frozen through the central queue; add --locked")
    _validate_flags(root_path, args[idx + 1:], cwd)
    _validate_env(root_path, cwd)
    _check_disk(root_path, sub)
    return None


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
