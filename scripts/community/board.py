import argparse
import json
import subprocess

OWNER = "erpx-os"
NUMBER = "1"
PROJECT = "PVT_kwDOFgrVLM4BwM5j"


def gh(*args):
    return subprocess.check_output(["gh", "project", *args], text=True)


def read_board():
    data = json.loads(gh("item-list", NUMBER, "--owner", OWNER, "--format", "json", "--limit", "1000"))
    rows = data["items"]
    if len(rows) != data["totalCount"]:
        raise SystemExit("Incomplete project response. Check access and pagination.")
    return rows


def find(rows, key):
    matches = [row for row in rows if row.get("stable Task ID") == key]
    if len(matches) != 1:
        raise SystemExit(f"Expected a unique project item for {key}, found {len(matches)}")
    return matches[0]


def main():
    parser = argparse.ArgumentParser(description="Read ERPX Project 1 or update one reviewed status.")
    parser.add_argument("task", nargs="?")
    parser.add_argument("--expect")
    parser.add_argument("--set-status")
    args = parser.parse_args()
    if (args.expect or args.set_status) and not (args.task and args.expect and args.set_status):
        parser.error("A change requires a task ID, --expect and --set-status")
    rows = read_board()
    if not args.task:
        for row in rows:
            print(row.get("stable Task ID", "-"), row.get("status", "-"), row["title"], sep="\t")
        return
    item = find(rows, args.task)
    if args.set_status:
        fields = json.loads(gh("field-list", NUMBER, "--owner", OWNER, "--format", "json", "--limit", "100"))
        status = next(f for f in fields["fields"] if f["name"] == "Status")
        options = {o["name"]: o["id"] for o in status["options"]}
        if args.set_status not in options or item.get("status") != args.expect:
            raise SystemExit("Invalid transition or stale project state. Read the item again.")
        if args.expect != args.set_status:
            gh("item-edit", "--project-id", PROJECT, "--id", item["id"], "--field-id", status["id"],
               "--single-select-option-id", options[args.set_status])
            item = find(read_board(), args.task)
            if item.get("status") != args.set_status:
                raise SystemExit("Update could not be verified. Inspect the board before retrying.")
    print(json.dumps(item, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
