import argparse
import json
import subprocess
import sys
import time

OWNER = "erpx-os"
NUMBER = "1"
PROJECT = "PVT_kwDOFgrVLM4BwM5j"
PAGE = 100
QUERY = """
query($owner:String!,$number:Int!,$cursor:String){
  organization(login:$owner){
    projectV2(number:$number){
      items(first:PAGE,after:$cursor){
        totalCount
        pageInfo{hasNextPage endCursor}
        nodes{
          id
          fieldValues(first:50){
            nodes{
              ... on ProjectV2ItemFieldValueCommon{field{... on ProjectV2FieldCommon{name}}}
              ... on ProjectV2ItemFieldSingleSelectValue{name}
              ... on ProjectV2ItemFieldTextValue{text}
              ... on ProjectV2ItemFieldDateValue{date}
              ... on ProjectV2ItemFieldNumberValue{number}
              ... on ProjectV2ItemFieldIterationValue{title}
              ... on ProjectV2ItemFieldLabelValue{labels(first:20){nodes{name}}}
              ... on ProjectV2ItemFieldRepositoryValue{repository{nameWithOwner url}}
              ... on ProjectV2ItemFieldMilestoneValue{milestone{title description dueOn}}
            }
          }
          content{
            __typename
            ... on Issue{title body number url repository{nameWithOwner url} labels(first:20){nodes{name}} milestone{title description dueOn}}
            ... on PullRequest{title body number url repository{nameWithOwner url} labels(first:20){nodes{name}} milestone{title description dueOn}}
            ... on DraftIssue{title body}
          }
        }
      }
    }
  }
}
""".replace("PAGE", str(PAGE))


def gh(*args):
    return subprocess.check_output(["gh", "project", *args], text=True)


def _rl(text):
    text = (text or "").lower()
    return "rate limit" in text or "rate_limited" in text or "rate-limited" in text


def _ms(value):
    return {"description": value.get("description") or "", "dueOn": value.get("dueOn") or "", "title": value.get("title")}


def _row(node):
    row = {"id": node["id"]}
    for value in node.get("fieldValues", {}).get("nodes", []):
        name = (value.get("field") or {}).get("name")
        if not name:
            if "labels" in value:
                row["labels"] = [label["name"] for label in value["labels"]["nodes"]]
            elif value.get("repository"):
                row["repository"] = value["repository"]["url"]
            elif value.get("milestone"):
                row["milestone"] = _ms(value["milestone"])
            continue
        for key in ("name", "text", "date", "number", "title"):
            if key in value:
                row[name[:1].lower() + name[1:]] = value[key]
                break
    content = node.get("content") or {}
    if content:
        item = {"type": content.get("__typename")}
        for key in ("body", "number", "title", "url"):
            if key in content:
                item[key] = content[key]
        if content.get("repository"):
            item["repository"] = content["repository"]["url"]
            row["repository"] = content["repository"]["url"]
        if isinstance(content.get("labels"), dict):
            row["labels"] = [label["name"] for label in content["labels"]["nodes"]]
        if content.get("milestone"):
            row["milestone"] = _ms(content["milestone"])
        if content.get("title"):
            row["title"] = content["title"]
        row["content"] = {key: value for key, value in item.items() if value is not None}
    return row


def _page(cursor):
    for attempt in range(3):
        args = ["gh", "api", "graphql", "-f", f"query={QUERY}", "-F", f"owner={OWNER}", "-F", f"number={NUMBER}"]
        if cursor:
            args += ["-F", f"cursor={cursor}"]
        proc = subprocess.run(args, capture_output=True, text=True)
        try:
            data = json.loads(proc.stdout) if proc.stdout.strip() else {}
        except json.JSONDecodeError:
            data = {}
        if proc.returncode == 0 and not data.get("errors"):
            try:
                return data["data"]["organization"]["projectV2"]["items"]
            except (KeyError, TypeError):
                break
        if _rl(proc.stderr + json.dumps(data.get("errors") or [])) and attempt < 2:
            time.sleep(2 * 2 ** attempt)
            continue
        break
    raise SystemExit("Incomplete project response. GraphQL pagination failed. Check access and retry later.")


def _fallback():
    rows, seen, cursor, prev, total = [], set(), None, None, None
    while True:
        items = _page(cursor)
        if total is None:
            total = items["totalCount"]
        elif items["totalCount"] != total:
            raise SystemExit("Incomplete project response. Check access and pagination.")
        for node in items["nodes"]:
            row = _row(node)
            rows.append(row)
            seen.add(row["id"])
        if not items["pageInfo"]["hasNextPage"]:
            break
        cursor = items["pageInfo"]["endCursor"]
        if not cursor or cursor == prev or len(rows) >= total:
            raise SystemExit("Incomplete project response. Check access and pagination.")
        prev = cursor
    if len(rows) != total or len(seen) != len(rows):
        raise SystemExit("Incomplete project response. Check access and pagination.")
    return rows


def read_board():
    proc = subprocess.run(["gh", "project", "item-list", NUMBER, "--owner", OWNER, "--format", "json", "--limit", "1000"],
                          capture_output=True, text=True)
    if proc.returncode:
        if _rl(proc.stderr + proc.stdout):
            return _fallback()
        if proc.stderr:
            sys.stderr.write(proc.stderr)
        raise subprocess.CalledProcessError(proc.returncode, proc.args, output=proc.stdout, stderr=proc.stderr)
    data = json.loads(proc.stdout)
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
