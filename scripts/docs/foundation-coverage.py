import argparse
import csv
import json
import re
from collections import Counter
from importlib.util import module_from_spec, spec_from_file_location
from pathlib import Path

spec = spec_from_file_location(
    "fp", Path(__file__).resolve().with_name("foundation-progress.py")
)
prog = module_from_spec(spec)
spec.loader.exec_module(prog)

ROOT = Path(__file__).resolve().parents[2] / "docs/status/foundation"
BUCKETS = ["passed", "failed", "pending", "deferred", "blocked", "unknown"]
DIMS = [
    "backend",
    "Axum API",
    "domain commands",
    "domain queries",
    "database",
    "Dioxus frontend",
    "Blitz",
    "Web",
    "macOS",
    "standalone",
    "Shell",
    "auth",
    "authorization",
    "offline",
    "LAN",
    "multi-server",
    "workflows implemented",
    "workflows verified",
    "data migration",
    "Next.js retirement",
    "security",
    "release readiness",
]
COMP = {
    "standalone",
    "Shell",
    "auth",
    "authorization",
    "data migration",
    "Next.js retirement",
}
QMAP = {
    "done": "passed",
    "waived": "deferred",
    "blocked": "blocked",
    "planned": "pending",
    "in_progress": "pending",
    "review": "pending",
}
MMAP = {
    "done": "passed",
    "complete": "passed",
    "passed": "passed",
    "verified": "passed",
    "failed": "failed",
    "blocked": "blocked",
    "pending": "pending",
    "deferred": "deferred",
    "waived": "deferred",
}
SUBS = ["trace", "inventory", "mounts", "intents", "delivery"]


def pct(passed, known):
    if known <= 0:
        return None
    return round(passed * 100 / known, 2)


def fmt(v):
    return "UNKNOWN" if v is None else f"{v:.2f}%"


def counts(obs):
    seen = set()
    out = {b: 0 for b in BUCKETS}
    removed = 0
    for key, bucket in obs:
        if key in seen:
            removed += 1
            continue
        seen.add(key)
        out[bucket if bucket in out else "unknown"] += 1
    return out, removed


def rows(path):
    if not path.is_file():
        return []
    with path.open(encoding="utf-8", newline="") as f:
        return list(csv.DictReader(f))


def jload(path):
    if not path.is_file():
        return {}
    return json.loads(path.read_text(encoding="utf-8"))


def dedup(items, key):
    seen = set()
    out = []
    removed = 0
    for item in items:
        k = item.get(key, "")
        if k and k in seen:
            removed += 1
            continue
        if k:
            seen.add(k)
        out.append(item)
    return out, removed


def vbucket(v):
    v = (v or "").strip().lower()
    if v in {"verified", "passed", "done", "complete"}:
        return "passed"
    if v == "failed":
        return "failed"
    if v == "blocked":
        return "blocked"
    if v == "deferred" or v == "waived":
        return "deferred"
    return "unknown"


def pbucket(v):
    v = (v or "").strip().lower()
    if v in {"approved", "verified", "passed", "done"}:
        return "passed"
    if "pending" in v:
        return "pending"
    return vbucket(v)


def mbucket(v):
    return MMAP.get((v or "").strip().lower(), "unknown")


def load(root):
    found = []
    if (root / "queue.json").is_file():
        found.append("queue.json")
    for sub in SUBS:
        base = root / sub
        if base.is_dir():
            for p in sorted(base.rglob("*")):
                if p.is_file() and p.suffix in {".csv", ".json"}:
                    found.append(str(p.relative_to(root)))
    queue = jload(root / "queue.json")
    tasks, qdup = dedup(queue.get("tasks", []), "id")
    cases, cdup = dedup(rows(root / "trace/cases.csv"), "case_id")
    inv_routes = rows(root / "inventory/routes.csv")
    inv_bg = rows(root / "inventory/background-candidates.csv")
    aliases = rows(root / "trace/aliases.csv")
    migration = rows(root / "delivery/migration.csv")
    mounts = jload(root / "mounts/inventory.json")
    summary = jload(root / "trace/summary.json")
    intents = set()
    for p in sorted((root / "intents").glob("*.csv")) if (root / "intents").is_dir() else []:
        for r in rows(p):
            if r.get("case_id"):
                intents.add(r["case_id"])
    mroutes = mounts.get("routes", []) if isinstance(mounts, dict) else []
    mjobs = mounts.get("jobs", []) if isinstance(mounts, dict) else []
    seen = set()
    droutes = []
    for r in mroutes:
        k = (
            tuple(sorted(r.get("methods") or [])),
            r.get("path", ""),
            tuple(r.get("handlers") or []),
        )
        if k in seen:
            continue
        seen.add(k)
        droutes.append(r)
    trace_src = {(c.get("source_id") or "") for c in cases} - {""}
    inv_src = {(r.get("source_id") or "") for r in inv_routes + inv_bg} - {""}
    members = sum(int(a.get("member_count") or 0) for a in aliases)
    recon = {
        "queue_tasks": len(tasks),
        "queue_duplicate_ids_removed": qdup,
        "trace_cases": len(cases),
        "trace_duplicate_case_ids_removed": cdup,
        "inventory_routes": len(inv_routes),
        "background_candidates": len(inv_bg),
        "trace_inventory_source_overlap": len(trace_src & inv_src),
        "intent_case_overlap": len(intents & {(c.get("case_id") or "") for c in cases}),
        "mount_routes_raw": len(mroutes),
        "mount_routes_deduped": len(droutes),
        "mount_duplicates_removed": len(mroutes) - len(droutes),
        "mount_jobs": len(mjobs),
        "alias_groups": len(aliases),
        "alias_member_cases": members,
        "alias_extra_memberships": members - len(aliases),
        "false_positive_candidates": sum(
            1 for r in inv_bg if (r.get("assessment") or "") == "likely_false_positive"
        ),
        "migration_rows": len(migration),
    }
    mismatch = []
    if summary:
        want = {
            "routes": len([c for c in cases if c.get("source_kind") == "route"]),
            "background_candidates": len(inv_bg),
            "alias_groups": len(aliases),
        }
        for k, v in want.items():
            if summary.get(k) is not None and summary.get(k) != v:
                mismatch.append(f"{k}:{summary.get(k)}!={v}")
        if summary.get("cases") is not None and summary.get("cases") != len(cases):
            mismatch.append(f"cases:{summary.get('cases')}!={len(cases)}")
        recon["summary_mismatch"] = mismatch
    data = {
        "tasks": tasks,
        "cases": cases,
        "migration": migration,
        "mroutes": droutes,
        "mjobs": mjobs,
        "aliases": aliases,
    }
    return data, sorted(found), recon, mismatch


def qobs(tasks, pred):
    return [
        (t.get("id", ""), QMAP.get(t.get("status", ""), "unknown"))
        for t in tasks
        if pred(t)
    ]


def tobs(cases, pred, bucket):
    return [
        ((c.get("case_id") or c.get("source_id") or ""), bucket(c))
        for c in cases
        if pred(c)
    ]


def dims(data):
    tasks, cases = data["tasks"], data["cases"]
    mroutes, mjobs = data["mroutes"], data["mjobs"]
    mig = data["migration"]
    mount_all = [(f"R{i}:{r.get('test_id','')}:{r.get('path','')}", "unknown") for i, r in enumerate(mroutes)]
    mount_all += [(f"J{j.get('test_id','')}", "unknown") for j in mjobs]
    spec = {
        "backend": mount_all,
        "Axum API": [
            (f"{r.get('test_id','')}:{r.get('path','')}", "unknown") for r in mroutes
        ],
        "domain commands": tobs(
            cases,
            lambda c: c.get("semantic_action") in {"api_route_handler", "create_view"},
            lambda c: vbucket(c.get("verification_status")),
        ),
        "domain queries": tobs(
            cases,
            lambda c: c.get("semantic_action")
            in {"detail_view", "list_or_index_view", "settings_view", "record_view"},
            lambda c: vbucket(c.get("verification_status")),
        ),
        "database": [
            (f"J{j.get('test_id','')}", "unknown")
            for j in mjobs
            if j.get("kind") == "claim"
        ],
        "Dioxus frontend": tobs(
            cases,
            lambda c: c.get("file_kind") in {"page.tsx", "layout.tsx"},
            lambda c: vbucket(c.get("verification_status")),
        ),
        "Blitz": [],
        "Web": [],
        "macOS": [],
        "standalone": qobs(
            tasks, lambda t: re.fullmatch(r"P05-(?!EXIT).+-02", t.get("id", ""))
        ),
        "Shell": qobs(
            tasks,
            lambda t: t.get("id") == "P04-SHELL"
            or re.fullmatch(r"P05-(?!EXIT).+-03", t.get("id", "")),
        ),
        "auth": qobs(
            tasks,
            lambda t: re.search(
                r"\b(auth|login|sso)\b",
                ((t.get("id", "") + " " + t.get("title", "")).lower()),
            ),
        ),
        "authorization": tobs(
            cases, lambda c: True, lambda c: pbucket(c.get("permission_status"))
        ),
        "offline": qobs(tasks, lambda t: t.get("id") == "P06-OFF"),
        "LAN": qobs(tasks, lambda t: t.get("id") == "P04-LOCAL"),
        "multi-server": qobs(tasks, lambda t: (t.get("id") or "").startswith("P06-")),
        "workflows implemented": [
            (f"J{j.get('test_id','')}", "unknown") for j in mjobs
        ],
        "workflows verified": tobs(
            cases, lambda c: True, lambda c: vbucket(c.get("verification_status"))
        ),
        "data migration": [
            (
                f"{r.get('task','')}|{r.get('owner','')}|{i}",
                mbucket(r.get("baseline_status")),
            )
            for i, r in enumerate(mig)
        ],
        "Next.js retirement": tobs(
            cases,
            lambda c: c.get("source_kind") == "route",
            lambda c: pbucket(c.get("candidate_disposition")),
        ),
        "security": [],
        "release readiness": qobs(
            tasks, lambda t: (t.get("id") or "").startswith("P08-")
        ),
    }
    return spec


def build(root=None):
    root = Path(root) if root else ROOT
    data, found, recon, mismatch = load(root)
    spec = dims(data)
    out = []
    unknowns = []
    for name in DIMS:
        c, _ = counts(spec.get(name, []))
        total = sum(c.values())
        known = total - c["unknown"]
        ok = name in COMP and total > 0 and known > 0
        v = pct(c["passed"], known) if ok else None
        out.append(
            {
                "dimension": name,
                "passed": c["passed"],
                "failed": c["failed"],
                "pending": c["pending"],
                "deferred": c["deferred"],
                "blocked": c["blocked"],
                "unknown": c["unknown"],
                "total": total,
                "pct": v,
                "pct_label": fmt(v),
            }
        )
        if v is None:
            if total == 0:
                reason = "no_defensible_denominator_in_registers"
            elif c["unknown"] == total:
                reason = "unverified_register"
            else:
                reason = "task_list_is_not_coverage_denominator"
            unknowns.append({"dimension": name, "reason": reason})
    for m in mismatch:
        unknowns.append({"dimension": "trace summary", "reason": f"count_mismatch:{m}"})
    w = prog.calc(prog.tally(data["tasks"]))
    return {
        "discovered": found,
        "reconciliation": recon,
        "weighted": {
            "overall": w["overall"],
            "normalized": w["normalized"],
            "raw": w["raw"],
        },
        "dimensions": out,
        "unknowns": unknowns,
    }


def weighted(tasks):
    return prog.calc(prog.tally(tasks))


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("--json", action="store_true")
    ap.add_argument("--root")
    args = ap.parse_args()
    rep = build(args.root)
    if args.json:
        print(json.dumps(rep, indent=2))
        raise SystemExit(0)
    w = rep["weighted"]
    print(
        f"weighted overall {prog.pct(w['overall']['pct'])} "
        f"({w['overall']['numerator']}/{w['overall']['denominator']}) "
        f"normalized {prog.pct(w['normalized']['pct'])} "
        f"({w['normalized']['numerator']}/{w['normalized']['denominator']}) "
        f"raw {prog.pct(w['raw']['pct'])} "
        f"({w['raw']['numerator']}/{w['raw']['denominator']})"
    )
    for k in sorted(rep["reconciliation"]):
        print(f"reconciliation {k}={rep['reconciliation'][k]}")
    for d in rep["dimensions"]:
        print(
            f"{d['dimension']} passed={d['passed']} failed={d['failed']} "
            f"pending={d['pending']} deferred={d['deferred']} blocked={d['blocked']} "
            f"unknown={d['unknown']} total={d['total']} pct={d['pct_label']}"
        )
    for u in rep["unknowns"]:
        print(f"unknown {u['dimension']}: {u['reason']}")
    print(f"discovered {len(rep['discovered'])} registers")
