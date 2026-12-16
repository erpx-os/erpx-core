import csv
import json
import subprocess as sp
import sys
from pathlib import Path

BAD = ("axum", "sqlx")


def bad(n):
    return n in BAD or any(n.startswith(b + "-") for b in BAD)


def own(rel, name):
    p = rel.split("/")
    if p[0] == "modules" and len(p) > 2:
        return p[1], p[2]
    if p[0] == "platform" and len(p) > 2:
        return "/".join(p[:-1]), p[-1]
    if p[0] == "platform" and len(p) == 2:
        return rel, p[1]
    if p[0] in ("apps", "products") and len(p) > 1:
        return p[0] + "/" + p[1], p[2] if len(p) > 2 else p[1]
    return rel.rsplit("/", 1)[0] if "/" in rel else name, p[-1]


def is_ui(rel, name):
    return "ui" in rel.split("/") or name.endswith("-ui") or "dioxus" in name


def hits(ui, deps):
    seen = set()
    stack = list(deps.get(ui, ()))
    bads = set()
    while stack:
        n = stack.pop()
        if n in seen:
            continue
        seen.add(n)
        if bad(n):
            bads.add(n)
        stack.extend(deps.get(n, ()))
    return sorted(bads)


def test():
    deps = {"app-ui": {"mid"}, "mid": {"serde"}, "srv": {"sqlx"}}
    assert hits("app-ui", deps) == []
    deps2 = {"app-ui": {"srv"}, "srv": {"sqlx"}}
    assert hits("app-ui", deps2) == ["sqlx"]
    deps3 = {"app-ui": {"mid"}, "mid": {"axum-core"}}
    assert hits("app-ui", deps3) == ["axum-core"]
    assert own("modules/pos/server", "erpx-pos-server") == ("pos", "server")
    assert own("platform/runtime/server", "x")[0] == "platform/runtime"


def rows(repo):
    out = sp.check_output(
        [
            "cargo",
            "metadata",
            "--locked",
            "--no-deps",
            "--offline",
            "--format-version",
            "1",
        ],
        cwd=repo,
        text=True,
    )
    meta = json.loads(out)
    members = set(meta["workspace_members"])
    pkgs = [p for p in meta["packages"] if p["id"] in members]
    names = {p["name"] for p in pkgs}
    deps = {}
    local = {}
    for p in pkgs:
        ds = {d["name"] for d in p["dependencies"]}
        deps[p["name"]] = ds
        local[p["name"]] = ds & names
    users = {n: set() for n in names}
    for n, ds in local.items():
        for d in ds:
            users[d].add(n)
    made = []
    for p in pkgs:
        rel = str(Path(p["manifest_path"]).relative_to(repo))
        owner, layer = own(rel, p["name"])
        ui = is_ui(rel, p["name"])
        cfg = hits(p["name"], deps) if ui else []
        made.append(
            {
                "crate": p["name"],
                "manifest_path": rel,
                "owner": owner,
                "layer": layer,
                "is_ui": str(ui).lower(),
                "dependencies": ";".join(sorted(deps[p["name"]])),
                "local_consumers": ";".join(sorted(users[p["name"]])),
                "proposed_action": "keep",
                "rollback": "none_keep_revert_move_pr",
                "ui_forbidden_deps": ";".join(cfg),
            }
        )
    made.sort(key=lambda r: r["manifest_path"])
    return made


def main():
    test()
    repo = Path(__file__).resolve().parents[2]
    dest = repo / "docs/status/foundation/delivery/crates.csv"
    if sys.argv[1:] not in ([], ["--check"]):
        raise SystemExit("Expected --check or no arguments")
    check = "--check" in sys.argv
    data = rows(repo)
    bad_ui = [r["crate"] for r in data if r["ui_forbidden_deps"]]
    if bad_ui:
        raise ValueError("UI graph has forbidden deps: " + ",".join(sorted(bad_ui)))
    field = list(data[0]) if data else []
    if check:
        with dest.open(encoding="utf-8", newline="") as f:
            old = list(csv.DictReader(f))
        if old != data:
            raise ValueError("crates.csv differs from Cargo metadata")
    else:
        dest.parent.mkdir(parents=True, exist_ok=True)
        with dest.open("w", encoding="utf-8", newline="") as f:
            w = csv.DictWriter(f, fieldnames=field, lineterminator="\n")
            w.writeheader()
            w.writerows(data)
    ui_n = sum(r["is_ui"] == "true" for r in data)
    print(
        f"members={len(data)} ui_crates={ui_n} ui_exists={ui_n > 0} ui_forbidden=0 dest={dest}"
    )


if __name__ == "__main__":
    main()
