import csv
import json
import tempfile
from importlib.util import module_from_spec, spec_from_file_location
from pathlib import Path

path = Path(__file__).resolve().with_name("foundation-coverage.py")
spec = spec_from_file_location("fc", path)
m = module_from_spec(spec)
spec.loader.exec_module(m)

HIST = {
    "M00": (5, 6),
    "P00": (4, 4),
    "P01": (6, 6),
    "P02": (8, 8),
    "P03": (1, 5),
    "P04": (1, 4),
    "P05": (18, 90),
    "P05-EXIT-NEXT": (0, 5),
    "P06": (0, 5),
    "P07": (0, 4),
    "P08": (0, 4),
}


def tasks(spec_counts):
    out = []
    for g, (done, total) in spec_counts.items():
        if g == "P05-EXIT-NEXT":
            pre = "P05-EXIT-NEXT-T"
        elif g == "P05":
            pre = "P05-P"
        else:
            pre = f"{g}-T"
        for i in range(1, total + 1):
            if i <= done:
                status = "done"
            elif g == "M00":
                status = "waived"
            else:
                status = "planned"
            out.append({"id": f"{pre}{i}", "status": status, "title": "x"})
    return out


hist = tasks(HIST)
r = m.weighted(hist)
assert r["overall"] == {"numerator": 26.6667, "denominator": 100, "pct": 26.67}
assert r["normalized"] == {"numerator": 20.5, "denominator": 93, "pct": 22.04}
assert r["raw"] == {"numerator": 34, "denominator": 131, "pct": 25.95}

empty = m.weighted([])
assert empty["overall"]["pct"] is None
assert empty["normalized"]["pct"] is None
assert empty["raw"]["pct"] is None
assert m.fmt(None) == "UNKNOWN"
assert m.fmt(0.0) == "0.00%"

c, removed = m.counts([("a", "passed"), ("a", "failed"), ("b", "unknown")])
assert removed == 1 and c["passed"] == 1 and c["failed"] == 0 and c["unknown"] == 1


def put(root, rel, text):
    p = root / rel
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_text(text, encoding="utf-8")


def put_csv(root, rel, header, rows_):
    p = root / rel
    p.parent.mkdir(parents=True, exist_ok=True)
    with open(p, "w", encoding="utf-8", newline="") as f:
        w = csv.writer(f, lineterminator="\n")
        w.writerow(header)
        w.writerows(rows_)


with tempfile.TemporaryDirectory() as td:
    root = Path(td)
    put(
        root,
        "queue.json",
        json.dumps(
            {
                "tasks": [
                    {"id": "P05-TEST-02", "title": "Standalone use", "status": "waived"},
                    {"id": "P05-TEST-03", "title": "Open in ERPX", "status": "done"},
                    {"id": "P02-AUTH", "title": "permission matrix", "status": "done"},
                    {"id": "P06-OFF", "title": "branch losing contact", "status": "planned"},
                    {"id": "P05-TEST-03", "title": "dup", "status": "planned"},
                ]
            }
        ),
    )
    ch = [
        "case_id",
        "source_id",
        "source_kind",
        "semantic_action",
        "file_kind",
        "permission_status",
        "candidate_disposition",
        "verification_status",
    ]
    put_csv(
        root,
        "trace/cases.csv",
        ch,
        [
            ["T-1", "L-1", "route", "api_route_handler", "route.ts", "pending_owner_review", "route_pending_owner_review", "not_verified"],
            ["T-2", "L-2", "route", "detail_view", "page.tsx", "pending_owner_review", "route_pending_owner_review", "failed"],
            ["T-1", "L-1", "route", "api_route_handler", "route.ts", "pending_owner_review", "route_pending_owner_review", "not_verified"],
        ],
    )
    put_csv(root, "trace/aliases.csv", ["alias_group_id", "member_count"], [["A-1", "3"]])
    put_csv(root, "inventory/routes.csv", ["source_id"], [["L-1"], ["L-2"]])
    put_csv(
        root,
        "inventory/background-candidates.csv",
        ["source_id", "assessment"],
        [["L-9", "likely_false_positive"], ["L-10", "still_needs_review"]],
    )
    put_csv(root, "intents/x.csv", ["case_id"], [["T-1"]])
    put_csv(
        root,
        "delivery/migration.csv",
        ["task", "owner", "baseline_status"],
        [["m1", "a", "blocked"], ["m2", "a", "failed"], ["m3", "a", "pending"], ["m4", "a", "done"]],
    )
    put(
        root,
        "mounts/inventory.json",
        json.dumps(
            {
                "routes": [
                    {"test_id": "MOUNT-R-0001", "path": "/a", "methods": ["get"], "handlers": ["read"]},
                    {"test_id": "MOUNT-R-0002", "path": "/a", "methods": ["get"], "handlers": ["read"]},
                ],
                "jobs": [{"test_id": "MOUNT-J-0001", "kind": "claim"}],
            }
        ),
    )
    rep = m.build(root)
    by = {d["dimension"]: d for d in rep["dimensions"]}
    rec = rep["reconciliation"]
    assert rec["queue_duplicate_ids_removed"] == 1
    assert rec["trace_duplicate_case_ids_removed"] == 1
    assert rec["mount_duplicates_removed"] == 1
    assert rec["trace_inventory_source_overlap"] == 2
    assert rec["intent_case_overlap"] == 1
    assert rec["alias_extra_memberships"] == 2
    assert rec["false_positive_candidates"] == 1
    assert by["standalone"]["deferred"] == 1 and by["standalone"]["pct"] == 0.0
    assert by["Shell"]["passed"] == 1 and by["Shell"]["pct"] == 100.0
    assert by["auth"]["passed"] == 1 and by["auth"]["pct"] == 100.0
    assert by["offline"]["pending"] == 1 and by["offline"]["pct"] is None
    assert by["offline"]["pct_label"] == "UNKNOWN"
    assert by["Axum API"]["unknown"] == 1 and by["Axum API"]["pct"] is None
    assert by["database"]["unknown"] == 1 and by["database"]["pct"] is None
    assert by["domain commands"]["unknown"] == 1
    assert by["domain queries"]["failed"] == 1
    assert by["workflows verified"]["unknown"] == 1
    assert by["workflows verified"]["failed"] == 1
    assert by["authorization"]["pending"] == 2 and by["authorization"]["pct"] == 0.0
    assert by["Next.js retirement"]["pending"] == 2
    assert by["data migration"]["blocked"] == 1
    assert by["data migration"]["failed"] == 1
    assert by["data migration"]["passed"] == 1
    assert by["data migration"]["pending"] == 1
    assert by["data migration"]["pct"] == 25.0
    assert by["Blitz"]["total"] == 0 and by["Blitz"]["pct"] is None
    assert by["security"]["total"] == 0 and by["security"]["pct"] is None
    assert any(u["dimension"] == "Blitz" for u in rep["unknowns"])
    assert any(u["dimension"] == "offline" for u in rep["unknowns"])

real = m.build()
assert [d["dimension"] for d in real["dimensions"]] == m.DIMS
assert len(m.DIMS) == 22
for d in real["dimensions"]:
    s = d["passed"] + d["failed"] + d["pending"] + d["deferred"] + d["blocked"] + d["unknown"]
    assert s == d["total"]
    if d["pct"] is None:
        assert d["pct_label"] == "UNKNOWN"
    else:
        assert d["pct_label"] == f"{d['pct']:.2f}%"
assert real["weighted"]["overall"]["denominator"] == 100
by_real = {d["dimension"]: d for d in real["dimensions"]}
assert by_real["Blitz"]["pct"] is None and by_real["security"]["pct"] is None
assert by_real["Axum API"]["pct"] is None and by_real["Axum API"]["unknown"] > 0
assert by_real["workflows verified"]["pct"] is None

print(
    f"PASS hist-009e6d813656 raw {r['raw']['numerator']}/{r['raw']['denominator']} "
    f"{r['raw']['pct']:.2f}% normalized {r['normalized']['numerator']}/{r['normalized']['denominator']} "
    f"{r['normalized']['pct']:.2f}% overall {r['overall']['numerator']}/{r['overall']['denominator']} "
    f"{r['overall']['pct']:.2f}% synthetic-ok real-dims={len(real['dimensions'])} unknown-ok"
)
