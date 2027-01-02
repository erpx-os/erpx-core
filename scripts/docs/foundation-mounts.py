import json
import re
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

BASE = "8a71c9fdb7338d0e65c97a2569d8c01348894b21"
ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "docs/status/foundation/mounts/inventory.json"
JOBS = "platform/composition/src/jobs.rs"
METHODS = ("get", "post", "put", "patch", "delete", "head", "options", "trace", "on")


def git(*args):
    r = subprocess.run(
        ["git", *args], cwd=ROOT, capture_output=True, text=True, check=False
    )
    if r.returncode not in (0, 1):
        raise SystemExit(f"git {' '.join(args)} failed: {r.stderr.strip()}")
    return r.stdout


def hits(pattern):
    out = git("grep", "-n", "-E", pattern, BASE, "--", "*.rs")
    rows = []
    for line in out.splitlines():
        parts = line.split(":", 3)
        if len(parts) == 4:
            rows.append((parts[1], int(parts[2]), parts[3]))
    return rows


def show(path):
    return git("show", f"{BASE}:{path}").splitlines()


def owner(path):
    p = path.split("/")
    if p[0] == "modules" and len(p) > 1:
        return p[1]
    if p[0] == "platform" and len(p) > 1:
        return f"platform/{p[1]}"
    return p[0]


def routes():
    by_file = defaultdict(list)
    for path, line, _ in hits(r"\.route\("):
        by_file[path].append(line)
    rows = []
    for path in sorted(by_file):
        lines = show(path)
        for ln in sorted(set(by_file[path])):
            win = (
                "\n".join(lines[ln - 1 : ln + 7])
                .split(".route(", 1)[1]
                .split(".route(", 1)[0]
            )
            m = re.match(r'\s*"([^"]*)"', win)
            literal = m.group(1) if m and m.group(1).startswith("/") else None
            tail = win[m.end() :] if m else win
            calls = [
                (a, b.strip())
                for a, b in re.findall(
                    r"\b(" + "|".join(METHODS) + r")\s*\(([^)]*)\)", tail
                )
            ]
            rows.append(
                {
                    "file": path,
                    "line": ln,
                    "owner": owner(path),
                    "path": literal,
                    "methods": [a for a, _ in calls],
                    "handlers": [b for _, b in calls if b],
                }
            )
    rows.sort(key=lambda r: (r["file"], r["line"]))
    return rows


def jobs():
    rows = []
    seen = set()

    def add(kind, path, line, symbol):
        key = (kind, path, line)
        if key not in seen:
            seen.add(key)
            rows.append(
                {
                    "kind": kind,
                    "file": path,
                    "line": line,
                    "owner": owner(path),
                    "symbol": symbol,
                }
            )

    for path, line, text in hits(r"::run[a-z_]*\("):
        if path == JOBS:
            m = re.search(r"([A-Za-z0-9_:]+)::(run[a-z_]*)\(", text)
            add("cycle", path, line, m.group(0)[:-1] if m else text.strip()[:80])

    for path, line, text in hits(r"pub (async )?fn run"):
        parts = path.split("/")
        if parts[:3] == ["platform", "composition", "src"] and "worker" in parts[-1]:
            m = re.search(r"fn (run[a-z_]*)", text)
            add("entrypoint", path, line, m.group(1) if m else text.strip()[:80])

    for path, line, text in hits(r"FOR UPDATE SKIP LOCKED"):
        add("claim", path, line, text.strip()[:80])

    rows.sort(key=lambda r: (r["file"], r["line"], r["kind"]))
    return rows


def main():
    rs = routes()
    js = jobs()
    for i, r in enumerate(rs, 1):
        r["test_id"] = f"MOUNT-R-{i:04d}"
        if r["path"] is None:
            r["expected"] = (
                "manual confirmation required: route path is not a literal at this source line"
            )
        elif r["methods"]:
            r["expected"] = (
                f"{','.join(r['methods'])} {r['path']} mounted; "
                "listed handlers reachable without a mount-level 404"
            )
        else:
            r["expected"] = (
                f"{r['path']} mount present; confirm method binding at this source line"
            )
    for i, r in enumerate(js, 1):
        r["test_id"] = f"MOUNT-J-{i:04d}"
        if r["kind"] == "cycle":
            r["expected"] = (
                f"{r['symbol']} invoked by the jobs cycle under its source-line gates; no implicit enablement"
            )
        elif r["kind"] == "entrypoint":
            r["expected"] = (
                f"{r['symbol']} is a worker entrypoint; composition cycles invoke it or it stays unmounted"
            )
        else:
            r["expected"] = (
                "single-claim lease via FOR UPDATE SKIP LOCKED; no double-claim under concurrency"
            )
    data = {
        "baseline": BASE,
        "source": "git grep/show at baseline, *.rs only; routes=.route( lines, jobs=cycle/entrypoint/claim lines in jobs.rs, composition worker files, FOR UPDATE SKIP LOCKED sites",
        "counts": {"routes": len(rs), "jobs": len(js)},
        "routes": rs,
        "jobs": js,
    }
    payload = json.dumps(data, ensure_ascii=False, indent=1) + "\n"
    if sys.argv[1:] == ["--check"]:
        if OUT.read_text(encoding="utf-8") != payload:
            raise SystemExit("Mount inventory is stale")
    elif not sys.argv[1:]:
        OUT.parent.mkdir(parents=True, exist_ok=True)
        OUT.write_text(payload, encoding="utf-8")
    else:
        raise SystemExit("Expected --check or no arguments")
    print(f"routes={len(rs)} jobs={len(js)} -> {OUT.relative_to(ROOT)}")


if __name__ == "__main__":
    sys.exit(main())
