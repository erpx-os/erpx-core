#!/usr/bin/env python3
import argparse
import json
import re
import subprocess
import sys
import tempfile
from pathlib import Path

SHA_RE = re.compile(r"^[0-9a-f]{40}$")
ART_RE = re.compile(r"^[0-9a-f]{64}$")
PASS_WORDS = {"pass", "passed"}
REQUIRED = (
    "G0-one-head",
    "C1-first-admin-dev",
    "C1-first-admin-local",
    "C2-branch-login",
    "C3-holding-login",
    "C4-server-expiry",
    "C4-realbuild-offline",
    "C5-realbuild-denied",
    "C6-realbuild-relaunch",
    "C7-realbuild-two-window",
    "C8-realbuild-deeplink",
    "C9-clean-mac-load",
    "C10-configured-roundtrip",
    "C10-schema-refusal",
    "C11-physical-device",
)
G0_COMMANDS = (
    "cargo check --locked -p erpx-platform-composition",
    "cargo test --locked -p erpx-platform-composition --bin erpx-server first_admin_local",
    "cargo test --locked -p erpx-platform-composition --bin erpx-server lan_",
    "cargo test --locked -p erpx-platform-composition --bin erpx-server local_",
)
COMMIT_KEYS = ("commit", "candidate", "head", "sha", "revision")
SCOPE_KEYS = ("product", "scope", "subject")
ID_KEYS = ("id", "check", "phase", "name")


def git(args, cwd):
    result = subprocess.run(
        ["git", *args], cwd=str(cwd), capture_output=True, text=True, check=False
    )
    if result.returncode != 0:
        raise ValueError(f"git {' '.join(args)} failed: {result.stderr.strip()}")
    return result.stdout


def resolve_sha(text, repo):
    return git(["rev-parse", f"{text}^{{commit}}"], repo).strip()


def head_sha(repo):
    return git(["rev-parse", "HEAD"], repo).strip()


def is_dirty(repo):
    return bool(git(["status", "--porcelain=v1", "-z"], repo).strip("\x00").strip())


def signals(item):
    present = False
    ok = True
    if "passed" in item:
        present = True
        if item["passed"] is not True:
            ok = False
    for key in ("verdict", "status"):
        if key in item:
            present = True
            value = item[key]
            if not isinstance(value, str) or value.strip().lower() not in PASS_WORDS:
                ok = False
    return present, ok


def passed_of(item):
    present, ok = signals(item)
    return present and ok


def aliased(data, keys, label, problems, lower=False):
    values = set()
    for key in keys:
        if key not in data:
            continue
        value = data[key]
        if not isinstance(value, str) or not value.strip():
            problems.append(f"ambiguous {label}: {key} is not a non-empty string")
            continue
        values.add(value.strip().lower() if lower else value.strip())
    if len(values) > 1:
        problems.append(f"ambiguous {label}: {sorted(values)}")
        return None
    return values.pop() if values else None


def evident(item):
    rows = item.get("evidence")
    if not isinstance(rows, list) or not rows:
        return False
    if any(not isinstance(row, str) or not row.strip() for row in rows):
        return False
    art = item.get("artifact")
    if not isinstance(art, str) or not art.strip():
        return False
    if "artifact_sha256" in item:
        digest = item["artifact_sha256"]
        if not isinstance(digest, str) or not ART_RE.match(digest.strip().lower()):
            return False
    return True


def command_ok(item):
    code = item.get("exit_code")
    if type(code) is not int or code != 0:
        return False
    present, ok = signals(item)
    return ok if present else True


def parse_receipt(text):
    data = json.loads(text)
    if not isinstance(data, dict):
        raise ValueError("receipt must be a JSON object")
    if not isinstance(data.get("checks"), list):
        raise ValueError("receipt has no checks list")
    problems = []
    commit = aliased(data, COMMIT_KEYS, "commit", problems, lower=True)
    scope = aliased(data, SCOPE_KEYS, "scope", problems)
    present, top_ok = signals(data)
    found = {}
    dupes = set()
    unevidenced = set()
    for item in data["checks"]:
        if not isinstance(item, dict):
            problems.append("non-object check entry")
            continue
        cid = aliased(item, ID_KEYS, "check id", problems)
        if cid is None:
            continue
        if cid in found:
            dupes.add(cid)
        ok = passed_of(item)
        if not evident(item):
            unevidenced.add(cid)
            ok = False
        found[cid] = ok
    commands = {}
    command_dupes = set()
    command_problems = []
    raw_commands = data.get("commands", [])
    if not isinstance(raw_commands, list):
        command_problems.append("commands is not a list")
        raw_commands = []
    for item in raw_commands:
        if (
            not isinstance(item, dict)
            or not isinstance(item.get("command"), str)
            or not item["command"].strip()
        ):
            command_problems.append("malformed command entry")
            continue
        name = item["command"].strip()
        if name in commands:
            command_dupes.add(name)
        commands[name] = command_ok(item)
    provenance = data.get("provenance")
    provenance_ok = (
        isinstance(provenance, dict)
        and isinstance(provenance.get("runner"), str)
        and bool(provenance["runner"].strip())
        and isinstance(provenance.get("ran_at"), str)
        and bool(provenance["ran_at"].strip())
    )
    head_run = data.get("head_at_run")
    head_run = head_run.strip().lower() if isinstance(head_run, str) else None
    clean_ok = (
        data.get("clean_at_run") is True and commit is not None and head_run == commit
    )
    return {
        "commit": commit,
        "scope": scope,
        "checks": found,
        "dupes": dupes,
        "verdict_fail": present and not top_ok,
        "problems": problems,
        "unevidenced": unevidenced,
        "commands": commands,
        "command_dupes": command_dupes,
        "command_problems": command_problems,
        "schema_ok": type(data.get("schema")) is int and data.get("schema") == 2,
        "provenance_ok": provenance_ok,
        "clean_ok": clean_ok,
    }


def verify(candidate, product, receipts, dirty, head=None):
    blockers = []
    checks = []
    seen = {}
    cmd_seen = {}
    if not isinstance(candidate, str) or not SHA_RE.match(candidate or ""):
        blockers.append(f"candidate {candidate!r} is not a full 40-hex git revision")
    if head is not None and candidate != head:
        blockers.append(f"candidate {candidate} is not the actual HEAD {head}")
    if dirty:
        blockers.append("working tree is dirty: receipts cannot prove the candidate revision")
    if not receipts:
        blockers.append("no receipts supplied")
    for label, parsed in receipts:
        commit = parsed["commit"]
        if commit is None or not SHA_RE.match(commit):
            blockers.append(f"{label}: missing or non-full revision {commit!r}")
        elif commit != candidate:
            blockers.append(f"{label}: mixed revision {commit} != candidate {candidate}")
        if parsed["scope"] != product:
            blockers.append(f"{label}: scope {parsed['scope']!r} != product {product!r}")
        if parsed["verdict_fail"]:
            blockers.append(f"{label}: receipt verdict is not passing")
        if not parsed["schema_ok"]:
            blockers.append(f"{label}: receipt schema is not typed v2")
        if not parsed["provenance_ok"]:
            blockers.append(f"{label}: missing typed provenance")
        if not parsed["clean_ok"]:
            blockers.append(f"{label}: no typed clean-at-run evidence bound to its commit")
        for problem in parsed["problems"]:
            blockers.append(f"{label}: {problem}")
        for cid in sorted(parsed["unevidenced"]):
            blockers.append(f"{label}: check {cid} lacks evidence/artifact linkage")
        for dupe in sorted(parsed["dupes"]):
            blockers.append(f"{label}: duplicate check {dupe} inside one receipt")
        for name in sorted(parsed["command_dupes"]):
            blockers.append(f"{label}: duplicate command {name} inside one receipt")
        for problem in parsed["command_problems"]:
            blockers.append(f"{label}: {problem}")
        for name, ok in sorted(parsed["commands"].items()):
            if name not in G0_COMMANDS:
                blockers.append(f"{label}: unknown command {name!r}")
            if name in cmd_seen:
                blockers.append(f"{label}: command {name} already supplied by another receipt")
                continue
            cmd_seen[name] = ok
        for cid, ok in sorted(parsed["checks"].items()):
            if cid in seen:
                blockers.append(f"{label}: check {cid} already supplied by another receipt")
                continue
            seen[cid] = ok
    g0_ok = seen.get("G0-one-head") is True and all(
        cmd_seen.get(name) is True for name in G0_COMMANDS
    )
    for name in G0_COMMANDS:
        if name not in cmd_seen:
            blockers.append(f"missing G0 command result {name}")
        elif not cmd_seen[name]:
            blockers.append(f"G0 command did not pass {name}")
    for cid in REQUIRED:
        if cid == "G0-one-head":
            if g0_ok:
                checks.append({"id": cid, "verdict": "pass", "evidence": ["typed G0 check with all G0 command results"]})
            else:
                checks.append({"id": cid, "verdict": "fail", "evidence": ["G0 check or G0 command results missing or not passing"]})
                blockers.append("required check G0-one-head did not pass with all G0 command results")
        elif cid not in seen:
            checks.append({"id": cid, "verdict": "fail", "evidence": ["missing receipt check"]})
            blockers.append(f"missing required check {cid}")
        elif not seen[cid]:
            checks.append({"id": cid, "verdict": "fail", "evidence": ["receipt check not passing"]})
            blockers.append(f"required check {cid} did not pass")
        else:
            checks.append({"id": cid, "verdict": "pass", "evidence": ["typed receipt check with artifact linkage"]})
    extra = sorted(set(seen) - set(REQUIRED))
    if extra:
        blockers.append(f"unknown checks {extra}: not part of the P04-READY gate set")
    verdict = "PREFLIGHT_READY" if not blockers else "NOT_VERIFIED"
    return {
        "schema": 2,
        "preflight": True,
        "requires_review": True,
        "candidate": candidate,
        "head": head,
        "product": product,
        "checks": checks,
        "blockers": sorted(set(blockers)),
        "verdict": verdict,
    }


def receipt(sha, product, checks, commands=True):
    return {
        "schema": 2,
        "commit": sha,
        "head_at_run": sha,
        "clean_at_run": True,
        "product": product,
        "verdict": "pass",
        "provenance": {
            "runner": "foundation-cutover-receipts-self-test",
            "ran_at": "2026-01-01T00:00:00Z",
        },
        "commands": (
            [{"command": name, "exit_code": 0} for name in G0_COMMANDS]
            if commands
            else []
        ),
        "checks": [
            {
                "id": cid,
                "passed": ok,
                "evidence": [f"synthetic evidence for {cid}"],
                "artifact": f"receipts/{cid}.json",
            }
            for cid, ok in checks.items()
        ],
    }


def run_one(sha, product, payloads, dirty=False, head=None):
    parsed = [
        (f"receipt-{index}", parse_receipt(json.dumps(payload)))
        for index, payload in enumerate(payloads)
    ]
    return verify(sha, product, parsed, dirty, sha if head is None else head)


def entry(payload, cid):
    return next(row for row in payload["checks"] if row.get("id") == cid)


def self_test():
    sha = "a" * 40
    other = "b" * 40
    full = {cid: True for cid in REQUIRED}
    failures = []
    total = 0

    def expect(label, report, wanted):
        nonlocal total
        total += 1
        if report["verdict"] != wanted:
            failures.append(f"{label}: wanted {wanted} got {report['verdict']}")

    def mutated(label, mutate, wanted="NOT_VERIFIED"):
        payload = receipt(sha, "finance", full)
        mutate(payload)
        expect(label, run_one(sha, "finance", [payload]), wanted)

    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / "receipt.json"
        path.write_text(json.dumps(receipt(sha, "finance", full)), encoding="utf-8")
        expect("clean pass", run_one(sha, "finance", [receipt(sha, "finance", full)]), "PREFLIGHT_READY")
        expect("split receipts", run_one(sha, "finance", [
            receipt(sha, "finance", dict(list(full.items())[:8])),
            receipt(sha, "finance", dict(list(full.items())[8:]), commands=False),
        ]), "PREFLIGHT_READY")

        def status_only(payload):
            for row in payload["checks"]:
                del row["passed"]
                row["status"] = "passed"

        mutated("status-only pass", status_only, "PREFLIGHT_READY")
        expect("missing receipt", run_one(sha, "finance", []), "NOT_VERIFIED")
        expect("mixed revision", run_one(sha, "finance", [receipt(other, "finance", full)]), "NOT_VERIFIED")
        expect("wrong scope", run_one(sha, "finance", [receipt(sha, "pos", full)]), "NOT_VERIFIED")
        expect("dirty wip", run_one(sha, "finance", [receipt(sha, "finance", full)], dirty=True), "NOT_VERIFIED")
        expect("short sha", run_one("abc123", "finance", [receipt(sha, "finance", full)]), "NOT_VERIFIED")
        expect("candidate not head", run_one(sha, "finance", [receipt(sha, "finance", full)], head=other), "NOT_VERIFIED")
        short = dict(full)
        del short["C11-physical-device"]
        expect("missing check", run_one(sha, "finance", [receipt(sha, "finance", short)]), "NOT_VERIFIED")
        failed = dict(full)
        failed["C9-clean-mac-load"] = False
        expect("failed check", run_one(sha, "finance", [receipt(sha, "finance", failed)]), "NOT_VERIFIED")
        expect("duplicate check", run_one(sha, "finance", [
            receipt(sha, "finance", full),
            receipt(sha, "finance", {"C1-first-admin-dev": True}, commands=False),
        ]), "NOT_VERIFIED")
        expect("extra check", run_one(sha, "finance", [
            receipt(sha, "finance", {**full, "ZZ-extra": True})
        ]), "NOT_VERIFIED")
        expect("duplicate command", run_one(sha, "finance", [
            receipt(sha, "finance", dict(list(full.items())[:8])),
            receipt(sha, "finance", dict(list(full.items())[8:])),
        ]), "NOT_VERIFIED")
        bad = receipt(sha, "finance", full)
        bad["checks"] = bad["checks"] + [bad["checks"][0]]
        expect("inner duplicate", run_one(sha, "finance", [bad]), "NOT_VERIFIED")
        expect("g0 without commands", run_one(sha, "finance", [receipt(sha, "finance", full, commands=False)]), "NOT_VERIFIED")
        mutated("g0 command exit", lambda p: p["commands"][0].update(exit_code=1))
        mutated("g0 command signal", lambda p: p["commands"][0].update(passed=False))
        mutated("unknown command", lambda p: p["commands"].append({"command": "cargo test --locked -p erpx-other", "exit_code": 0}))
        mutated("contradictory entry", lambda p: entry(p, "C9-clean-mac-load").update(passed=False, verdict="pass"))
        mutated("contradictory status", lambda p: entry(p, "C9-clean-mac-load").update(passed=False, status="passed"))
        mutated("string passed", lambda p: entry(p, "C9-clean-mac-load").update(passed="true"))
        mutated("top verdict partial", lambda p: p.update(verdict="partial"))
        mutated("top verdict fail", lambda p: p.update(verdict="FAIL"))
        mutated("contradictory commit", lambda p: p.update(head=other))
        mutated("contradictory scope", lambda p: p.update(subject="pos"))
        mutated("contradictory id", lambda p: entry(p, "C9-clean-mac-load").update(phase="C8-realbuild-deeplink"))
        mutated("not clean at run", lambda p: p.update(clean_at_run=False))
        mutated("head at run mismatch", lambda p: p.update(head_at_run=other))
        mutated("missing artifact", lambda p: entry(p, "C9-clean-mac-load").pop("artifact"))
        mutated("missing evidence", lambda p: entry(p, "C9-clean-mac-load").update(evidence=[]))
        mutated("bad artifact digest", lambda p: entry(p, "C9-clean-mac-load").update(artifact_sha256="xyz"))
        mutated("missing provenance", lambda p: p.pop("provenance"))
        mutated("wrong schema", lambda p: p.update(schema=1))
        try:
            parse_receipt('{"nope": 1}')
            failures.append("unknown format: wanted ValueError")
        except ValueError:
            pass
        total += 1
        try:
            parse_receipt("not json")
            failures.append("invalid json: wanted ValueError")
        except ValueError:
            pass
        total += 1
    if failures:
        print("self-test FAILED")
        for failure in failures:
            print(f"  {failure}")
        return 1
    print(f"self-test: {total} cases passed")
    return 0


def collect(paths, repo):
    receipts = []
    blockers = []
    for raw in paths:
        path = Path(raw)
        if not path.is_absolute():
            path = repo / path
        candidates = sorted(path.glob("*.json")) if path.is_dir() else [path]
        if not candidates:
            blockers.append(f"{raw}: no receipt files found")
            continue
        for candidate in candidates:
            try:
                receipts.append(
                    (str(candidate), parse_receipt(candidate.read_text(encoding="utf-8")))
                )
            except (OSError, ValueError) as err:
                blockers.append(f"{candidate}: unreadable receipt: {err}")
    return receipts, blockers


def main(argv=None):
    parser = argparse.ArgumentParser(
        description="Preflight verifier over typed v2 foundation cutover receipts; preflight only, never substitutes for review.",
    )
    parser.add_argument("--candidate-sha", help="explicit candidate revision; must resolve to HEAD")
    parser.add_argument("--product", help="required product scope, for example finance")
    parser.add_argument("--receipt", action="append", default=[], help="receipt file or directory; repeatable")
    parser.add_argument("--repo", default=".", help="repository root for git revision and WIP checks")
    parser.add_argument("--format", choices=("text", "json"), default="text")
    parser.add_argument("--self-test", action="store_true", help="run synthetic-fixture self-tests without git or network")
    args = parser.parse_args(argv)
    if args.self_test:
        return self_test()
    repo = Path(args.repo).resolve()
    try:
        head = head_sha(repo)
        candidate = resolve_sha(args.candidate_sha, repo) if args.candidate_sha else head
        dirty = is_dirty(repo)
    except ValueError as err:
        print(f"error: {err}", file=sys.stderr)
        return 2
    if not args.product:
        print("error: --product is required", file=sys.stderr)
        return 2
    receipts, load_blockers = collect(args.receipt, repo)
    report = verify(candidate, args.product, receipts, dirty, head)
    if load_blockers:
        report["blockers"] = sorted(set(report["blockers"]) | set(load_blockers))
        report["verdict"] = "NOT_VERIFIED"
    if args.format == "json":
        print(json.dumps(report, indent=2))
    else:
        for row in report["checks"]:
            print(f"{row['verdict'].upper()} {row['id']}: {row['evidence'][0]}")
        for blocker in report["blockers"]:
            print(f"BLOCKER {blocker}")
        print(f"verdict={report['verdict']} candidate={candidate} product={args.product} preflight=true requires_review=true")
    return 0 if report["verdict"] == "PREFLIGHT_READY" else 1


if __name__ == "__main__":
    sys.exit(main())
