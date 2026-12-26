import collections
import contextlib
import csv
import hashlib
import json
import os
import re
import stat
import subprocess
import sys
import tempfile
from pathlib import Path

try:
    import fcntl
except ImportError:
    fcntl = None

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
EV_FIELDS = {
    "case_id",
    "input_sha256",
    "evidence_sha256",
    "source_sha256",
    "tested_sha",
    "outcomes",
    "test_ids",
    "evidence_paths",
    "reviewer",
    "signatories",
    "prev_hash",
    "record_hash",
}
EV_OUTCOMES = ("allow", "deny", "persistence")
EV_BASE_FIELDS = EV_FIELDS - {
    "input_sha256",
    "evidence_sha256",
    "source_sha256",
    "prev_hash",
    "record_hash",
}


def digest(b):
    return hashlib.sha256(b).hexdigest()


def short_id(prefix, text):
    return prefix + "-" + digest(text.encode("utf-8"))[:12]


GENESIS = digest(b"erpx-trace-evidence-v2")


def ev_path():
    return OUT / "evidence.jsonl"


def canon(obj):
    return json.dumps(
        obj, ensure_ascii=False, sort_keys=True, separators=(",", ":")
    ).encode("utf-8")


def case_input_hash(case):
    lines = [
        h + "=" + case[h]
        for h in CASE_H
        if h not in ("verification_status", "signoff_status")
    ]
    for k in ("_inventory_row", "_intent_row"):
        if k in case:
            lines.append(k + "=" + case[k])
    return digest("\n".join(lines).encode("utf-8"))


def head_sha():
    try:
        r = subprocess.run(
            ["git", "-C", str(ROOT), "rev-parse", "HEAD"],
            capture_output=True,
            text=True,
            timeout=10,
        )
    except (OSError, subprocess.TimeoutExpired):
        return None
    if r.returncode != 0:
        return None
    return r.stdout.strip() or None


def is_ancestor(sha):
    try:
        r = subprocess.run(
            ["git", "-C", str(ROOT), "merge-base", "--is-ancestor", sha, "HEAD"],
            capture_output=True,
            timeout=10,
        )
    except (OSError, subprocess.TimeoutExpired):
        return False
    return r.returncode == 0


def git_blob(sha, path):
    if not _hex(sha, 40):
        raise ValueError("Bad SHA for git blob: " + repr(sha))
    if (
        not isinstance(path, str)
        or not path
        or path != path.strip()
        or Path(path).is_absolute()
        or ".." in Path(path).parts
    ):
        raise ValueError("Bad repo path: " + repr(path))
    try:
        r = subprocess.run(
            ["git", "-C", str(ROOT), "show", sha + ":" + path],
            capture_output=True,
            timeout=30,
        )
    except (OSError, subprocess.TimeoutExpired) as e:
        raise ValueError("Cannot read git blob " + sha + ":" + path) from e
    if r.returncode != 0:
        raise ValueError("Missing git blob " + sha + ":" + path)
    return r.stdout


def evidence_digest(paths, sha):
    if not isinstance(paths, list) or not paths:
        raise ValueError("Evidence needs a non-empty list of distinct evidence_paths")
    if not all(isinstance(p, str) for p in paths):
        raise ValueError("Bad evidence path: " + repr(paths))
    if len(set(paths)) != len(paths):
        raise ValueError("Evidence needs a non-empty list of distinct evidence_paths")
    lines = []
    for p in paths:
        if (
            not isinstance(p, str)
            or not p
            or p != p.strip()
            or Path(p).is_absolute()
            or ".." in Path(p).parts
        ):
            raise ValueError("Bad evidence path: " + repr(p))
        lines.append(p + "\0" + digest(git_blob(sha, p)) + "\n")
    return digest("".join(lines).encode("utf-8"))


def source_digest(case, sha):
    return digest(git_blob(sha, case["source_path"]))


def _evidence_identity(fd, p):
    a = os.fstat(fd)
    try:
        b = os.lstat(p)
    except FileNotFoundError:
        raise ValueError("Evidence log changed during lock: " + str(p)) from None
    if (a.st_dev, a.st_ino) != (b.st_dev, b.st_ino) or not stat.S_ISREG(b.st_mode):
        raise ValueError("Evidence log changed during lock: " + str(p))


def load_evidence(fd=None):
    p = ev_path()
    if fd is not None:
        _evidence_identity(fd, p)
        os.lseek(fd, 0, os.SEEK_SET)
        chunks = []
        while True:
            chunk = os.read(fd, 65536)
            if not chunk:
                break
            chunks.append(chunk)
        raw = b"".join(chunks)
    else:
        try:
            st = os.lstat(p)
        except FileNotFoundError:
            return [], b""
        if not stat.S_ISREG(st.st_mode):
            raise ValueError("Evidence log is not a regular file: " + str(p))
        raw = p.read_bytes()
    if not raw:
        return [], raw
    if not raw.strip():
        raise ValueError(f"Whitespace-only evidence log in {p}")
    records = []
    for i, line in enumerate(raw.decode("utf-8").splitlines(), 1):
        if not line.strip():
            raise ValueError(f"Blank evidence line {i} in {p}")
        try:
            records.append(json.loads(line))
        except json.JSONDecodeError as e:
            raise ValueError(f"Invalid evidence JSON on line {i}: {e}") from e
    return records, raw


def _hex(v, n):
    return isinstance(v, str) and re.fullmatch(r"[0-9a-f]{%d}" % n, v) is not None


def validate_evidence(records, by_id, folders):
    seen_cases = set()
    seen_hashes = set()
    prev = GENESIS
    for i, rec in enumerate(records, 1):
        tag = f"Evidence record {i}"
        if not isinstance(rec, dict) or set(rec) != EV_FIELDS:
            raise ValueError(tag + ": wrong fields")
        if (
            not _hex(rec["input_sha256"], 64)
            or not _hex(rec["evidence_sha256"], 64)
            or not _hex(rec["source_sha256"], 64)
        ):
            raise ValueError(tag + ": bad hash")
        if not _hex(rec["tested_sha"], 40):
            raise ValueError(tag + ": tested_sha must be full 40-hex SHA")
        if not _hex(rec["prev_hash"], 64) or not _hex(rec["record_hash"], 64):
            raise ValueError(tag + ": bad chain hash")
        if rec["prev_hash"] != prev:
            raise ValueError(tag + ": broken evidence chain")
        body = {k: v for k, v in rec.items() if k != "record_hash"}
        if digest(canon(body)) != rec["record_hash"]:
            raise ValueError(tag + ": record_hash mismatch")
        if rec["record_hash"] in seen_hashes:
            raise ValueError(tag + ": duplicate record_hash")
        seen_hashes.add(rec["record_hash"])
        prev = rec["record_hash"]
        cid = rec["case_id"]
        if not isinstance(cid, str) or cid not in by_id:
            raise ValueError(tag + ": unknown case " + repr(cid))
        if cid in seen_cases:
            raise ValueError(tag + ": duplicate proof for case " + cid)
        seen_cases.add(cid)
        case = by_id[cid]
        if rec["input_sha256"] != case_input_hash(case):
            raise ValueError(tag + ": stale input hash for case " + cid)
        out = rec["outcomes"]
        if (
            not isinstance(out, dict)
            or set(out) != set(EV_OUTCOMES)
            or any(out[k] != "pass" for k in EV_OUTCOMES)
        ):
            raise ValueError(tag + ": partial or invalid outcomes for case " + cid)
        tids = rec["test_ids"]
        if (
            not isinstance(tids, list)
            or not tids
            or not all(isinstance(t, str) for t in tids)
            or len(set(tids)) != len(tids)
            or not all(t and t == t.strip() for t in tids)
        ):
            raise ValueError(tag + ": bad test_ids for case " + cid)
        if not case["test_id"].strip():
            raise ValueError(tag + ": case has empty test_id for case " + cid)
        if case["test_id"] not in tids:
            raise ValueError(tag + ": test_ids missing case test_id for case " + cid)
        head = head_sha()
        if head is None:
            raise ValueError(tag + ": cannot verify tested_sha without git HEAD")
        if rec["tested_sha"] != head and not is_ancestor(rec["tested_sha"]):
            raise ValueError(tag + ": stale tested_sha for case " + cid)
        if not isinstance(rec["evidence_paths"], list):
            raise ValueError(tag + ": bad evidence_paths for case " + cid)
        if rec["source_sha256"] != source_digest(case, rec["tested_sha"]):
            raise ValueError(tag + ": source hash mismatch for case " + cid)
        if rec["evidence_sha256"] != evidence_digest(
            rec["evidence_paths"], rec["tested_sha"]
        ):
            raise ValueError(tag + ": evidence hash mismatch for case " + cid)
        if rec["source_sha256"] != source_digest(case, head):
            raise ValueError(tag + ": source changed since tested_sha for case " + cid)
        if rec["evidence_sha256"] != evidence_digest(rec["evidence_paths"], head):
            raise ValueError(tag + ": evidence changed since tested_sha for case " + cid)
        rev = rec["reviewer"]
        sigs = rec["signatories"]
        if not isinstance(rev, str) or not rev.strip() or rev != rev.strip():
            raise ValueError(tag + ": bad reviewer for case " + cid)
        if (
            not isinstance(sigs, list)
            or not sigs
            or not all(isinstance(s, str) for s in sigs)
            or len(set(sigs)) != len(sigs)
            or not all(s and s.strip() and s == s.strip() for s in sigs)
        ):
            raise ValueError(tag + ": bad signatories for case " + cid)
        if rev in sigs:
            raise ValueError(tag + ": reviewer cannot sign own proof for case " + cid)
        owner = case["review_owner_proposed"].strip()
        if owner not in folders:
            raise ValueError(tag + ": unregistered owner " + owner + " for case " + cid)
        if owner not in sigs:
            raise ValueError(tag + ": missing owner signatory " + owner)
    return records


def apply_evidence(cases, records):
    by_id = {c["case_id"]: c for c in cases}
    for rec in records:
        cid = rec["case_id"]
        if not isinstance(cid, str) or cid not in by_id:
            raise ValueError("Unknown case: " + repr(cid))
        by_id[cid]["verification_status"] = "evidence_verified"
        by_id[cid]["signoff_status"] = "evidence_signed_off"


def make_record(base, cases, existing):
    if not isinstance(base, dict) or set(base) != EV_BASE_FIELDS:
        raise ValueError("Evidence record needs fields: " + ", ".join(sorted(EV_BASE_FIELDS)))
    by_id = {c["case_id"]: c for c in cases}
    cid = base["case_id"]
    if not isinstance(cid, str) or cid not in by_id:
        raise ValueError("Unknown case: " + repr(cid))
    if not _hex(base["tested_sha"], 40):
        raise ValueError("tested_sha must be full 40-hex SHA")
    rec = dict(base)
    rec["input_sha256"] = case_input_hash(by_id[cid])
    rec["evidence_sha256"] = evidence_digest(base["evidence_paths"], base["tested_sha"])
    rec["source_sha256"] = source_digest(by_id[cid], base["tested_sha"])
    rec["prev_hash"] = existing[-1]["record_hash"] if existing else GENESIS
    rec["record_hash"] = digest(canon(rec))
    return rec


def _fsync_dir(path):
    try:
        fd = os.open(path, os.O_RDONLY)
    except OSError:
        return
    try:
        os.fsync(fd)
    except OSError:
        pass
    finally:
        os.close(fd)


def _write_generated(files):
    OUT.mkdir(parents=True, exist_ok=True)
    ost = os.lstat(OUT)
    if stat.S_ISLNK(ost.st_mode) or not stat.S_ISDIR(ost.st_mode):
        raise ValueError("Generated dir is not a real directory: " + str(OUT))
    mask = os.umask(0)
    os.umask(mask)
    fresh = 0o666 & ~mask
    plan = []
    for name, data in sorted(files.items()):
        if not name or name in (".", "..") or name != Path(name).name:
            raise ValueError("Bad generated file name: " + repr(name))
        if not isinstance(data, (bytes, bytearray, memoryview)):
            raise TypeError("Generated data for " + name + " must be bytes")
        target = OUT / name
        try:
            st = os.lstat(target)
        except FileNotFoundError:
            mode = fresh
        else:
            if stat.S_ISLNK(st.st_mode):
                mode = fresh
            elif stat.S_ISREG(st.st_mode):
                mode = stat.S_IMODE(st.st_mode)
            else:
                raise ValueError(
                    "Generated target is not a regular file: " + str(target)
                )
        plan.append((name, bytes(data), target, mode))
    tmps = []
    fd = None
    try:
        for name, data, target, mode in plan:
            fd, tmp = tempfile.mkstemp(
                dir=str(OUT), prefix="." + name + ".", suffix=".tmp"
            )
            tmps.append([tmp, target, False])
            stream = os.fdopen(fd, "wb")
            fd = None
            with stream:
                os.fchmod(stream.fileno(), mode)
                stream.write(data)
                stream.flush()
                os.fsync(stream.fileno())
        for item in tmps:
            os.replace(item[0], item[1])
            item[2] = True
            _fsync_dir(OUT)
    except BaseException:
        if fd is not None:
            with contextlib.suppress(OSError):
                os.close(fd)
        for tmp, _target, done in tmps:
            if not done:
                with contextlib.suppress(OSError):
                    os.unlink(tmp)
        raise


@contextlib.contextmanager
def evidence_lock(create=True):
    if fcntl is None:
        raise ValueError("fcntl unavailable; refusing evidence access")
    p = ev_path()
    p.parent.mkdir(parents=True, exist_ok=True)
    flags = os.O_RDWR | getattr(os, "O_NOFOLLOW", 0)
    if create:
        flags |= os.O_CREAT | os.O_APPEND
    try:
        fd = os.open(p, flags, 0o666)
    except FileNotFoundError:
        raise ValueError("Missing evidence log: " + str(p)) from None
    except OSError as e:
        raise ValueError("Cannot open evidence log " + str(p) + ": " + str(e)) from e
    locked = False
    try:
        if not stat.S_ISREG(os.fstat(fd).st_mode):
            raise ValueError("Evidence log is not a regular file: " + str(p))
        fcntl.flock(fd, fcntl.LOCK_EX)
        locked = True
        _evidence_identity(fd, p)
        yield fd
    finally:
        if locked:
            with contextlib.suppress(OSError):
                fcntl.flock(fd, fcntl.LOCK_UN)
        os.close(fd)


def append_evidence(base):
    with evidence_lock() as fd:
        _, _, owners, _, cases, _, _ = build()
        review_intents(cases)
        folders = {o["owner_folder"] for o in owners}
        by_id = {c["case_id"]: c for c in cases}
        existing, raw = load_evidence(fd)
        if raw and not raw.endswith(b"\n"):
            raise ValueError("Evidence log missing trailing newline; refusing append")
        validate_evidence(existing, by_id, folders)
        rec = make_record(base, cases, existing)
        validate_evidence(existing + [rec], by_id, folders)
        p = ev_path()
        _evidence_identity(fd, p)
        view = memoryview(canon(rec) + b"\n")
        while view:
            view = view[os.write(fd, view):]
        os.fsync(fd)
        _fsync_dir(p.parent)
        files, _ = render(fd)
        _write_generated(files)
        return rec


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
            case["_intent_row"] = "\x00".join(intent[h] for h in header)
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
    if source.get("source_sha") and not _hex(source["source_sha"], 40):
        raise ValueError("Bad source_sha in source.json")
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
                "_inventory_row": "\x00".join(r[h] for h in ROUTES_H),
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
                "_inventory_row": "\x00".join(r[h] for h in BG_H),
            }
        )
    cases.sort(key=lambda c: (c["source_path"], c["source_id"]))
    return routes, bg, owners, source, cases, url_groups, mirror_groups


def readme(summary):
    return f"""# Test Case Map

The [main table](cases.csv) contains {summary["routes"]} routes and {summary["background_candidates"]} files requiring review to determine whether they are genuine background jobs. Generate with `python3 scripts/docs/foundation-trace.py`; verify with `--check`.

Look up each route's `case_id` in the [intents](../intents/) files via `semantic_basis`. The `.allow`, `.deny`, and `.failure` suffixes correspond to the expected-outcome columns in that row. The `intent` and `permission` fields state the designed task and conditions. The owner must compare them against actual behavior and policy before decommissioning the legacy system. Crate names are search aids only.

[Route groups](aliases.csv) collect parallel views and matching URLs; review host and app before treating them as interchangeable. A job-named file may be only an employee page or UI tool, so check its registration in [Rust](../mounts/) and its actual callers before proceeding. Generating this table certifies and retires no feature.

## Evidence and signoff

Trace evidence is not acceptance. [ERPX Community Roadmap (Project #1)](https://github.com/orgs/erpx-os/projects/1) is the sole live acceptance source and Codex confirms Done; never read `evidence_verified`/`evidence_signed_off` here as Done or pass. The hash chain is unkeyed and tamper-evident only: reviewer and signatory strings are unattested, so a recomputed forged log still validates structurally and proves nothing about identity.

[evidence.jsonl](evidence.jsonl) is an append-only, hash-chained log. Append one record per proven case with `python3 scripts/docs/foundation-trace.py --append-evidence <record.json>`, where the JSON carries `case_id`, `tested_sha` (full 40-hex SHA the tests ran at), `outcomes` (`allow`, `deny` and `persistence`, each `pass`), `test_ids` (must include the case `test_id`), `evidence_paths` (repo-relative files committed at `tested_sha` and hashed into `evidence_sha256`), `reviewer`, and `signatories` (must include the case owner, which must be a registered [owners.csv](../inventory/owners.csv) folder; the reviewer cannot also sign). The generator fills `input_sha256` (hash of the case row excluding status columns, the full inventory row and, for routes, the full intent row), `evidence_sha256` and `source_sha256` (source file content, both hashed from git at `tested_sha`), `prev_hash` and `record_hash`, revalidates the whole chain, and appends nothing on failure. Append holds an exclusive lock, fsyncs, refuses a log without a trailing newline, and regenerates the generated files. Generation and `--check` fail closed on stale input or `tested_sha`, source or evidence changed since `tested_sha` in the HEAD tree, partial outcomes, missing test IDs or signatories, unregistered owners, duplicate case proof, a broken chain, a missing evidence log, or changed evidence files. A case becomes `evidence_verified`/`evidence_signed_off` only with a valid record; with no records every case stays `not_verified`/`pending_owner_review`. Currently {summary["cases_missing_test_id"]} cases have no inventory `test_id` and {summary["cases_unregistered_owner"]} cases have an unregistered owner; the generator invents neither, so those cases can never gain evidence until inventory registers them. Run `python3 scripts/docs/foundation-trace-test.py` for the synthetic checks.
"""


def route_cases_by_path(cases):
    by_path = {}
    for c in cases:
        if c["source_kind"] != "route":
            continue
        if c["source_path"] in by_path:
            raise ValueError("Duplicate route source_path: " + c["source_path"])
        by_path[c["source_path"]] = c
    return by_path


def render(fd=None):
    routes, bg, owners, source, cases, url_groups, mirror_groups = build()
    review_intents(cases)
    if not ev_path().exists():
        raise ValueError("Missing evidence log: " + str(ev_path()))
    records, ev_bytes = load_evidence(fd)
    folders = {o["owner_folder"] for o in owners}
    validate_evidence(
        records,
        {c["case_id"]: c for c in cases},
        folders,
    )
    apply_evidence(cases, records)
    by_path = route_cases_by_path(cases)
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
    ih["intents"] = digest(
        "".join(
            f.name + "\0" + digest(f.read_bytes()) + "\n"
            for f in sorted((OUT.parent / "intents").glob("*.csv"))
        ).encode("utf-8")
    )
    ih["evidence.jsonl"] = digest(ev_bytes)
    signed = sum(1 for c in cases if c["signoff_status"] == "evidence_signed_off")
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
        "by_signoff_status": dict(
            sorted(collections.Counter(c["signoff_status"] for c in cases).items())
        ),
        "evidence_records": len(records),
        "evidence_sha256": digest(ev_bytes),
        "cases_missing_test_id": sum(
            1 for c in cases if not c["test_id"].strip()
        ),
        "cases_unregistered_owner": sum(
            1 for c in cases if c["review_owner_proposed"].strip() not in folders
        ),
        "cross_kind_duplicate_source_paths": len(
            {r["source_path"] for r in routes} & {r["source_path"] for r in bg}
        ),
        "acceptance": "project1_only_trace_evidence_is_not_done",
        "signoff": (
            "pending_owner_review_all_cases_no_false_signoff"
            if signed == 0
            else f"evidence_signed_off:{signed}_of_{len(cases)}_cases_not_project1_acceptance"
        ),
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
    args = sys.argv[1:]
    if args[:1] == ["--append-evidence"]:
        if len(args) != 2:
            raise SystemExit(
                "Usage: python3 scripts/docs/foundation-trace.py "
                "[--check | --append-evidence <record.json>]"
            )
        base = json.loads(Path(args[1]).read_text(encoding="utf-8"))
        rec = append_evidence(base)
        print(
            "appended evidence for "
            + rec["case_id"]
            + " record "
            + rec["record_hash"]
        )
        return
    check = "--check" in args
    extra = [a for a in args if a != "--check"]
    if extra:
        raise SystemExit(
            "Usage: python3 scripts/docs/foundation-trace.py "
            "[--check | --append-evidence <record.json>]"
        )
    if check:
        with evidence_lock(False) as fd:
            files, summary = render(fd)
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
    with evidence_lock(False) as fd:
        files, summary = render(fd)
        _write_generated(files)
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
