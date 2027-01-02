import collections
import csv
import hashlib
import json
import re
import subprocess as sp
import sys
import tomllib
from pathlib import Path


def scan(repo, ref, dest):
    def git(*args):
        return sp.check_output(["git", "-C", str(repo), *args], text=True)

    if (
        not re.fullmatch("[a-f0-9]{40}", ref)
        or git("rev-parse", "--verify", ref + "^{commit}").strip() != ref
    ):
        raise ValueError("Supply a verified full commit ID")
    dest = Path(dest)
    dest.mkdir(parents=True, exist_ok=False)
    files = set(git("ls-tree", "-r", "--name-only", ref).splitlines())

    def show(path):
        return git("show", ref + ":" + path)

    reg = show("platform/contracts/src/product-registry.ts")
    products = {
        k: json.loads(v)
        for k, v in re.findall(r'\{ id: "([a-z-]+)",.*?modules: (\[[^\]]*\])', reg)
    }
    if not products:
        raise ValueError(
            "No legacy products found. Inspect the registry before mapping."
        )
    product_aliases = {
        "launcher": "apps",
        "booking": "customer",
        "portal": "customer",
        "legal-portal": "customer",
        "forms": "customer",
        "admin": "core-review",
    }

    def route_target(app, path):
        if app == "admin" and "/technology/" in path:
            return "it"
        if app == "sales" and any(
            s in path for s in ("/prospects", "/pipeline", "/leads")
        ):
            return "crm"
        return product_aliases.get(app, app)

    def write(name, header, rows):
        with (dest / name).open("w", encoding="utf-8", newline="") as f:
            w = csv.writer(f, lineterminator="\n")
            w.writerow(header)
            w.writerows(rows)

    def rid(path):
        return hashlib.sha256(path.encode()).hexdigest()[:14]

    rows = []
    hist = collections.Counter()
    by_app = collections.Counter()
    for path in sorted(files):
        m = re.fullmatch(
            r"apps/([^/]+)/src/app/(.*?)(page\.tsx|layout\.tsx|route\.ts)", path
        )
        if not m or (m[2] and not m[2].endswith("/")):
            continue
        app, rel, kind = m.groups()
        key = route_target(app, path)
        slot = "/".join(s for s in rel.split("/") if s.startswith("@"))
        rows.append(
            [
                "L-" + rid(path),
                app,
                kind,
                path,
                slot,
                key,
                "pending_owner_review",
                "",
                "",
                "",
                "",
                "",
                "",
                "",
            ]
        )
        hist[kind] += 1
        by_app[app] += 1
    write(
        "routes.csv",
        [
            "source_id",
            "legacy_app",
            "file_kind",
            "source_path",
            "parallel_slot",
            "review_lane_hint",
            "assessment",
            "verified_owner",
            "permission",
            "business_outcome",
            "target_path",
            "test_id",
            "evidence",
            "reason_if_retired",
        ],
        rows,
    )
    jobs = []
    for path in sorted(files):
        if (
            path.startswith(("platform/", "modules/", "apps/"))
            and re.search(
                r"(?:^|/|_|-)(?:jobs?|outbox|workers?|schedulers?|cron|dispatcher)(?:/|\.|_|-)",
                path,
            )
            and path.endswith((".ts", ".rs", ".tsx"))
        ):
            jobs.append(["J-" + rid(path), path, "candidate_only", "", "", ""])
    write(
        "background-candidates.csv",
        [
            "source_id",
            "source_path",
            "assessment",
            "owner",
            "delivery_guarantee",
            "test_id",
        ],
        jobs,
    )
    owners = sorted({x.split("/")[1] for x in files if re.match(r"modules/[^/]+/", x)})
    owned = []
    for name in owners:
        base = "modules/" + name
        server = base + "/server/Cargo.toml"
        crate = (
            tomllib.loads(show(server))["package"]["name"] if server in files else ""
        )
        owned.append(
            [
                name,
                crate,
                server if crate else "",
                str(base + "/ui/Cargo.toml" in files).lower(),
                ",".join(k for k, v in products.items() if name.replace("-", "_") in v),
            ]
        )
    write(
        "owners.csv",
        [
            "owner_folder",
            "rust_crate",
            "server_manifest",
            "rust_ui_manifest_exists",
            "legacy_products_by_normalized_id",
        ],
        owned,
    )
    data = tomllib.loads(show("Cargo.toml"))["workspace"]
    names = [
        "axum",
        "tokio",
        "tower",
        "sqlx",
        "serde",
        "serde_json",
        "reqwest",
        "rustls",
        "tracing",
    ]
    deps = data["dependencies"]
    versions = {
        n: (deps[n]["version"] if isinstance(deps[n], dict) else deps[n]) for n in names
    }
    result = {
        "source_sha": ref,
        "scope": "Committed tree only. Input for review. No route equivalence or Rust completion certified.",
        "legacy_product_modules": products,
        "entry_files": dict(hist),
        "source_app_directories": dict(by_app),
        "background_candidates": len(jobs),
        "module_directories": len(owners),
        "owner_rust_manifests": sum(bool(row[1]) for row in owned),
        "cargo_members": len(data["members"]),
        "rust_toolchain": tomllib.loads(show("rust-toolchain.toml"))["toolchain"][
            "channel"
        ],
        "cargo_resolver": data["resolver"],
        "rust_edition": data["package"]["edition"],
        "workspace_versions": versions,
    }
    (dest / "source.json").write_text(
        json.dumps(result, indent=2, ensure_ascii=False) + "\n"
    )
    print(
        ref[:12],
        dict(hist),
        len(rows),
        "routes/layouts;",
        len(jobs),
        "job candidates;",
        len(owners),
        "module folders;",
        len(products),
        "products;",
        len(by_app),
        "app dirs",
    )


if __name__ == "__main__":
    if len(sys.argv) != 4:
        raise SystemExit("usage: python3 inventory.py REPO FULL_SHA NEW_OUTPUT_DIR")
    scan(*sys.argv[1:])
