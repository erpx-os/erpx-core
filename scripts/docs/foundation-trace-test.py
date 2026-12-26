import copy
import csv
import hashlib
import json
import shutil
import subprocess
import sys
import tempfile
from importlib.util import module_from_spec, spec_from_file_location
from pathlib import Path

path = Path(__file__).resolve().with_name("foundation-trace.py")
spec = spec_from_file_location("ft", path)
m = module_from_spec(spec)
spec.loader.exec_module(m)

HEAD = "a" * 40
OLD = "b" * 40
SRC = "apps/finance/src/app/finance/home/page.tsx"
SRC2 = "apps/finance/src/app/finance/other/page.tsx"
SRC3 = "apps/finance/src/app/finance/third/page.tsx"
SRC4 = "apps/finance/src/app/finance/fourth/page.tsx"
EVP = "evidence/out.txt"
BPATH = "modules/finance/server/jobs.ts"
BPATH2 = "modules/people/server/jobs.ts"
BPATH3 = "modules/finance/server/other-jobs.ts"
SRC_BYTES = b"route v1\n"
EV_BYTES = b"synthetic evidence\n"


def cid(sid, p):
    return "T-" + hashlib.sha256((sid + "|" + p).encode()).hexdigest()[:12]


CASE = cid("L-1", SRC)
CASE2 = cid("L-2", SRC2)
CASE3 = cid("L-3", SRC3)
CASE4 = cid("L-4", SRC4)
BGCASE = cid("B-1", BPATH)
BGCASE2 = cid("B-2", BPATH2)
BGCASE3 = cid("B-3", BPATH3)


def put_csv(root, rel, header, rows_):
    p = root / rel
    p.parent.mkdir(parents=True, exist_ok=True)
    with open(p, "w", encoding="utf-8", newline="") as f:
        w = csv.writer(f, lineterminator="\n")
        w.writerow(header)
        w.writerows(rows_)


def raises(fn, needle):
    try:
        fn()
    except ValueError as e:
        assert needle in str(e), f"{needle!r} not in {e}"
        return
    raise AssertionError("expected ValueError containing " + needle)


def route_row(sid, p, tid):
    return [sid, "finance", "page.tsx", p, "", "finance", "", "", "", "", "", tid, "", ""]


def intent_row(c, owner):
    return [c, owner, "Intent " + c, "member", "ok", "no", "err"]


with tempfile.TemporaryDirectory() as td:
    root = Path(td)
    base = root / "docs/status/foundation"
    m.ROOT = root
    m.INV = base / "inventory"
    m.OUT = base / "trace"
    m.head_sha = lambda: HEAD
    m.is_ancestor = lambda s: s in (HEAD, OLD)
    blobs = {(HEAD, SRC): SRC_BYTES, (OLD, SRC): SRC_BYTES, (HEAD, EVP): EV_BYTES, (OLD, EVP): EV_BYTES}

    def fake_git_blob(sha, p):
        if (sha, p) in blobs:
            return blobs[(sha, p)]
        f = root / p
        if f.is_file():
            return f.read_bytes()
        raise ValueError("Missing git blob " + sha + ":" + p)

    m.git_blob = fake_git_blob
    routes_rows = [route_row("L-1", SRC, "finance.home.unit")]
    bg_rows = []
    intent_rows = [intent_row(CASE, "finance")]

    def write_all():
        put_csv(m.INV, "routes.csv", m.ROUTES_H, routes_rows)
        put_csv(m.INV, "background-candidates.csv", m.BG_H, bg_rows)
        put_csv(base / "intents", "finance.csv", ["case_id", "owner", "intent", "permission", "allow", "deny", "failure"], intent_rows)

    put_csv(m.INV, "owners.csv", m.OWN_H, [["finance", "erpx-finance-server", "modules/finance/server/Cargo.toml", "true", "finance"]])
    (m.INV / "source.json").parent.mkdir(parents=True, exist_ok=True)
    (m.INV / "source.json").write_text(json.dumps({"source_sha": "d" * 40}), encoding="utf-8")
    src_file = root / SRC
    src_file.parent.mkdir(parents=True)
    src_file.write_bytes(SRC_BYTES)
    ev = root / EVP
    ev.parent.mkdir(parents=True)
    ev.write_bytes(EV_BYTES)
    m.OUT.mkdir(parents=True)
    m.ev_path().write_bytes(b"")
    write_all()

    def good(c, tid, sha=HEAD):
        return {
            "case_id": c,
            "tested_sha": sha,
            "outcomes": {"allow": "pass", "deny": "pass", "persistence": "pass"},
            "test_ids": [tid],
            "evidence_paths": [EVP],
            "reviewer": "rev1",
            "signatories": ["finance", "qa1"],
        }

    def bad(b, needle):
        before = m.ev_path().read_bytes()
        raises(lambda: m.append_evidence(copy.deepcopy(b)), needle)
        assert m.ev_path().read_bytes() == before, "failed append must write nothing"

    files, summary = m.render()
    assert summary["evidence_records"] == 0
    assert summary["by_verification_status"] == {"not_verified": 1}
    assert summary["signoff"] == "pending_owner_review_all_cases_no_false_signoff"
    assert summary["cases_missing_test_id"] == 0
    assert summary["cases_unregistered_owner"] == 0
    assert summary["cross_kind_duplicate_source_paths"] == 0
    assert summary["acceptance"] == "project1_only_trace_evidence_is_not_done"

    saved_empty = m.ev_path().read_bytes()
    m.ev_path().unlink()
    raises(lambda: m.render(), "Missing evidence log")
    m.ev_path().write_bytes(saved_empty)

    g1 = good(CASE, "finance.home.unit")
    b = copy.deepcopy(g1); b["outcomes"]["persistence"] = "fail"
    bad(b, "partial or invalid outcomes")
    b = copy.deepcopy(g1); b["signatories"] = ["qa1"]
    bad(b, "missing owner signatory")
    b = copy.deepcopy(g1); b["reviewer"] = "qa1"
    bad(b, "reviewer cannot sign")
    b = copy.deepcopy(g1); b["reviewer"] = " rev1"
    bad(b, "bad reviewer")
    b = copy.deepcopy(g1); b["signatories"] = ["finance", " "]
    bad(b, "bad signatories")
    b = copy.deepcopy(g1); b["evidence_paths"] = EVP
    bad(b, "distinct evidence_paths")
    b = copy.deepcopy(g1); b["test_ids"] = ["other.test"]
    bad(b, "test_ids missing case test_id")
    b = copy.deepcopy(g1); b["case_id"] = "T-000000000000"
    bad(b, "Unknown case")
    b = copy.deepcopy(g1); b["case_id"] = [CASE]
    bad(b, "Unknown case")
    b = copy.deepcopy(g1); b["case_id"] = {"id": CASE}
    bad(b, "Unknown case")
    b = copy.deepcopy(g1); b["case_id"] = None
    bad(b, "Unknown case")
    b = copy.deepcopy(g1); b["tested_sha"] = "abc123"
    bad(b, "full 40-hex")
    b = copy.deepcopy(g1); b["tested_sha"] = "c" * 40
    bad(b, "stale tested_sha")
    for ws in (b"\n", b"  \n", b" \t", b"\r\n", b" \r\n\t "):
        m.ev_path().write_bytes(ws)
        raises(lambda: m.render(), "Whitespace-only")
        bad(g1, "Whitespace-only")
    m.ev_path().write_bytes(b"")
    assert m.ev_path().read_bytes() == b""

    rec = m.append_evidence(g1)
    assert rec["prev_hash"] == m.GENESIS
    assert rec["source_sha256"] == hashlib.sha256(SRC_BYTES).hexdigest()
    files, summary = m.render()
    assert summary["evidence_records"] == 1
    assert summary["by_verification_status"] == {"evidence_verified": 1}
    assert summary["by_signoff_status"] == {"evidence_signed_off": 1}
    assert summary["signoff"] == "evidence_signed_off:1_of_1_cases_not_project1_acceptance"
    assert b",evidence_verified,evidence_signed_off,finance.home.unit" in files["cases.csv"]
    bad(g1, "duplicate proof")

    saved = m.ev_path().read_bytes()
    tampered = json.loads(saved)
    tampered["outcomes"]["deny"] = "fail"
    m.ev_path().write_text(json.dumps(tampered, sort_keys=True) + "\n", encoding="utf-8")
    raises(lambda: m.render(), "record_hash mismatch")
    m.ev_path().write_bytes(saved + saved)
    raises(lambda: m.render(), "broken evidence chain")
    m.ev_path().write_bytes(saved)
    tampered = json.loads(saved)
    tampered["case_id"] = [CASE]
    tampered["record_hash"] = m.digest(
        m.canon({k: v for k, v in tampered.items() if k != "record_hash"})
    )
    m.ev_path().write_text(json.dumps(tampered, sort_keys=True) + "\n", encoding="utf-8")
    raises(lambda: m.render(), "unknown case")
    m.ev_path().write_bytes(saved)
    assert not (m.OUT / "evidence.lock").exists()

    ev.write_bytes(b"changed in worktree\n")
    files, summary = m.render()
    assert summary["evidence_records"] == 1
    ev.write_bytes(EV_BYTES)
    blobs[(HEAD, EVP)] = b"changed at head\n"
    raises(lambda: m.render(), "evidence hash mismatch")
    blobs[(HEAD, EVP)] = EV_BYTES
    blobs[(HEAD, SRC)] = b"route v2\n"
    raises(lambda: m.render(), "source hash mismatch")
    blobs[(HEAD, SRC)] = SRC_BYTES

    orig_intent = intent_rows[0][2]
    intent_rows[0][2] = orig_intent + " edited"
    write_all()
    raises(lambda: m.render(), "stale input hash")
    intent_rows[0][2] = orig_intent
    routes_rows[0][9] = "changed outcome"
    write_all()
    raises(lambda: m.render(), "stale input hash")
    routes_rows[0][9] = ""
    write_all()
    files, summary = m.render()
    assert summary["evidence_records"] == 1
    assert m.ev_path().read_bytes() == saved

    for p in (SRC2, SRC3, SRC4, BPATH, BPATH2, BPATH3):
        f = root / p
        f.parent.mkdir(parents=True, exist_ok=True)
        f.write_bytes(b"synthetic " + p.encode() + b"\n")
    blobs[(HEAD, BPATH)] = (root / BPATH).read_bytes()
    blobs[(OLD, BPATH)] = (root / BPATH).read_bytes()
    routes_rows += [
        route_row("L-2", SRC2, ""),
        route_row("L-3", SRC3, "finance.third.unit"),
        route_row("L-4", SRC4, "finance.fourth.unit"),
    ]
    bg_rows += [
        ["B-1", BPATH, "owner_reviewed_job", "", "at_least_once", "finance.jobs.unit"],
        ["B-2", BPATH2, "owner_reviewed_job", "", "at_least_once", "finance.jobs2.unit"],
        ["B-3", BPATH3, "owner_reviewed_job", "", "at_least_once", ""],
    ]
    intent_rows += [
        intent_row(CASE2, "finance"),
        intent_row(CASE3, "peoplex"),
        intent_row(CASE4, "finance"),
    ]
    write_all()
    files, summary = m.render()
    assert summary["evidence_records"] == 1
    assert summary["cases_missing_test_id"] == 2
    assert summary["cases_unregistered_owner"] == 2

    bad(good(CASE2, "finance.other.unit"), "empty test_id")
    b3 = good(CASE3, "finance.third.unit")
    b3["signatories"] = ["peoplex", "qa1"]
    bad(b3, "unregistered owner")
    b3s = copy.deepcopy(b3); b3s["reviewer"] = "peoplex"
    bad(b3s, "reviewer cannot sign")
    bad(good(BGCASE2, "finance.jobs2.unit"), "unregistered owner")
    bad(good(BGCASE3, "finance.other.unit"), "empty test_id")

    bg_rec = m.append_evidence(good(BGCASE, "finance.jobs.unit", OLD))
    assert bg_rec["tested_sha"] == OLD
    files, summary = m.render()
    assert summary["evidence_records"] == 2
    good_bg_head = blobs[(HEAD, BPATH)]
    blobs[(HEAD, BPATH)] = b"changed at head\n"
    raises(lambda: m.render(), "source changed since tested_sha")
    blobs[(HEAD, BPATH)] = good_bg_head

    raw = m.ev_path().read_bytes()
    assert raw.endswith(b"\n")
    m.ev_path().write_bytes(raw[:-1])
    bad(good(CASE4, "finance.fourth.unit"), "trailing newline")
    m.ev_path().write_bytes(raw)
    m.append_evidence(good(CASE4, "finance.fourth.unit"))
    files, summary = m.render()
    assert summary["evidence_records"] == 3

    bg_rows.append(["B-9", SRC, "contract_only", "", "at_least_once", "finance.dup.unit"])
    write_all()
    files, summary = m.render()
    assert summary["cross_kind_duplicate_source_paths"] == 1
    _, _, _, _, all_cases, _, _ = m.build()
    m.review_intents(all_cases)
    by_route = m.route_cases_by_path(all_cases)
    assert by_route[SRC]["case_id"] == CASE
    assert by_route[SRC]["source_kind"] == "route"
    raises(lambda: m.route_cases_by_path(all_cases + [dict(by_route[SRC])]), "Duplicate route source_path")

    with tempfile.TemporaryDirectory() as td2:
        croot = Path(td2)
        cbase = croot / "docs/status/foundation"
        script_copy = croot / "scripts/docs/foundation-trace.py"
        script_copy.parent.mkdir(parents=True)
        shutil.copy(path, script_copy)
        cinv = cbase / "inventory"
        put_csv(cinv, "routes.csv", m.ROUTES_H, [route_row("L-1", SRC, "finance.home.unit"), route_row("L-2", SRC2, "finance.two.unit")])
        put_csv(cinv, "background-candidates.csv", m.BG_H, [])
        put_csv(cinv, "owners.csv", m.OWN_H, [["finance", "erpx-finance-server", "modules/finance/server/Cargo.toml", "true", "finance"]])
        (cinv / "source.json").write_text(json.dumps({"source_sha": "d" * 40}), encoding="utf-8")
        put_csv(cbase / "intents", "finance.csv", ["case_id", "owner", "intent", "permission", "allow", "deny", "failure"], [intent_row(CASE, "finance"), intent_row(CASE2, "finance")])
        for p, data in ((SRC, SRC_BYTES), (SRC2, b"route two\n"), (EVP, EV_BYTES)):
            f = croot / p
            f.parent.mkdir(parents=True, exist_ok=True)
            f.write_bytes(data)
        (cbase / "trace").mkdir(parents=True)
        (cbase / "trace/evidence.jsonl").write_bytes(b"")

        def run_cli(*a, **kw):
            return subprocess.run([sys.executable, "scripts/docs/foundation-trace.py", *a], cwd=croot, capture_output=True, text=True, timeout=120, **kw)

        def git(*a):
            r = subprocess.run(["git", "-C", str(croot), *a], capture_output=True, text=True, timeout=60)
            assert r.returncode == 0, r.stderr
            return r.stdout.strip()

        r = run_cli()
        assert r.returncode == 0, r.stderr
        git("init", "-q")
        git("config", "user.email", "test@example.com")
        git("config", "user.name", "Test")
        git("config", "commit.gpgsign", "false")
        git("add", "-A")
        git("commit", "-qm", "init")
        chead = git("rev-parse", "HEAD")

        def cli_good(c, tid):
            return {"case_id": c, "tested_sha": chead, "outcomes": {"allow": "pass", "deny": "pass", "persistence": "pass"}, "test_ids": [tid], "evidence_paths": [EVP], "reviewer": "rev1", "signatories": ["finance", "qa1"]}

        rec1 = croot / "record1.json"
        rec1.write_text(json.dumps(cli_good(CASE, "finance.home.unit")), encoding="utf-8")
        r = run_cli("--append-evidence", str(rec1))
        assert r.returncode == 0, r.stderr
        lines = (cbase / "trace/evidence.jsonl").read_text(encoding="utf-8").strip().splitlines()
        assert len(lines) == 1
        r = run_cli("--check")
        assert r.returncode == 0, r.stderr

        rec2 = croot / "record2.json"
        rec2.write_text(json.dumps(cli_good(CASE2, "finance.two.unit")), encoding="utf-8")
        procs = [subprocess.Popen([sys.executable, "scripts/docs/foundation-trace.py", "--append-evidence", str(rec2)], cwd=croot, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True) for _ in range(2)]
        outs = [pr.communicate(timeout=120) for pr in procs]
        codes = sorted(pr.returncode for pr in procs)
        assert codes[0] == 0 and codes[1] != 0, codes
        assert "duplicate proof" in "".join(o[1] for o in outs)
        lines = (cbase / "trace/evidence.jsonl").read_text(encoding="utf-8").strip().splitlines()
        assert len(lines) == 2
        r = run_cli("--check")
        assert r.returncode == 0, r.stderr
        assert (cbase / "trace/cases.csv").read_text(encoding="utf-8").count(",evidence_verified,") == 2
        assert not (cbase / "trace/evidence.lock").exists()
        assert "evidence.lock" not in git("status", "--porcelain")

print("PASS trace-evidence synthetic-ok negatives-ok cli-ok")
