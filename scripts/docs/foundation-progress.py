import argparse
import csv
import io
import json
import re
import subprocess
from collections import Counter
from fractions import Fraction
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2] / "docs/status/foundation"
PHASES = ["M00", *(f"P0{i}" for i in range(9))]
STATES = {"planned", "in_progress", "blocked", "review", "done", "waived"}
WEIGHTS = {
    "M00": 5,
    "P00": 2,
    "P01": 3,
    "P02": 5,
    "P03": 15,
    "P04": 10,
    "P05": 35,
    "P05-EXIT-NEXT": 5,
    "P06": 10,
    "P07": 5,
    "P08": 5,
}
P1P8 = ["P01", "P02", "P03", "P04", "P05", "P05-EXIT-NEXT", "P06", "P07", "P08"]
FORMULA = (
    "overall = sum(weight_g * done_g / total_g) / sum(weight_g for total_g > 0) * 100; "
    "normalized = same over P01-P08 including P05-EXIT-NEXT; "
    "raw = done / total over P01-P08 including P05-EXIT-NEXT * 100; "
    "only status done earns credit; waived counts in total_g; "
    "P05-EXIT-NEXT tasks are excluded from the P05 product total_g"
)


def validate(tasks):
    ids = set()
    claims = {}
    for task in tasks:
        key, state = task["id"], task["status"]
        if not re.fullmatch(r"(M00|P0[0-8])(-[A-Z0-9]+)+", key) or key in ids:
            raise ValueError(key)
        ids.add(key)
        if state not in STATES or not task["title"].strip():
            raise ValueError(key)
        if state in {"done", "waived", "blocked", "review"}:
            path = (ROOT / task["evidence"]).resolve()
            if (
                not path.is_relative_to(ROOT)
                or not path.is_file()
                or not path.stat().st_size
            ):
                raise ValueError(key)
        if state == "in_progress":
            if not task.get("worker") or not task.get("resources"):
                raise ValueError(key)
            for resource in task["resources"]:
                if (
                    not re.fullmatch(r"[a-z0-9._-]+(/[a-z0-9._-]+)*", resource)
                    or ".." in resource
                ):
                    raise ValueError(resource)
                for other, holder in claims.items():
                    if (other + "/").startswith(resource + "/") or (
                        resource + "/"
                    ).startswith(other + "/"):
                        raise ValueError(f"{key} conflicts with {holder} on {resource}")
                claims[resource] = key
    if {key[:3] for key in ids} != set(PHASES):
        raise ValueError("Missing phase")


def outputs(tasks):
    validate(tasks)
    board = io.StringIO()
    writer = csv.writer(board, lineterminator="\n")
    writer.writerow(
        ["Phase", "Total", "Done", "Waived", "Blocked", "Review", "Active", "Planned"]
    )
    lines = [
        "# Foundation progress",
        "",
        "Generated from [queue.json](queue.json). Done counts reviewed phase deliverables. Waivers remain separate. Public contribution availability requires a separate review.",
        "",
        "| Phase | Done | Waived | Blocked | Active | Review | Planned |",
        "| --- | --- | --- | --- | --- | --- | --- |",
    ]
    details = []
    for phase in PHASES:
        group = [t for t in tasks if t["id"].startswith(phase)]
        c = Counter(t["status"] for t in group)
        writer.writerow(
            [
                phase,
                len(group),
                c["done"],
                c["waived"],
                c["blocked"],
                c["review"],
                c["in_progress"],
                c["planned"],
            ]
        )
        lines.append(
            f"| {phase} | {c['done']}/{len(group)} | {c['waived']} | {c['blocked']} | {c['in_progress']} | {c['review']} | {c['planned']} |"
        )
        details.extend(["", f"## {phase}", ""])
        for t in group:
            state = t["status"]
            label = f"[{state}]({t['evidence']})" if "evidence" in t else state
            details.append(
                f"- [{'x' if state == 'done' else ' '}] {t['id']} · {label} · {t['title']}"
            )
    return {
        "progress.md": "\n".join(lines + details) + "\n",
        "community.csv": board.getvalue(),
    }


def grp(task_id):
    if task_id.startswith("P05-EXIT"):
        return "P05-EXIT-NEXT"
    return task_id.split("-", 1)[0]


def tally(tasks):
    out = {
        g: {"done": 0, "total": 0, "waived": 0, "by": Counter()}
        for g in WEIGHTS
    }
    for task in tasks:
        g = grp(task["id"])
        if g not in out:
            continue
        row = out[g]
        row["total"] += 1
        row["by"][task["status"]] += 1
        if task["status"] == "done":
            row["done"] += 1
        if task["status"] == "waived":
            row["waived"] += 1
    for row in out.values():
        row["by"] = {s: row["by"][s] for s in sorted(row["by"])}
    return out


def calc(counts):
    groups = {}
    for g, w in WEIGHTS.items():
        row = counts.get(g, {"done": 0, "total": 0, "waived": 0, "by": {}})
        done, total = row["done"], row["total"]
        groups[g] = {
            "weight": w,
            "done": done,
            "total": total,
            "waived": row["waived"],
            "remaining": total - done,
            "by": row["by"],
            "pct": None if total == 0 else round(done * 100 / total, 2),
            "points": None if total == 0 else round(float(Fraction(w * done, total)), 4),
        }

    def weighted(names):
        num = sum(
            Fraction(WEIGHTS[g] * groups[g]["done"], groups[g]["total"])
            for g in names
            if groups[g]["total"] > 0
        )
        den = sum(WEIGHTS[g] for g in names if groups[g]["total"] > 0)
        return {
            "numerator": round(float(num), 4),
            "denominator": den,
            "pct": None if den == 0 else round(float(num * 100 / den), 2),
        }

    done = sum(groups[g]["done"] for g in P1P8)
    total = sum(groups[g]["total"] for g in P1P8)
    return {
        "weights": dict(WEIGHTS),
        "formula": FORMULA,
        "groups": groups,
        "overall": weighted(list(WEIGHTS)),
        "normalized": weighted(P1P8),
        "raw": {
            "numerator": done,
            "denominator": total,
            "pct": None if total == 0 else round(done * 100 / total, 2),
        },
    }


def sha():
    run = subprocess.run(
        ["git", "rev-parse", "HEAD"],
        cwd=Path(__file__).resolve().parents[2],
        capture_output=True,
        text=True,
    )
    return run.stdout.strip() if run.returncode == 0 else "UNKNOWN"


def pct(v):
    return "UNKNOWN" if v is None else f"{v:.2f}%"


def rehearse(tasks):
    first, second = [
        dict(t, status="in_progress", worker="A", resources=["modules/pos"])
        for t in tasks[:2]
    ]
    second.update(worker="B", resources=["modules/pos/server"])
    for conflict in [first, second]:
        try:
            validate([first, conflict, *tasks[2:]])
        except ValueError as error:
            if conflict is second and "conflicts" not in str(error):
                raise
        else:
            raise RuntimeError("Double claim accepted")
    first.update(status="review", evidence="README.md")
    validate([first, second, *tasks[2:]])


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--write", action="store_true")
    parser.add_argument("--json", action="store_true")
    args = parser.parse_args()
    queue = json.loads((ROOT / "queue.json").read_text())
    records = queue["tasks"]
    validate(records)
    if args.json:
        report = calc(tally(records))
        report["source_sha"] = sha()
        report["scope_version"] = queue["version"]
        report["baseline"] = queue.get("baseline", "UNKNOWN")
        print(json.dumps(report, indent=2))
        raise SystemExit(0)
    rehearse(records)
    for name, data in outputs(records).items():
        file = ROOT / name
        if args.write:
            file.write_text(data)
        elif file.read_text() != data:
            raise SystemExit(f"Stale {file}")
    for path in sorted(ROOT.rglob("*")):
        if path.suffix in {".md", ".json", ".csv"}:
            for number, line in enumerate(path.read_text().splitlines(), 1):
                if re.search(r"[\u0e00-\u0e7f]", line):
                    raise SystemExit(f"Expected English in {path}:{number}")
    report = calc(tally(records))
    print(
        f"weighted overall {pct(report['overall']['pct'])} "
        f"({report['overall']['numerator']}/{report['overall']['denominator']}) "
        f"normalized {pct(report['normalized']['pct'])} "
        f"({report['normalized']['numerator']}/{report['normalized']['denominator']}) "
        f"raw {pct(report['raw']['pct'])} "
        f"({report['raw']['numerator']}/{report['raw']['denominator']})"
    )
    print(f"{len(records)} tasks, handoff and collision checks passed")
