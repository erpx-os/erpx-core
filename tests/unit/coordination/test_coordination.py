import importlib.util
import io
import json
import os
import stat
import subprocess
import sys
import tempfile
import unicodedata
import unittest
from concurrent.futures import ThreadPoolExecutor
from contextlib import redirect_stdout
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
SCRIPT = ROOT / "scripts/local/erpx_coordination.py"
SPEC = importlib.util.spec_from_file_location("erpx_coordination", SCRIPT)
MOD = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MOD)

SHA = "2cc96672cb0b81be3a5d9f0a6a96459f18e7bd86"
FIELDS = sorted(MOD.ASSIGNMENT_FIELDS)


def assignment(**over):
    data = {
        "task_id": "T-1",
        "github_issue": "PAR-02",
        "product": "finance",
        "business_owner": "finance",
        "workflow": "invoices",
        "base_sha": SHA,
        "worker_id": "worker-a",
        "allowed_write_paths": ["modules/finance/server/src/invoices.rs"],
        "read_only_dependencies": [],
        "required_contracts": [],
        "resource_leases": [],
        "acceptance_criteria": ["focused tests pass"],
        "verification_commands": ["python3 -m unittest focused"],
        "independent_reviewer": "reviewer-a",
    }
    data.update(over)
    return data


def receipt(**over):
    data = {
        "changed_paths": ["modules/finance/server/src/invoices.rs"],
        "tested_sha": SHA,
        "checks": [{"command": "python3 -m unittest focused", "result": "pass"}],
        "risks": [],
        "retained_callers": [],
        "blockers": [],
    }
    data.update(over)
    return data


class Coordination(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        base = Path(self.tmp.name)
        self.ws = base / "ws"
        for rel in [
            "modules/finance/server/src",
            "modules/finance/ui/src",
            "scripts/local",
            "products/sales/ui/src",
        ]:
            (self.ws / rel).mkdir(parents=True, exist_ok=True)
        self.ws_resolved = self.ws.resolve()
        self.state = base / "state"
        self.lead_holder = None
        self.lead_token = None
        self.seq = 0

    def run_cli(self, *args):
        out = io.StringIO()
        with redirect_stdout(out):
            code = MOD.main(["--workspace", str(self.ws), "--state-dir", str(self.state), *args])
        text = out.getvalue()
        return code, (json.loads(text) if text.strip() else None)

    def acquire_lead(self, holder="lead-a"):
        code, payload = self.run_cli("lead", "acquire", "--holder", holder)
        self.assertEqual(code, 0, payload)
        self.lead_holder = holder
        self.lead_token = payload["lead"]["fencing_token"]
        return payload["lead"]

    def write_input(self, name, data):
        path = Path(self.tmp.name) / name
        path.write_text(json.dumps(data), encoding="utf-8")
        return path

    def grant(self, data=None, holder=None, token=None):
        data = assignment() if data is None else data
        self.seq += 1
        path = self.write_input(f"in-{self.seq}.json", data)
        return self.run_cli(
            "grant", "--assignment", str(path),
            "--lead-holder", holder or self.lead_holder or "lead-a",
            "--fencing-token", str(token if token is not None else self.lead_token),
        )

    def grant_ok(self, data=None):
        code, payload = self.grant(data)
        self.assertEqual(code, 0, payload)
        self.assertTrue(payload["ok"], payload)
        return payload

    def receipt_ok(self, task_id="T-1", data=None, lead_holder=None, fencing_token=None, task_token=None):
        path = self.write_input("receipt-" + task_id + ".json", receipt() if data is None else data)
        args = ["receipt", "--task-id", task_id, "--receipt", str(path)]
        if task_token is not None:
            args += ["--task-token", str(task_token)]
        else:
            args += ["--lead-holder", lead_holder or self.lead_holder or "lead-a", "--fencing-token", str(fencing_token if fencing_token is not None else self.lead_token)]
        return self.run_cli(*args)

    def release(self, task_id, allow_no_receipt=False, lead_holder=None, fencing_token=None, task_token=None):
        args = ["release", "--task-id", task_id]
        if allow_no_receipt:
            args.append("--allow-no-receipt")
        if task_token is not None:
            args += ["--task-token", str(task_token)]
        else:
            args += ["--lead-holder", lead_holder or self.lead_holder or "lead-a", "--fencing-token", str(fencing_token if fencing_token is not None else self.lead_token)]
        return self.run_cli(*args)

    def validated(self, data):
        return MOD.validate_assignment(data, self.ws_resolved, self.state.resolve())

    def test_grant_and_list(self):
        self.acquire_lead()
        self.grant_ok()
        code, payload = self.run_cli("list")
        self.assertEqual(code, 0, payload)
        self.assertEqual(payload["lead"]["holder"], "lead-a")
        self.assertEqual([item["task_id"] for item in payload["assignments"]], ["T-1"])
        self.assertEqual(payload["assignments"][0]["status"], "active")
        self.assertFalse(payload["assignments"][0]["has_receipt"])

    def test_missing_metadata_each_field(self):
        self.acquire_lead()
        for field in FIELDS:
            with self.subTest(field=field):
                data = assignment()
                del data[field]
                code, payload = self.grant(data)
                self.assertEqual(code, 1, payload)
                self.assertEqual(payload["error"]["code"], "MISSING_METADATA")
        for field in ["allowed_write_paths", "acceptance_criteria", "verification_commands"]:
            with self.subTest(empty=field):
                code, payload = self.grant(assignment(**{field: []}))
                self.assertEqual(code, 1, payload)
                self.assertEqual(payload["error"]["code"], "MISSING_METADATA")
        for field in ["product", "business_owner", "workflow", "github_issue", "worker_id", "independent_reviewer"]:
            with self.subTest(blank=field):
                code, payload = self.grant(assignment(**{field: "  "}))
                self.assertEqual(code, 1, payload)

    def test_unknown_field_rejected(self):
        self.acquire_lead()
        code, payload = self.grant(assignment(extra_field="x"))
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "UNKNOWN_FIELD")

    def test_reviewer_must_differ_from_worker(self):
        self.acquire_lead()
        code, payload = self.grant(assignment(independent_reviewer="worker-a"))
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "REVIEWER_NOT_DISTINCT")
        self.grant_ok(assignment(independent_reviewer="reviewer-b"))

    def test_invalid_sha_and_task_id(self):
        self.acquire_lead()
        for over, code_name in [
            ({"base_sha": "not-hex!"}, "INVALID_SHA"),
            ({"base_sha": "ab"}, "INVALID_SHA"),
            ({"base_sha": "deadbeef"}, "INVALID_SHA"),
            ({"task_id": "../evil"}, "INVALID_TASK_ID"),
            ({"task_id": "a/b"}, "INVALID_TASK_ID"),
            ({"task_id": "a..b"}, "INVALID_TASK_ID"),
        ]:
            with self.subTest(over=over):
                code, payload = self.grant(assignment(**over))
                self.assertEqual(code, 1, payload)
                self.assertEqual(payload["error"]["code"], code_name)

    def test_path_overlap_file_ancestor_sibling(self):
        self.acquire_lead()
        self.grant_ok(assignment(task_id="T-DIR", allowed_write_paths=["modules/finance/server/src"]))
        code, payload = self.grant(assignment(task_id="T-FILE", allowed_write_paths=["modules/finance/server/src/invoices.rs"]))
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "GRANT_CONFLICT")
        self.assertEqual(payload["error"]["conflicts"][0]["task_id"], "T-DIR")
        self.grant_ok(assignment(task_id="T-SIB", allowed_write_paths=["modules/finance/ui/src/page.rs"]))
        code, payload = self.grant(assignment(task_id="T-EXACT", allowed_write_paths=["modules/finance/server/src"]))
        self.assertEqual(code, 1, payload)

    def test_canonical_dotdot_slashes_and_duplicates(self):
        self.acquire_lead()
        self.grant_ok(assignment(task_id="T-A", allowed_write_paths=["modules/finance/server/src/invoices.rs"]))
        code, payload = self.grant(assignment(
            task_id="T-B",
            allowed_write_paths=["modules/finance/ui/../server/src//invoices.rs"],
        ))
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "GRANT_CONFLICT")
        with self.assertRaises(MOD.CoordError) as caught:
            self.validated(assignment(allowed_write_paths=["modules/finance/server/src/invoices.rs", "./modules/finance/server/src/invoices.rs"]))
        self.assertEqual(caught.exception.code, "DUPLICATE_PATH")

    def test_symlink_ancestor_conflict(self):
        real = self.ws / "modules/finance/server/src/real"
        real.mkdir(parents=True)
        link = self.ws / "link-src"
        link.symlink_to(real, target_is_directory=True)
        via_direct = MOD.canonical_rel(self.ws_resolved, self.state.resolve(), "modules/finance/server/src/real/invoices.rs", "allowed_write_paths")
        via_link = MOD.canonical_rel(self.ws_resolved, self.state.resolve(), "link-src/invoices.rs", "allowed_write_paths")
        self.assertEqual(via_direct, via_link)
        self.acquire_lead()
        self.grant_ok(assignment(task_id="T-REAL", allowed_write_paths=["modules/finance/server/src/real/invoices.rs"]))
        code, payload = self.grant(assignment(task_id="T-LINK", allowed_write_paths=["link-src/invoices.rs"]))
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "GRANT_CONFLICT")

    def test_paths_outside_workspace_rejected(self):
        outside = Path(self.tmp.name) / "outside"
        outside.mkdir()
        (outside / "secret.rs").write_text("x", encoding="utf-8")
        (self.ws / "escape").symlink_to(outside, target_is_directory=True)
        self.acquire_lead()
        for raw in ["../outside/secret.rs", "escape/secret.rs", "/etc/hosts", ".", "modules/../../outside/secret.rs"]:
            with self.subTest(raw=raw):
                with self.assertRaises(MOD.CoordError):
                    self.validated(assignment(allowed_write_paths=[raw]))

    def test_resource_conflict_and_reuse_after_release(self):
        self.acquire_lead()
        self.grant_ok(assignment(task_id="T-CARGO", allowed_write_paths=["modules/finance/server/src/a.rs"], resource_leases=["cargo"]))
        code, payload = self.grant(assignment(task_id="T-CARGO2", allowed_write_paths=["modules/finance/ui/src/b.rs"], resource_leases=["cargo"]))
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["conflicts"][0]["kind"], "resource")
        self.grant_ok(assignment(task_id="T-PG", allowed_write_paths=["modules/finance/ui/src/c.rs"], resource_leases=["postgres:erpx_dev_probe"]))
        code, _payload = self.release("T-CARGO", allow_no_receipt=True)
        self.assertEqual(code, 0)
        self.grant_ok(assignment(task_id="T-CARGO3", allowed_write_paths=["modules/finance/server/src/a.rs"], resource_leases=["cargo"]))

    def test_duplicate_task_active_and_reuse_after_release(self):
        self.acquire_lead()
        self.grant_ok()
        code, payload = self.grant(assignment(allowed_write_paths=["products/sales/ui/src/page.rs"]))
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "TASK_ID_ACTIVE")
        code, _payload = self.release("T-1", allow_no_receipt=True)
        self.assertEqual(code, 0)
        self.grant_ok(assignment(allowed_write_paths=["products/sales/ui/src/page.rs"]))

    def test_check_is_dry_run(self):
        self.acquire_lead()
        self.grant_ok()
        path = self.write_input("check.json", assignment(task_id="T-OTHER"))
        code, payload = self.run_cli("check", "--assignment", str(path))
        self.assertEqual(code, 1, payload)
        self.assertTrue(payload["conflicts"])
        code, listed = self.run_cli("list")
        self.assertEqual([item["task_id"] for item in listed["assignments"]], ["T-1"])
        path = self.write_input("check-ok.json", assignment(task_id="T-OTHER", allowed_write_paths=["products/sales/ui/src/page.rs"]))
        code, payload = self.run_cli("check", "--assignment", str(path))
        self.assertEqual(code, 0, payload)
        self.assertEqual(payload["conflicts"], [])

    def test_receipt_happy_and_changed_outside_allowed(self):
        self.acquire_lead()
        self.grant_ok()
        code, payload = self.receipt_ok(data=receipt(changed_paths=["products/sales/ui/src/page.rs"]))
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "CHANGED_PATH_NOT_ALLOWED")
        code, payload = self.receipt_ok(data=receipt(changed_paths=["modules/finance/server/src/../src/invoices.rs"]))
        self.assertEqual(code, 0, payload)
        self.assertEqual(payload["receipt"]["changed_paths"], ["modules/finance/server/src/invoices.rs"])
        code, listed = self.run_cli("list")
        self.assertTrue(listed["assignments"][0]["has_receipt"])

    def test_receipt_missing_field_and_bad_check_entry(self):
        self.acquire_lead()
        self.grant_ok()
        for mut in [
            lambda data: data.pop("tested_sha"),
            lambda data: data.pop("blockers"),
            lambda data: data.update(checks=[{"command": "x"}]),
            lambda data: data.update(checks=[123]),
            lambda data: data.update(tested_sha="zz"),
            lambda data: data.update(extra="x"),
        ]:
            data = receipt()
            mut(data)
            code, payload = self.receipt_ok(data=data)
            self.assertEqual(code, 1, payload)
            self.assertFalse(payload["ok"])

    def test_release_requires_receipt(self):
        self.acquire_lead()
        self.grant_ok()
        code, payload = self.release("T-1")
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "RECEIPT_REQUIRED")
        code, payload = self.receipt_ok()
        self.assertEqual(code, 0, payload)
        code, payload = self.release("T-1")
        self.assertEqual(code, 0, payload)
        code, payload = self.release("T-1", allow_no_receipt=True)
        self.assertEqual(code, 1, payload)

    def test_receipt_after_release_rejected(self):
        self.acquire_lead()
        self.grant_ok()
        code, _payload = self.release("T-1", allow_no_receipt=True)
        self.assertEqual(code, 0)
        code, payload = self.receipt_ok()
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "TASK_NOT_ACTIVE")

    def test_grant_requires_lead_and_second_lead_blocked(self):
        code, payload = self.grant(assignment(), holder="lead-a", token=1)
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "LEAD_REQUIRED")
        self.acquire_lead()
        code, payload = self.run_cli("lead", "acquire", "--holder", "lead-b")
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "LEAD_HELD")
        code, payload = self.run_cli("lead", "acquire", "--holder", "lead-a")
        self.assertEqual(code, 0, payload)
        self.assertEqual(payload["lead"]["fencing_token"], self.lead_token)

    def test_lead_release_invalidates_token(self):
        lead = self.acquire_lead()
        code, payload = self.run_cli("lead", "release", "--holder", "lead-a", "--token", str(lead["fencing_token"] + 9))
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "STALE_LEAD_TOKEN")
        code, payload = self.run_cli("lead", "release", "--holder", "lead-a", "--token", str(lead["fencing_token"]))
        self.assertEqual(code, 0, payload)
        code, payload = self.grant(assignment(), holder="lead-a", token=lead["fencing_token"])
        self.assertEqual(code, 1, payload)
        self.assertIn(payload["error"]["code"], ("LEAD_REQUIRED", "STALE_LEAD_TOKEN"))
        fresh = self.acquire_lead("lead-b")
        self.assertGreater(fresh["fencing_token"], lead["fencing_token"])
        code, payload = self.grant(assignment(), holder="lead-a", token=lead["fencing_token"])
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "STALE_LEAD_TOKEN")
        self.grant_ok(assignment())

    def test_handoff_blocked_then_transfer(self):
        lead = self.acquire_lead()
        self.grant_ok(assignment(task_id="T-1"))
        code, payload = self.run_cli("lead", "begin-handoff", "--from", "lead-b", "--to", "lead-b")
        self.assertEqual(code, 1, payload)
        code, payload = self.run_cli("lead", "begin-handoff", "--from", "lead-a", "--to", "lead-b", "--reason", "rotation")
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "STALE_LEAD_TOKEN")
        code, payload = self.run_cli("lead", "begin-handoff", "--from", "lead-a", "--to", "lead-b", "--reason", "rotation", "--token", str(lead["fencing_token"] + 9))
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "STALE_LEAD_TOKEN")
        code, payload = self.run_cli("lead", "begin-handoff", "--from", "lead-a", "--to", "lead-b", "--reason", "rotation", "--token", str(lead["fencing_token"]))
        self.assertEqual(code, 0, payload)
        self.assertEqual(payload["lead"]["state"], "draining")
        self.assertFalse(payload["lead"]["handoff"]["accepted"])
        code, payload = self.grant(assignment(task_id="T-2", allowed_write_paths=["products/sales/ui/src/page.rs"]))
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "HANDOFF_IN_PROGRESS")
        code, payload = self.run_cli("lead", "complete-handoff", "--from", "lead-a", "--to", "lead-b", "--token", str(lead["fencing_token"]))
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "HANDOFF_NOT_ACCEPTED")
        code, payload = self.run_cli("lead", "accept-handoff", "--holder", "lead-a", "--verified-sha", SHA)
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "HANDOFF_MISMATCH")
        code, payload = self.run_cli("lead", "accept-handoff", "--holder", "lead-b")
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "ATTESTATION_REQUIRED")
        code, payload = self.run_cli("lead", "accept-handoff", "--holder", "lead-b", "--verified-sha", "deadbeef")
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "INVALID_SHA")
        code, payload = self.run_cli("lead", "accept-handoff", "--holder", "lead-b", "--verified-sha", SHA, "--wip", "clean")
        self.assertEqual(code, 0, payload)
        self.assertTrue(payload["lead"]["handoff"]["accepted"])
        code, payload = self.run_cli("lead", "complete-handoff", "--from", "lead-a", "--to", "lead-b", "--token", str(lead["fencing_token"]))
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "HANDOFF_BLOCKED")
        self.assertEqual(payload["error"]["pending_tasks"], ["T-1"])
        code, payload = self.run_cli(
            "lead", "complete-handoff", "--from", "lead-a", "--to", "lead-b",
            "--token", str(lead["fencing_token"]), "--transfer-task", "T-1",
        )
        self.assertEqual(code, 0, payload)
        self.assertEqual(payload["lead"]["holder"], "lead-b")
        self.assertGreater(payload["lead"]["fencing_token"], lead["fencing_token"])
        self.assertEqual(payload["attestation"]["verified_sha"], SHA)
        self.assertEqual(payload["lead"]["handoff_attestation"]["verified_sha"], SHA)
        self.lead_holder = "lead-b"
        self.lead_token = payload["lead"]["fencing_token"]
        code, payload = self.grant(assignment(task_id="T-3", allowed_write_paths=["products/sales/ui/src/page.rs"]), holder="lead-a", token=lead["fencing_token"])
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "STALE_LEAD_TOKEN")
        self.grant_ok(assignment(task_id="T-3", allowed_write_paths=["products/sales/ui/src/page.rs"]))

    def test_handoff_wrong_token_and_abort(self):
        lead = self.acquire_lead()
        code, _payload = self.run_cli("lead", "begin-handoff", "--from", "lead-a", "--to", "lead-b", "--token", str(lead["fencing_token"]))
        self.assertEqual(code, 0)
        code, payload = self.run_cli("lead", "complete-handoff", "--from", "lead-a", "--to", "lead-b", "--token", "999")
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "STALE_LEAD_TOKEN")
        code, payload = self.run_cli("lead", "abort-handoff", "--holder", "lead-a", "--token", str(lead["fencing_token"]))
        self.assertEqual(code, 0, payload)
        self.assertEqual(payload["lead"]["state"], "active")
        self.grant_ok(assignment())

    def test_concurrent_grants_exactly_one_wins(self):
        lead = self.acquire_lead()
        state = self.state.resolve()
        prepared = [
            self.validated(assignment(task_id=f"T-{index}", worker_id=f"worker-{index}", independent_reviewer=f"reviewer-{index}"))
            for index in range(8)
        ]

        def attempt(item):
            try:
                MOD.grant_assignment(state, item, "lead-a", lead["fencing_token"])
                return "granted"
            except MOD.CoordError as exc:
                return exc.code

        with ThreadPoolExecutor(max_workers=8) as pool:
            results = list(pool.map(attempt, prepared))
        self.assertEqual(results.count("granted"), 1, results)
        self.assertEqual(results.count("GRANT_CONFLICT"), 7, results)

    def test_concurrent_distinct_paths_all_win(self):
        lead = self.acquire_lead()
        state = self.state.resolve()
        prepared = [
            self.validated(assignment(
                task_id=f"T-{index}",
                worker_id=f"worker-{index}",
                independent_reviewer=f"reviewer-{index}",
                allowed_write_paths=[f"modules/finance/server/src/file-{index}.rs"],
                resource_leases=[f"browser:session-{index}"],
            ))
            for index in range(8)
        ]

        def attempt(item):
            MOD.grant_assignment(state, item, "lead-a", lead["fencing_token"])
            return item["task_id"]

        with ThreadPoolExecutor(max_workers=8) as pool:
            results = list(pool.map(attempt, prepared))
        self.assertEqual(sorted(results), [f"T-{index}" for index in range(8)])

    @unittest.skipIf(os.name != "posix", "POSIX file modes only")
    def test_private_state_modes_and_default_dir(self):
        expected = self.ws_resolved / ".scratch" / "dev" / "coordination"
        self.assertEqual(MOD.default_state_dir(self.ws_resolved), expected)
        self.acquire_lead()
        self.grant_ok()
        self.assertEqual(stat.S_IMODE(self.state.stat().st_mode), 0o700)
        self.assertEqual(stat.S_IMODE((self.state / "lead.json").stat().st_mode), 0o600)
        record = self.state / "assignments" / "T-1.json"
        self.assertEqual(stat.S_IMODE(record.parent.stat().st_mode), 0o700)
        self.assertEqual(stat.S_IMODE(record.stat().st_mode), 0o600)

    def test_state_dir_write_path_rejected(self):
        inside = self.ws_resolved / ".scratch" / "dev" / "coordination"
        with self.assertRaises(MOD.CoordError) as caught:
            MOD.validate_assignment(
                assignment(allowed_write_paths=[".scratch/dev/coordination/lead.json"]),
                self.ws_resolved,
                inside,
            )
        self.assertEqual(caught.exception.code, "PATH_IN_STATE_DIR")

    def test_cli_subprocess_smoke(self):
        common = [sys.executable, str(SCRIPT), "--workspace", str(self.ws), "--state-dir", str(self.state)]
        acquired = subprocess.run([*common, "lead", "acquire", "--holder", "lead-a"], capture_output=True, text=True, timeout=60)
        self.assertEqual(acquired.returncode, 0, acquired.stdout + acquired.stderr)
        token = json.loads(acquired.stdout)["lead"]["fencing_token"]
        path = self.write_input("subprocess.json", assignment())
        granted = subprocess.run(
            [*common, "grant", "--assignment", str(path), "--lead-holder", "lead-a", "--fencing-token", str(token)],
            capture_output=True, text=True, timeout=60,
        )
        self.assertEqual(granted.returncode, 0, granted.stdout + granted.stderr)
        listed = subprocess.run([*common, "list"], capture_output=True, text=True, timeout=60)
        self.assertEqual(listed.returncode, 0, listed.stdout + listed.stderr)
        self.assertEqual(json.loads(listed.stdout)["assignments"][0]["task_id"], "T-1")

    def test_case_variant_path_resource_and_task_conflicts(self):
        self.acquire_lead()
        self.grant_ok(assignment(task_id="T-CASE", allowed_write_paths=["Modules/Finance/Server/Src/Invoices.rs"], resource_leases=["Cargo"]))
        code, payload = self.grant(assignment(task_id="T-LOWER", allowed_write_paths=["modules/finance/server/src/invoices.rs"]))
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "GRANT_CONFLICT")
        code, payload = self.grant(assignment(task_id="t-case", allowed_write_paths=["products/sales/ui/src/page.rs"]))
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "TASK_ID_ACTIVE")
        code, payload = self.grant(assignment(task_id="T-RES", allowed_write_paths=["products/sales/ui/src/page.rs"], resource_leases=["cargo"]))
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["conflicts"][0]["kind"], "resource")
        with self.assertRaises(MOD.CoordError) as caught:
            self.validated(assignment(allowed_write_paths=["modules/finance/server/src/invoices.rs", "Modules/Finance/Server/Src/INVOICES.RS"]))
        self.assertEqual(caught.exception.code, "DUPLICATE_PATH")
        code, payload = self.receipt_ok(task_id="T-CASE", data=receipt(changed_paths=["MODULES/FINANCE/SERVER/SRC/INVOICES.RS"]))
        self.assertEqual(code, 0, payload)
        self.assertEqual(payload["receipt"]["changed_paths"], ["modules/finance/server/src/invoices.rs"])

    def test_unicode_normalization_path_collision(self):
        self.acquire_lead()
        nfc = unicodedata.normalize("NFC", "café.rs")
        nfd = unicodedata.normalize("NFD", "café.rs")
        self.assertNotEqual(nfc, nfd)
        nfc_path = f"modules/finance/server/src/{nfc}"
        nfd_path = f"modules/finance/server/src/{nfd}"
        self.assertEqual(
            MOD.canonical_rel(self.ws_resolved, self.state.resolve(), nfc_path, "allowed_write_paths"),
            MOD.canonical_rel(self.ws_resolved, self.state.resolve(), nfd_path, "allowed_write_paths"),
        )
        with self.assertRaises(MOD.CoordError) as caught:
            self.validated(assignment(allowed_write_paths=[nfc_path, nfd_path]))
        self.assertEqual(caught.exception.code, "DUPLICATE_PATH")
        self.grant_ok(assignment(task_id="T-NFC", allowed_write_paths=[nfc_path]))
        code, payload = self.grant(assignment(task_id="T-NFD", allowed_write_paths=[nfd_path]))
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "GRANT_CONFLICT")
        nfd_dir = unicodedata.normalize("NFD", "café-dir")
        nfc_dir = unicodedata.normalize("NFC", "café-dir")
        self.grant_ok(assignment(task_id="T-DIRNFD", allowed_write_paths=[f"modules/finance/server/src/{nfd_dir}"]))
        code, payload = self.grant(assignment(task_id="T-DIRFILE", allowed_write_paths=[f"modules/finance/server/src/{nfc_dir}/invoices.rs"]))
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "GRANT_CONFLICT")
        code, payload = self.receipt_ok(task_id="T-NFC", data=receipt(changed_paths=[nfd_path]))
        self.assertEqual(code, 0, payload)
        self.assertEqual(payload["receipt"]["changed_paths"], [nfc_path.casefold()])

    def test_git_glob_and_prefix_sibling_paths(self):
        self.acquire_lead()
        for raw in [".git/config", ".GIT/config", "modules/finance/.git/config", "modules/finance/server/src/*.rs", "modules/finance/server/src/?.rs", "modules/finance/server/src/[ab].rs"]:
            with self.subTest(raw=raw):
                with self.assertRaises(MOD.CoordError):
                    self.validated(assignment(allowed_write_paths=[raw]))
        self.grant_ok(assignment(task_id="T-SRC", allowed_write_paths=["modules/finance/server/src"]))
        self.grant_ok(assignment(task_id="T-SRC2", allowed_write_paths=["modules/finance/server/src2/file.rs"]))

    def test_receipt_integrity_overwrite_empty_checks_short_sha(self):
        self.acquire_lead()
        self.grant_ok()
        code, payload = self.receipt_ok(data=receipt(checks=[]))
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "INVALID_RECEIPT")
        code, payload = self.receipt_ok(data=receipt(tested_sha="deadbeef"))
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "INVALID_SHA")
        code, payload = self.receipt_ok(data=receipt(tested_sha=SHA[:7]))
        self.assertEqual(code, 1, payload)
        code, payload = self.receipt_ok()
        self.assertEqual(code, 0, payload)
        code, payload = self.receipt_ok()
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "RECEIPT_EXISTS")

    def test_receipt_and_release_require_auth(self):
        lead = self.acquire_lead()
        self.grant_ok(assignment(task_id="T-1"))
        self.grant_ok(assignment(task_id="T-2", allowed_write_paths=["products/sales/ui/src/page.rs"]))
        path = self.write_input("receipt-noauth.json", receipt())
        code, payload = self.run_cli("receipt", "--task-id", "T-1", "--receipt", str(path))
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "AUTH_REQUIRED")
        code, payload = self.receipt_ok(fencing_token=lead["fencing_token"] + 9)
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "STALE_LEAD_TOKEN")
        code, payload = self.receipt_ok(task_token=lead["fencing_token"] + 9)
        self.assertEqual(code, 1, payload)
        code, payload = self.receipt_ok(task_token=lead["fencing_token"])
        self.assertEqual(code, 0, payload)
        code, payload = self.run_cli("release", "--task-id", "T-2", "--allow-no-receipt")
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "AUTH_REQUIRED")
        code, payload = self.release("T-2", allow_no_receipt=True, lead_holder="lead-x", fencing_token=lead["fencing_token"])
        self.assertEqual(code, 1, payload)
        code, payload = self.release("T-2", allow_no_receipt=True, task_token=lead["fencing_token"])
        self.assertEqual(code, 0, payload)

    def test_stale_ex_lead_cannot_receipt_or_release_after_transfer(self):
        lead = self.acquire_lead()
        self.grant_ok(assignment(task_id="T-1"))
        code, payload = self.run_cli("lead", "begin-handoff", "--from", "lead-a", "--to", "lead-b", "--token", str(lead["fencing_token"]))
        self.assertEqual(code, 0, payload)
        code, payload = self.run_cli("lead", "accept-handoff", "--holder", "lead-b", "--verified-sha", SHA)
        self.assertEqual(code, 0, payload)
        code, payload = self.run_cli("lead", "complete-handoff", "--from", "lead-a", "--to", "lead-b", "--token", str(lead["fencing_token"]), "--transfer-task", "T-1")
        self.assertEqual(code, 0, payload)
        new_token = payload["lead"]["fencing_token"]
        code, payload = self.receipt_ok(lead_holder="lead-a", fencing_token=lead["fencing_token"])
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "STALE_LEAD_TOKEN")
        code, payload = self.release("T-1", allow_no_receipt=True, lead_holder="lead-a", fencing_token=lead["fencing_token"])
        self.assertEqual(code, 1, payload)
        code, payload = self.release("T-1", allow_no_receipt=True, task_token=lead["fencing_token"])
        self.assertEqual(code, 1, payload)
        self.lead_holder = "lead-b"
        self.lead_token = new_token
        code, payload = self.receipt_ok()
        self.assertEqual(code, 0, payload)

    def test_stale_task_token_after_lead_release_reacquire(self):
        lead = self.acquire_lead()
        old = lead["fencing_token"]
        self.grant_ok(assignment(task_id="T-1"))
        self.grant_ok(assignment(task_id="T-2", allowed_write_paths=["products/sales/ui/src/page.rs"]))
        self.grant_ok(assignment(task_id="T-3", allowed_write_paths=["modules/finance/server/src/other.rs"]))
        code, payload = self.receipt_ok(task_id="T-3", data=receipt(changed_paths=["modules/finance/server/src/other.rs"]), task_token=old)
        self.assertEqual(code, 0, payload)
        code, payload = self.run_cli("lead", "release", "--holder", "lead-a", "--token", str(old))
        self.assertEqual(code, 0, payload)
        code, payload = self.receipt_ok(task_id="T-1", task_token=old)
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "STALE_LEAD_TOKEN")
        code, payload = self.release("T-2", allow_no_receipt=True, task_token=old)
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "STALE_LEAD_TOKEN")
        fresh = self.acquire_lead("lead-b")
        self.assertGreater(fresh["fencing_token"], old)
        code, payload = self.receipt_ok(task_id="T-1", task_token=old)
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "STALE_LEAD_TOKEN")
        code, payload = self.release("T-2", allow_no_receipt=True, task_token=old)
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "STALE_LEAD_TOKEN")
        code, payload = self.receipt_ok(task_id="T-1", task_token=fresh["fencing_token"])
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "STALE_LEAD_TOKEN")
        code, payload = self.receipt_ok(task_id="T-1")
        self.assertEqual(code, 0, payload)
        code, payload = self.release("T-2", allow_no_receipt=True)
        self.assertEqual(code, 0, payload)

    def test_handoff_fault_rolls_back(self):
        lead = self.acquire_lead()
        self.grant_ok(assignment(task_id="T-1"))
        self.grant_ok(assignment(task_id="T-2", allowed_write_paths=["products/sales/ui/src/page.rs"]))
        code, _payload = self.run_cli("lead", "begin-handoff", "--from", "lead-a", "--to", "lead-b", "--token", str(lead["fencing_token"]))
        self.assertEqual(code, 0)
        code, _payload = self.run_cli("lead", "accept-handoff", "--holder", "lead-b", "--verified-sha", SHA)
        self.assertEqual(code, 0)
        real_write = MOD.write_json_atomic
        state = self.state.resolve()

        def failing_lead_write(path, data):
            if Path(path).name == "lead.json" and data.get("holder") == "lead-b":
                raise OSError("injected lead write failure")
            return real_write(path, data)

        MOD.write_json_atomic = failing_lead_write
        try:
            with self.assertRaises(OSError):
                MOD.lead_complete_handoff(state, "lead-a", "lead-b", lead["fencing_token"], ["T-1", "T-2"])
        finally:
            MOD.write_json_atomic = real_write
        code, listed = self.run_cli("list")
        self.assertEqual(code, 0, listed)
        self.assertEqual(listed["lead"]["state"], "draining")
        self.assertEqual(listed["lead"]["holder"], "lead-a")
        self.assertEqual({item["lead_holder"] for item in listed["assignments"]}, {"lead-a"})
        self.assertEqual({item["fencing_token"] for item in listed["assignments"]}, {lead["fencing_token"]})
        counts = {"n": 0}

        def failing_second_write(path, data):
            if Path(path).name in ("T-1.json", "T-2.json") and data.get("lead_holder") == "lead-b":
                counts["n"] += 1
                if counts["n"] == 2:
                    raise OSError("injected assignment write failure")
            return real_write(path, data)

        MOD.write_json_atomic = failing_second_write
        try:
            with self.assertRaises(OSError):
                MOD.lead_complete_handoff(state, "lead-a", "lead-b", lead["fencing_token"], ["T-1", "T-2"])
        finally:
            MOD.write_json_atomic = real_write
        code, listed = self.run_cli("list")
        self.assertEqual(listed["lead"]["state"], "draining")
        self.assertEqual({item["lead_holder"] for item in listed["assignments"]}, {"lead-a"})
        code, payload = self.run_cli(
            "lead", "complete-handoff", "--from", "lead-a", "--to", "lead-b",
            "--token", str(lead["fencing_token"]), "--transfer-task", "T-1", "--transfer-task", "T-2",
        )
        self.assertEqual(code, 0, payload)
        self.assertEqual(payload["lead"]["holder"], "lead-b")

    def test_abort_rolls_back_stamped_records(self):
        lead = self.acquire_lead()
        self.grant_ok()
        code, _payload = self.run_cli("lead", "begin-handoff", "--from", "lead-a", "--to", "lead-b", "--token", str(lead["fencing_token"]))
        self.assertEqual(code, 0)
        record_path = self.state / "assignments" / "T-1.json"
        record = json.loads(record_path.read_text(encoding="utf-8"))
        record["lead_holder"] = "lead-b"
        record["fencing_token"] = lead["fencing_token"] + 1
        record_path.write_text(json.dumps(record), encoding="utf-8")
        code, payload = self.run_cli("lead", "abort-handoff", "--holder", "lead-a", "--token", str(lead["fencing_token"]))
        self.assertEqual(code, 0, payload)
        code, listed = self.run_cli("list")
        self.assertEqual(listed["lead"]["state"], "active")
        self.assertEqual(listed["assignments"][0]["lead_holder"], "lead-a")
        self.assertEqual(listed["assignments"][0]["fencing_token"], lead["fencing_token"])

    def test_corrupt_assignment_records_rejected_as_json_error(self):
        self.acquire_lead()
        self.grant_ok()
        record_path = self.state / "assignments" / "T-1.json"
        original = record_path.read_text(encoding="utf-8")
        mutations = [
            lambda data: data.pop("allowed_write_paths"),
            lambda data: data.update(allowed_write_paths="oops"),
            lambda data: data.update(fencing_token="x"),
            lambda data: data.update(base_sha="deadbeef"),
            lambda data: data.update(receipt={"bogus": 1}),
            lambda data: data.update(extra_field="x"),
            lambda data: data.update(status="weird"),
        ]
        for mutate in mutations:
            data = json.loads(original)
            mutate(data)
            record_path.write_text(json.dumps(data), encoding="utf-8")
            code, payload = self.run_cli("list")
            self.assertEqual(code, 1, payload)
            self.assertEqual(payload["error"]["code"], "ASSIGNMENT_STATE_CORRUPT")
        record_path.write_text(original, encoding="utf-8")
        code, payload = self.run_cli("list")
        self.assertEqual(code, 0, payload)

    def test_subprocess_concurrent_grants_exactly_one_wins(self):
        lead = self.acquire_lead()
        common = [sys.executable, str(SCRIPT), "--workspace", str(self.ws), "--state-dir", str(self.state)]
        procs = []
        for index in range(4):
            path = self.write_input(f"race-{index}.json", assignment(task_id=f"T-RACE-{index}", worker_id=f"worker-{index}", independent_reviewer=f"reviewer-{index}"))
            procs.append(subprocess.Popen(
                [*common, "grant", "--assignment", str(path), "--lead-holder", "lead-a", "--fencing-token", str(lead["fencing_token"])],
                stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
            ))
        results = []
        for proc in procs:
            out, err = proc.communicate(timeout=60)
            results.append((proc.returncode, json.loads(out) if out.strip() else {"stderr": err}))
        winners = [item for item in results if item[0] == 0]
        losers = [item for item in results if item[0] == 1]
        self.assertEqual(len(winners), 1, results)
        self.assertEqual(len(losers), 3, results)
        for _code, payload in losers:
            self.assertEqual(payload["error"]["code"], "GRANT_CONFLICT")

    def test_lead_cannot_be_worker(self):
        self.acquire_lead()
        for worker in ["lead-a", "LEAD-A"]:
            with self.subTest(worker=worker):
                code, payload = self.grant(assignment(worker_id=worker))
                self.assertEqual(code, 1, payload)
                self.assertEqual(payload["error"]["code"], "LEAD_AS_WORKER")
                with self.assertRaises(MOD.CoordError) as caught:
                    self.validated(assignment(worker_id=worker))
                self.assertEqual(caught.exception.code, "LEAD_AS_WORKER")
        self.grant_ok(assignment(worker_id="worker-a"))

    def test_handoff_target_cannot_be_transferred_worker(self):
        lead = self.acquire_lead()
        self.grant_ok(assignment(task_id="T-1"))
        code, payload = self.run_cli("lead", "begin-handoff", "--from", "lead-a", "--to", "worker-a", "--token", str(lead["fencing_token"]))
        self.assertEqual(code, 0, payload)
        code, payload = self.run_cli("lead", "accept-handoff", "--holder", "worker-a", "--verified-sha", SHA)
        self.assertEqual(code, 0, payload)
        code, payload = self.run_cli("lead", "complete-handoff", "--from", "lead-a", "--to", "worker-a", "--token", str(lead["fencing_token"]), "--transfer-task", "T-1")
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "LEAD_AS_WORKER")
        code, listed = self.run_cli("list")
        self.assertEqual(listed["lead"]["state"], "draining")
        self.assertEqual(listed["lead"]["holder"], "lead-a")

    def test_active_worker_cap_64(self):
        lead = self.acquire_lead()
        state = self.state.resolve()
        self.assertEqual(MOD.MAX_ACTIVE_WORKERS, 64)
        for index in range(64):
            item = self.validated(assignment(
                task_id=f"T-CAP-{index}",
                worker_id=f"worker-{index}",
                independent_reviewer=f"reviewer-{index}",
                allowed_write_paths=[f"modules/finance/server/src/cap-{index}.rs"],
            ))
            MOD.grant_assignment(state, item, "lead-a", lead["fencing_token"])
        sixty_fifth = self.validated(assignment(
            task_id="T-CAP-64",
            worker_id="worker-64",
            independent_reviewer="reviewer-64",
            allowed_write_paths=["modules/finance/server/src/cap-64.rs"],
        ))
        with self.assertRaises(MOD.CoordError) as caught:
            MOD.grant_assignment(state, sixty_fifth, "lead-a", lead["fencing_token"])
        self.assertEqual(caught.exception.code, "WORKER_CAP_EXCEEDED")
        self.assertEqual(caught.exception.details, {"active_workers": 64, "limit": 64})
        code, payload = self.release("T-CAP-0", allow_no_receipt=True)
        self.assertEqual(code, 0, payload)
        MOD.grant_assignment(state, sixty_fifth, "lead-a", lead["fencing_token"])

    def test_resource_namespace_overlaps(self):
        cases = [
            ("cargo", "cargo:target", True),
            ("cargo:target", "cargo", True),
            ("cargo", "cargo", True),
            ("CARGO", "cargo:target", True),
            ("cargo:a", "cargo:b", False),
            ("cargo:target", "cargo:build", False),
            ("cargo", "cargo-check", False),
            ("browser:session-1", "browser:session-10", False),
            ("postgres:db", "postgres", True),
            ("postgres:a/b", "postgres:a", True),
            ("postgres:a/b", "postgres:a/c", False),
        ]
        for first, second, expected in cases:
            with self.subTest(first=first, second=second):
                self.assertEqual(MOD.resource_overlaps(first, second), expected)

    def test_resource_namespace_conflict_and_disjoint_siblings(self):
        self.acquire_lead()
        self.grant_ok(assignment(task_id="T-CARGO", allowed_write_paths=["modules/finance/server/src/a.rs"], resource_leases=["cargo"]))
        self.grant_ok(assignment(task_id="T-SIB-A", allowed_write_paths=["modules/finance/ui/src/a.rs"], resource_leases=["cargo-check"]))
        code, payload = self.grant(assignment(task_id="T-SUB", allowed_write_paths=["modules/finance/ui/src/b.rs"], resource_leases=["cargo:target"]))
        self.assertEqual(code, 1, payload)
        self.assertEqual(payload["error"]["code"], "GRANT_CONFLICT")
        self.assertEqual(payload["error"]["conflicts"][0]["kind"], "resource")
        self.assertEqual(payload["error"]["conflicts"][0]["task_id"], "T-CARGO")
        self.grant_ok(assignment(task_id="T-SIB-B", allowed_write_paths=["modules/finance/ui/src/c.rs"], resource_leases=["browser:session-2"]))
        self.grant_ok(assignment(task_id="T-SIB-C", allowed_write_paths=["modules/finance/ui/src/d.rs"], resource_leases=["browser:session-20"]))
        path = self.write_input("check-ns.json", assignment(task_id="T-CHECK-NS", allowed_write_paths=["products/sales/ui/src/page.rs"], resource_leases=["cargo:target"]))
        code, payload = self.run_cli("check", "--assignment", str(path))
        self.assertEqual(code, 1, payload)
        self.assertTrue(any(item["kind"] == "resource" for item in payload["conflicts"]))


if __name__ == "__main__":
    unittest.main()
