import argparse
import csv
import io
import json
import re
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2] / "docs/status/foundation"
PHASES = ["M00", *(f"P0{i}" for i in range(9))]
STATES = {"planned", "in_progress", "blocked", "review", "done", "waived"}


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
    args = parser.parse_args()
    records = json.loads((ROOT / "queue.json").read_text())["tasks"]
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
    print(f"{len(records)} tasks, handoff and collision checks passed")
