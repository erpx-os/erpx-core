import collections
import csv
import hashlib
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
INV = ROOT / "docs/status/foundation/inventory"
OUT = ROOT / "docs/status/foundation/trace"
ROUTES_H = [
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
]
BG_H = [
    "source_id",
    "source_path",
    "assessment",
    "owner",
    "delivery_guarantee",
    "test_id",
]
OWN_H = [
    "owner_folder",
    "rust_crate",
    "server_manifest",
    "rust_ui_manifest_exists",
    "legacy_products_by_normalized_id",
]
CASE_H = [
    "case_id",
    "source_id",
    "source_kind",
    "source_path",
    "legacy_app",
    "file_kind",
    "parallel_slot",
    "canonical_url_path",
    "review_owner_proposed",
    "rust_crates_proposed",
    "semantic_action",
    "semantic_basis",
    "permission_status",
    "expected_allow",
    "expected_deny",
    "expected_failure",
    "alias_group_id",
    "is_url_alias",
    "is_parallel_view",
    "mirror_group_id",
    "candidate_disposition",
    "verification_status",
    "signoff_status",
    "test_id",
]
ALIAS_H = [
    "alias_group_id",
    "canonical_url_path",
    "member_count",
    "case_ids",
    "source_paths",
    "legacy_apps",
    "parallel_slots",
    "file_kinds",
]


def digest(b):
    return hashlib.sha256(b).hexdigest()


def short_id(prefix, text):
    return prefix + "-" + digest(text.encode("utf-8"))[:12]


def read_csv(path, header):
    with path.open(encoding="utf-8", newline="") as f:
        rows = list(csv.reader(f))
    if not rows or rows[0] != header:
        raise ValueError(
            "Unexpected header in " + str(path) + ": " + repr(rows[0] if rows else None)
        )
    out = []
    for r in rows[1:]:
        if len(r) != len(header):
            raise ValueError("Bad column count in " + str(path) + ": " + repr(r))
        out.append(dict(zip(header, r)))
    return out


def lane_crates(lane, by_legacy, by_folder):
    if lane in by_folder:
        return [by_folder[lane]["rust_crate"]]
    if lane in ("core-review", "it", "customer", "account"):
        return []
    return sorted(by_legacy.get(lane, []))


def owner_crates(text, by_folder):
    crates = []
    for o in text.split(";"):
        o = o.strip()
        if not o:
            continue
        if o not in by_folder:
            raise ValueError("Unknown verified owner: " + o)
        crates.append(by_folder[o]["rust_crate"])
    return crates


def crates_for(owners, by_folder):
    crates = []
    for o in sorted(owners):
        if o not in by_folder:
            raise ValueError("Unknown evidence owner: " + o)
        crates.append(by_folder[o]["rust_crate"])
    return crates


def evidence_maps(routes):
    by_type = collections.defaultdict(set)
    by_token = collections.defaultdict(set)
    by_app = collections.defaultdict(list)
    for r in routes:
        vo = r["verified_owner"].strip()
        if not vo:
            continue
        owners = frozenset(o.strip() for o in vo.split(";") if o.strip())
        m = re.search(r"/records/([a-z0-9_]+)/", r["source_path"])
        if m:
            by_type[m.group(1)] |= owners
            by_token[m.group(1).split("_")[0]] |= owners
        _, url = route_url(r["source_path"])
        by_app[r["legacy_app"]].append(([s for s in url.split("/") if s], owners))
    return by_type, by_token, by_app


def evidence_crates(r, maps, by_folder):
    by_type, by_token, by_app = maps
    _, url = route_url(r["source_path"])
    segs = [s for s in url.split("/") if s]
    m = re.search(r"/records/([a-z0-9_]+)/", r["source_path"])
    if m and m.group(1) in by_type:
        return crates_for(by_type[m.group(1)], by_folder)
    if m and m.group(1).split("_")[0] in by_folder:
        return crates_for({m.group(1).split("_")[0]}, by_folder)
    rest = segs[1:] if segs[:1] == ["holdings"] else segs
    if rest[:1] == ["[holdingSlug]"]:
        rest = rest[1:]
    for tok in rest[:2]:
        if tok in ("records", "[holdingSlug]"):
            continue
        for c in [tok] + ([tok[:-1]] if tok.endswith("s") else []):
            if c in by_folder:
                return crates_for({c}, by_folder)
        if tok in by_token:
            return crates_for(by_token[tok], by_folder)
    entry = {
        ("admin", "/admin/launch"): "identity-access",
        ("admin", "/account/continue"): "work-projection",
        ("portal", "/customer-portal/[holdingSlug]/tickets"): "support",
        ("admin", "/admin/choose-work-role"): "identity-access",
        ("admin", "/provider"): "identity-access",
        ("admin", "/holdings/[holdingSlug]/administration/ai"): "agent",
        ("admin", "/holdings/[holdingSlug]/administration/notifications"): "collaboration",
        ("admin", "/holdings/[holdingSlug]/administration/pilot-features"): "pms",
        ("admin", "/holdings/[holdingSlug]/administration/stripe"): "pos",
        ("admin", "/holdings/[holdingSlug]/administration/usage"): "commercial",
        ("admin", "/holdings/[holdingSlug]/erpx-management"): "platform-administration",
        ("admin", "/holdings/[holdingSlug]/erpx-management/executive"): "platform-administration",
        ("admin", "/holdings/[holdingSlug]/erpx-management/usage"): "commercial",
        (
            "admin",
            "/holdings/[holdingSlug]/erpx-management/usage/records/usage_group/[id]/[recordSection]",
        ): "commercial",
        (
            "admin",
            "/holdings/[holdingSlug]/erpx-management/usage/records/usage_item/[id]/[recordSection]",
        ): "commercial",
        (
            "admin",
            "/holdings/[holdingSlug]/erpx-management/records/platform_provision/[id]/[recordSection]",
        ): "platform-administration",
    }
    if r["file_kind"] != "layout.tsx" and (r["legacy_app"], url) in entry:
        return crates_for({entry[(r["legacy_app"], url)]}, by_folder)
    best = 0
    for vs, _ in by_app.get(r["legacy_app"], []):
        n = 0
        while n < len(segs) and n < len(vs) and segs[n] == vs[n]:
            n += 1
        best = max(best, n)
    if best:
        sets = {
            vo for vs, vo in by_app.get(r["legacy_app"], []) if vs[:best] == segs[:best]
        }
        if len(sets) == 1:
            return crates_for(next(iter(sets)), by_folder)
    if (
        r["legacy_app"] == "account"
        and segs[:1]
        and segs[0]
        in ("login", "join", "signup", "forgot-password", "reset-password", "verify-email")
    ):
        return crates_for({"identity-access"}, by_folder)
    return []


def route_url(path):
    m = re.fullmatch(r"apps/([^/]+)/src/app/(.*)", path)
    if m:
        app, rest = m.group(1), m.group(2)
    else:
        m = re.fullmatch(r"platform/workplace/src/routes/(.*)", path)
        if m:
            app, rest = "workplace", m.group(1)
        else:
            m = re.fullmatch(r"(?:products|modules)/([^/]+)/ui/src/routes/(.*)", path)
            if not m:
                return "", ""
            app, rest = m.group(1), m.group(2)
    rel = rest.rsplit("/", 1)[0] if "/" in rest else ""
    segs = [s for s in rel.split("/") if s and not s.startswith("@")]
    return app, ("/" + "/".join(segs)) if segs else "/"


def route_action(kind, path):
    low = path.lower()
    if kind == "route.ts":
        return "api_route_handler", "file_kind_route_ts"
    if kind == "layout.tsx":
        return "layout_shell", "file_kind_layout_tsx"
    segs = [s for s in low.split("/") if s and not s.startswith("@")]
    joined = "/".join(segs)
    if re.search(r"/(new|create)(/|$)", joined) or joined.endswith("/new"):
        return "create_view", "segment_create"
    if "settings" in segs:
        return "settings_view", "segment_settings"
    if re.search(r"\[[a-z]+\]", joined) and re.search(
        r"\[[a-z]+\]", joined.replace("[holdingslug]", "")
    ):
        return "detail_view", "segment_dynamic_id"
    if "records" in segs or "record" in segs:
        return "record_view", "segment_records"
    return "list_or_index_view", "default_page_view"


def bg_action(path):
    low = path.lower()
    base = low.rsplit("/", 1)[-1]
    if base == "page.tsx":
        return "page_view_mirrored_as_route", "basename_page_tsx"
    if "contract" in base:
        return "contract_definition", "basename_contract"
    if "health" in base:
        return "health_or_readiness_check", "basename_health"
    if "startup" in base or "bootstrap" in base:
        return "worker_startup", "basename_startup"
    if any(
        k in low
        for k in (
            "worker",
            "job",
            "outbox",
            "dispatcher",
            "projector",
            "supervisor",
            "drain",
        )
    ):
        return "background_job_or_worker", "segment_job_keywords"
    if "/ui/" in low:
        return "ui_support", "path_ui_layer"
    return "background_candidate_unclassified", "default_background"


BG_DISPOSITIONS = {
    "likely_false_positive",
    "contract_only",
    "owner_reviewed_job",
    "still_needs_review",
}


def bg_disposition(assessment):
    if assessment not in BG_DISPOSITIONS:
        raise ValueError("Unknown background assessment: " + assessment)
    return assessment


def bg_owner(path, owners):
    parts = path.split("/")
    if parts[0] == "modules" and len(parts) > 1:
        return (
            parts[1]
            if parts[1] in owners
            else parts[1] + "_unregistered_pending_review"
        )
    if parts[0] == "platform" and len(parts) > 1:
        return "platform-" + parts[1] + "_pending_review"
    if parts[0] == "apps" and len(parts) > 1:
        return "lane_" + parts[1]
    return "unassigned_pending_review"


def mirror_key(path, owner):
    base = path.rsplit("/", 1)[-1]
    stem = re.sub(r"\.(tsx?|rs)$", "", base)
    stem = stem.lower().replace("_", "-")
    stem = re.sub(r"-(http|ui)$", "", stem)
    return owner + "|" + stem


def expected(action, kind):
    if action == "layout_shell":
        return (
            "shell_renders_for_authorized_holding_and_app",
            "unauthorized_actor_gets_no_shell_content",
            "layout_dependency_failure_surfaces_error_without_partial_render",
        )
    if action == "api_route_handler":
        return (
            "authorized_request_reaches_handler_and_commits_once",
            "unauthorized_or_wrong_holding_request_rejected_without_commit",
            "validation_or_dependency_failure_rolls_back_without_partial_commit",
        )
    if "background" in action or "worker" in action or "outbox" in action:
        return (
            "authorized_job_runs_once_and_records_delivery_state",
            "job_without_required_subject_or_scope_is_not_executed",
            "job_failure_retries_or_dead_letters_without_duplicate_effect",
        )
    return (
        "authorized_actor_views_or_acts_on_target_holding_resource",
        "unauthorized_or_wrong_holding_actor_denied",
        "load_or_validation_failure_shows_error_without_partial_commit",
    )


def review_intents(cases):
    routes = {c["case_id"]: c for c in cases if c["source_kind"] == "route"}
    header = ["case_id", "owner", "intent", "permission", "allow", "deny", "failure"]
    for file in sorted((OUT.parent / "intents").glob("*.csv")):
        for intent in read_csv(file, header):
            key = intent["case_id"]
            if key not in routes or not all(v.strip() for v in intent.values()):
                raise ValueError(f"Invalid or repeated case {key} in {file}")
            case = routes.pop(key)
            case["review_owner_proposed"] = intent["owner"]
            case["semantic_basis"] = f"intents/{file.name}#{key}"
            for outcome in ("allow", "deny", "failure"):
                case["expected_" + outcome] = f"{key}.{outcome}"
    if routes:
        raise ValueError(f"Missing intent for {next(iter(routes))}")


def build():
    routes = read_csv(INV / "routes.csv", ROUTES_H)
    bg = read_csv(INV / "background-candidates.csv", BG_H)
    owners = read_csv(INV / "owners.csv", OWN_H)
    source = json.loads((INV / "source.json").read_text(encoding="utf-8"))
    for name, rows in (("routes", routes), ("background", bg)):
        ids = [r["source_id"] for r in rows]
        paths = [r["source_path"] for r in rows]
        if len(set(ids)) != len(ids) or len(set(paths)) != len(paths):
            raise ValueError("Duplicate source_id or source_path in " + name)
    by_legacy = collections.defaultdict(list)
    by_folder = {}
    for o in owners:
        by_folder[o["owner_folder"]] = o
        for leg in [
            x.strip()
            for x in o["legacy_products_by_normalized_id"].split(",")
            if x.strip()
        ]:
            by_legacy[leg].append(o["rust_crate"])
    maps = evidence_maps(routes)
    url_groups = collections.defaultdict(list)
    for r in routes:
        _, url = route_url(r["source_path"])
        url_groups[url].append(r["source_path"])
    mirror_groups = collections.defaultdict(list)
    for r in bg:
        mirror_groups[
            mirror_key(r["source_path"], bg_owner(r["source_path"], by_folder))
        ].append(r["source_path"])
    cases = []
    for r in routes:
        _, url = route_url(r["source_path"])
        action, basis = route_action(r["file_kind"], r["source_path"])
        lane = r["review_lane_hint"] or "unassigned_pending_review"
        vo = r["verified_owner"].strip()
        crates = (
            owner_crates(vo, by_folder)
            if vo
            else lane_crates(lane, by_legacy, by_folder)
        )
        if not vo and not crates:
            crates = evidence_crates(r, maps, by_folder)
        ag = short_id("A", url) if len(url_groups[url]) > 1 else ""
        allow, deny, fail = expected(action, "route")
        cases.append(
            {
                "case_id": short_id("T", r["source_id"] + "|" + r["source_path"]),
                "source_id": r["source_id"],
                "source_kind": "route",
                "source_path": r["source_path"],
                "legacy_app": r["legacy_app"],
                "file_kind": r["file_kind"],
                "parallel_slot": r["parallel_slot"],
                "canonical_url_path": url,
                "review_owner_proposed": lane,
                "rust_crates_proposed": ";".join(crates)
                if crates
                else "unassigned_pending_review",
                "semantic_action": action,
                "semantic_basis": basis + ";heuristic_unverified",
                "permission_status": r["permission"]
                if r["permission"]
                else "pending_owner_review",
                "expected_allow": allow,
                "expected_deny": deny,
                "expected_failure": fail,
                "alias_group_id": ag,
                "is_url_alias": "true" if ag else "false",
                "is_parallel_view": "true" if r["parallel_slot"] else "false",
                "mirror_group_id": "",
                "candidate_disposition": "route_pending_owner_review",
                "verification_status": "not_verified",
                "signoff_status": "pending_owner_review",
                "test_id": r["test_id"],
            }
        )
    for r in bg:
        owner = bg_owner(r["source_path"], by_folder)
        action, basis = bg_action(r["source_path"])
        disp = bg_disposition(r["assessment"].strip())
        mk = mirror_key(r["source_path"], owner)
        mg = short_id("M", mk) if len(mirror_groups[mk]) > 1 else ""
        if r["owner"].strip():
            crates = ";".join(owner_crates(r["owner"], by_folder))
        elif owner in by_folder:
            crates = by_folder[owner]["rust_crate"]
        elif r["source_path"].startswith("platform/composition/src/"):
            crates = "erpx-platform-composition"
        elif r["source_path"].startswith("platform/runtime/server/"):
            crates = by_folder["platform-runtime"]["rust_crate"]
        else:
            crates = "unassigned_pending_review"
        allow, deny, fail = expected(action, "background")
        _, url = (
            route_url(r["source_path"])
            if r["source_path"].startswith("apps/")
            else ("", "")
        )
        if not url and "holdings/" in r["source_path"]:
            tail = r["source_path"].split("holdings/", 1)[1]
            segs = [
                s
                for s in tail.rsplit("/", 1)[0].split("/")
                if s and not s.startswith("@")
            ]
            url = "/holdings/" + "/".join(segs)
        cases.append(
            {
                "case_id": short_id("T", r["source_id"] + "|" + r["source_path"]),
                "source_id": r["source_id"],
                "source_kind": "background_candidate",
                "source_path": r["source_path"],
                "legacy_app": r["source_path"].split("/")[1]
                if r["source_path"].startswith("apps/")
                else "",
                "file_kind": r["source_path"].rsplit("/", 1)[-1],
                "parallel_slot": "@record" if "/@record/" in r["source_path"] else "",
                "canonical_url_path": url,
                "review_owner_proposed": owner,
                "rust_crates_proposed": crates,
                "semantic_action": action,
                "semantic_basis": basis + ";heuristic_unverified",
                "permission_status": "pending_owner_review",
                "expected_allow": allow,
                "expected_deny": deny,
                "expected_failure": fail,
                "alias_group_id": short_id("A", url)
                if url and len(url_groups.get(url, [])) > 0
                else "",
                "is_url_alias": "false",
                "is_parallel_view": "true"
                if "/@record/" in r["source_path"]
                else "false",
                "mirror_group_id": mg,
                "candidate_disposition": disp,
                "verification_status": "not_verified",
                "signoff_status": "pending_owner_review",
                "test_id": r["test_id"],
            }
        )
    cases.sort(key=lambda c: (c["source_path"], c["source_id"]))
    return routes, bg, owners, source, cases, url_groups, mirror_groups


def readme(summary):
    return f"""# Test Case Map

The [main table](cases.csv) contains {summary["routes"]} routes and {summary["background_candidates"]} files requiring review to determine whether they are genuine background jobs. Generate with `python3 scripts/docs/foundation-trace.py`; verify with `--check`.

Look up each route's `case_id` in the [intents](../intents/) files via `semantic_basis`. The `.allow`, `.deny`, and `.failure` suffixes correspond to the expected-outcome columns in that row. The `intent` and `permission` fields state the designed task and conditions. The owner must compare them against actual behavior and policy before decommissioning the legacy system. Crate names are search aids only.

[Route groups](aliases.csv) collect parallel views and matching URLs; review host and app before treating them as interchangeable. A job-named file may be only an employee page or UI tool, so check its registration in [Rust](../mounts/) and its actual callers before proceeding. Generating this table certifies and retires no feature.
"""


def render():
    routes, bg, owners, source, cases, url_groups, mirror_groups = build()
    review_intents(cases)
    by_path = {c["source_path"]: c for c in cases}
    alias_rows = []
    for url in sorted(url_groups):
        members = sorted(url_groups[url])
        if len(members) < 2:
            continue
        cs = [by_path[p] for p in members]
        alias_rows.append(
            [
                short_id("A", url),
                url,
                str(len(members)),
                ";".join(c["case_id"] for c in cs),
                ";".join(members),
                ";".join(sorted({c["legacy_app"] for c in cs})),
                ";".join(sorted({c["parallel_slot"] or "default" for c in cs})),
                ";".join(sorted({c["file_kind"] for c in cs})),
            ]
        )
    ih = {}
    for n in ("routes.csv", "background-candidates.csv", "owners.csv", "source.json"):
        ih[n] = digest((INV / n).read_bytes())
    summary = {
        "source_sha": source.get("source_sha", ""),
        "input_sha256": ih,
        "routes": len(routes),
        "background_candidates": len(bg),
        "owners": len(owners),
        "cases": len(cases),
        "alias_groups": len(alias_rows),
        "alias_member_cases": sum(1 for c in cases if c["is_url_alias"] == "true"),
        "parallel_view_cases": sum(1 for c in cases if c["is_parallel_view"] == "true"),
        "mirror_groups": sum(1 for v in mirror_groups.values() if len(v) > 1),
        "by_source_kind": dict(
            sorted(collections.Counter(c["source_kind"] for c in cases).items())
        ),
        "by_file_kind": dict(
            sorted(collections.Counter(c["file_kind"] for c in cases).items())
        ),
        "by_review_owner_proposed": dict(
            sorted(
                collections.Counter(c["review_owner_proposed"] for c in cases).items()
            )
        ),
        "by_semantic_action": dict(
            sorted(collections.Counter(c["semantic_action"] for c in cases).items())
        ),
        "by_candidate_disposition": dict(
            sorted(
                collections.Counter(c["candidate_disposition"] for c in cases).items()
            )
        ),
        "by_permission_status": dict(
            sorted(collections.Counter(c["permission_status"] for c in cases).items())
        ),
        "by_verification_status": dict(
            sorted(collections.Counter(c["verification_status"] for c in cases).items())
        ),
        "signoff": "pending_owner_review_all_cases_no_false_signoff",
    }
    files = {
        "cases.csv": None,
        "aliases.csv": None,
        "summary.json": (
            json.dumps(summary, ensure_ascii=False, sort_keys=True, indent=2) + "\n"
        ).encode("utf-8"),
        "README.md": readme(summary).encode("utf-8"),
    }
    import io

    buf = io.StringIO()
    w = csv.writer(buf, lineterminator="\n")
    w.writerow(CASE_H)
    for c in cases:
        w.writerow([c[h] for h in CASE_H])
    files["cases.csv"] = buf.getvalue().encode("utf-8")
    buf = io.StringIO()
    w = csv.writer(buf, lineterminator="\n")
    w.writerow(ALIAS_H)
    w.writerows(alias_rows)
    files["aliases.csv"] = buf.getvalue().encode("utf-8")
    return files, summary


def main():
    check = "--check" in sys.argv[1:]
    extra = [a for a in sys.argv[1:] if a != "--check"]
    if extra:
        raise SystemExit("Usage: python3 scripts/docs/foundation-trace.py [--check]")
    files, summary = render()
    if check:
        bad = []
        for name, data in sorted(files.items()):
            p = OUT / name
            if not p.exists() or p.read_bytes() != data:
                bad.append(name)
        if bad:
            raise SystemExit("Out of date: " + ", ".join(bad))
        print(
            "trace check ok: "
            + str(summary["cases"])
            + " cases, "
            + str(summary["alias_groups"])
            + " alias groups"
        )
        return
    OUT.mkdir(parents=True, exist_ok=True)
    for name, data in sorted(files.items()):
        (OUT / name).write_bytes(data)
    print(
        "wrote "
        + str(len(files))
        + " files, "
        + str(summary["cases"])
        + " cases to "
        + str(OUT)
    )


if __name__ == "__main__":
    main()
