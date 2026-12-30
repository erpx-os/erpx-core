#!/usr/bin/env python3
import argparse
import contextlib
import copy
import json
import os
import re
import sys
import time
import unicodedata
from datetime import datetime, timezone
from pathlib import Path

try:
    import fcntl
except ImportError:
    fcntl = None

ASSIGNMENT_FIELDS = {
    "task_id",
    "github_issue",
    "product",
    "business_owner",
    "workflow",
    "base_sha",
    "worker_id",
    "allowed_write_paths",
    "read_only_dependencies",
    "required_contracts",
    "resource_leases",
    "acceptance_criteria",
    "verification_commands",
    "independent_reviewer",
}
RECEIPT_FIELDS = {"changed_paths", "tested_sha", "checks", "risks", "retained_callers", "blockers"}
TASK_ID_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$")
SHA_RE = re.compile(r"^(?:[0-9a-fA-F]{40}|[0-9a-fA-F]{64})$")
RESOURCE_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._:/-]*$")
MAX_ACTIVE_WORKERS = 64


class CoordError(Exception):
    def __init__(self, code, message, details=None):
        super().__init__(message)
        self.code = code
        self.message = message
        self.details = details or {}


def now_iso():
    return datetime.now(timezone.utc).isoformat()


def workspace_root(value=None):
    raw = value or os.environ.get("ERPX_WORKSPACE_ROOT")
    if raw:
        return Path(raw).expanduser().resolve()
    return Path(__file__).resolve().parents[2]


def default_state_dir(workspace):
    return Path(workspace) / ".scratch" / "dev" / "coordination"


def resolve_state_dir(workspace, value=None):
    raw = value or os.environ.get("ERPX_COORDINATION_DIR")
    if raw:
        return Path(raw).expanduser().resolve()
    return default_state_dir(workspace).resolve()


def ensure_private_dir(path):
    path.mkdir(parents=True, exist_ok=True, mode=0o700)
    try:
        os.chmod(path, 0o700)
    except OSError:
        pass
    return path


def write_json_atomic(path, data):
    ensure_private_dir(path.parent)
    tmp = path.parent / (path.name + ".tmp." + str(os.getpid()))
    fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as handle:
            handle.write(json.dumps(data, indent=2, sort_keys=True) + "\n")
            handle.flush()
            os.fsync(handle.fileno())
    except BaseException:
        with contextlib.suppress(OSError):
            os.unlink(tmp)
        raise
    os.replace(tmp, path)
    try:
        os.chmod(path, 0o600)
    except OSError:
        pass


def read_json_file(path):
    try:
        return json.loads(Path(path).read_text(encoding="utf-8"))
    except json.JSONDecodeError as exc:
        raise CoordError("INVALID_JSON", f"{path}: invalid JSON: {exc}") from exc
    except UnicodeDecodeError as exc:
        raise CoordError("INVALID_JSON", f"{path}: invalid UTF-8: {exc}") from exc


@contextlib.contextmanager
def state_lock(state_dir):
    ensure_private_dir(state_dir)
    if fcntl is not None:
        fd = os.open(state_dir / "coordination.lock", os.O_RDWR | os.O_CREAT, 0o600)
        try:
            fcntl.flock(fd, fcntl.LOCK_EX)
            yield
        finally:
            with contextlib.suppress(OSError):
                fcntl.flock(fd, fcntl.LOCK_UN)
            os.close(fd)
    else:
        lock_dir = state_dir / "coordination.lockdir"
        for _ in range(600):
            try:
                lock_dir.mkdir(mode=0o700)
                break
            except FileExistsError:
                time.sleep(0.05)
        else:
            raise CoordError("LOCK_TIMEOUT", "coordination lock acquire timed out")
        try:
            yield
        finally:
            with contextlib.suppress(OSError):
                lock_dir.rmdir()


def fold(value):
    return unicodedata.normalize("NFC", unicodedata.normalize("NFC", value).casefold())


def canonical_rel(workspace, state_dir, raw, label):
    if not isinstance(raw, str) or not raw.strip() or "\x00" in raw:
        raise CoordError("INVALID_PATH", f"{label}: path must be a non-empty string")
    if any(char in raw for char in "*?["):
        raise CoordError("INVALID_PATH", f"{label}: glob patterns are not allowed: {raw!r}")
    candidate = Path(raw).expanduser()
    if not candidate.is_absolute():
        candidate = Path(workspace) / candidate
    try:
        resolved = candidate.resolve()
    except (OSError, RuntimeError) as exc:
        raise CoordError("INVALID_PATH", f"{label}: cannot resolve {raw!r}: {exc}") from exc
    try:
        rel = resolved.relative_to(Path(workspace))
    except ValueError as exc:
        raise CoordError("PATH_OUTSIDE_WORKSPACE", f"{label}: {raw!r} resolves outside workspace") from exc
    if rel.as_posix() == ".":
        raise CoordError("PATH_IS_WORKSPACE_ROOT", f"{label}: {raw!r} is the workspace root")
    value = fold(rel.as_posix())
    if ".git" in [fold(part) for part in rel.parts]:
        raise CoordError("PATH_IN_GIT_DIR", f"{label}: {raw!r} is inside .git")
    state_resolved = Path(state_dir)
    if state_resolved.is_relative_to(Path(workspace)):
        state_rel = fold(state_resolved.relative_to(Path(workspace)).as_posix())
        if value == state_rel or value.startswith(state_rel + "/"):
            raise CoordError("PATH_IN_STATE_DIR", f"{label}: {raw!r} is inside coordination state")
    return value


def overlaps(first, second):
    first = fold(first)
    second = fold(second)
    return first == second or first.startswith(second + "/") or second.startswith(first + "/")


def contains(outer, inner):
    outer = fold(outer)
    inner = fold(inner)
    return inner == outer or inner.startswith(outer + "/")


def resource_segments(value):
    return [part for part in re.split(r"[:/]+", fold(value)) if part]


def resource_overlaps(first, second):
    first_parts = resource_segments(first)
    second_parts = resource_segments(second)
    if not first_parts or not second_parts:
        return False
    shortest, longest = (first_parts, second_parts) if len(first_parts) <= len(second_parts) else (second_parts, first_parts)
    return longest[:len(shortest)] == shortest


def require_text(data, key):
    value = data.get(key)
    if not isinstance(value, str) or not value.strip():
        raise CoordError("MISSING_METADATA", f"{key} must be a non-empty string")
    return value.strip()


def require_text_list(data, key, allow_empty):
    value = data.get(key)
    if not isinstance(value, list):
        raise CoordError("MISSING_METADATA", f"{key} must be a list")
    cleaned = []
    for item in value:
        if not isinstance(item, str) or not item.strip():
            raise CoordError("MISSING_METADATA", f"{key} entries must be non-empty strings")
        cleaned.append(item.strip())
    if not allow_empty and not cleaned:
        raise CoordError("MISSING_METADATA", f"{key} must not be empty")
    return cleaned


def require_sha(data, key):
    value = require_text(data, key)
    if not SHA_RE.match(value):
        raise CoordError("INVALID_SHA", f"{key} must be a full 40- or 64-character hex SHA")
    return value.lower()


def check_exact_fields(data, required, label):
    if not isinstance(data, dict):
        raise CoordError("INVALID_SHAPE", f"{label} must be a JSON object")
    keys = set(data)
    missing = sorted(required - keys)
    unknown = sorted(keys - required)
    if missing:
        raise CoordError("MISSING_METADATA", f"{label} missing fields: {', '.join(missing)}", {"missing": missing})
    if unknown:
        raise CoordError("UNKNOWN_FIELD", f"{label} unknown fields: {', '.join(unknown)}", {"unknown": unknown})


def validate_assignment(data, workspace, state_dir):
    check_exact_fields(data, ASSIGNMENT_FIELDS, "assignment")
    task_id = require_text(data, "task_id")
    if not TASK_ID_RE.match(task_id) or ".." in task_id:
        raise CoordError("INVALID_TASK_ID", "task_id has invalid characters")
    worker_id = require_text(data, "worker_id")
    reviewer = require_text(data, "independent_reviewer")
    if worker_id == reviewer:
        raise CoordError("REVIEWER_NOT_DISTINCT", "independent_reviewer must differ from worker_id")
    current_holder = None
    with contextlib.suppress(CoordError):
        current_holder = load_lead(state_dir).get("holder")
    if current_holder and worker_id.casefold() == current_holder.casefold():
        raise CoordError("LEAD_AS_WORKER", "current lead holder cannot be the worker", {"worker_id": worker_id, "lead_holder": current_holder})
    raw_paths = require_text_list(data, "allowed_write_paths", allow_empty=False)
    paths = [canonical_rel(workspace, state_dir, item, "allowed_write_paths") for item in raw_paths]
    if len(set(paths)) != len(paths):
        raise CoordError("DUPLICATE_PATH", "allowed_write_paths duplicates after canonicalization")
    resources_raw = require_text_list(data, "resource_leases", allow_empty=True)
    resources = []
    for item in resources_raw:
        if not RESOURCE_RE.match(item) or ".." in item:
            raise CoordError("INVALID_RESOURCE", f"resource_leases entry invalid: {item!r}")
        folded = item.casefold()
        if folded not in resources:
            resources.append(folded)
    return {
        "task_id": task_id,
        "github_issue": require_text(data, "github_issue"),
        "product": require_text(data, "product"),
        "business_owner": require_text(data, "business_owner"),
        "workflow": require_text(data, "workflow"),
        "base_sha": require_sha(data, "base_sha"),
        "worker_id": worker_id,
        "allowed_write_paths": sorted(paths),
        "read_only_dependencies": require_text_list(data, "read_only_dependencies", allow_empty=True),
        "required_contracts": require_text_list(data, "required_contracts", allow_empty=True),
        "resource_leases": sorted(resources),
        "acceptance_criteria": require_text_list(data, "acceptance_criteria", allow_empty=False),
        "verification_commands": require_text_list(data, "verification_commands", allow_empty=False),
        "independent_reviewer": reviewer,
    }


def validate_receipt(data, workspace, state_dir, allowed_paths):
    check_exact_fields(data, RECEIPT_FIELDS, "receipt")
    raw_changed = require_text_list(data, "changed_paths", allow_empty=True)
    changed = [canonical_rel(workspace, state_dir, item, "changed_paths") for item in raw_changed]
    for item in changed:
        if not any(contains(allowed, item) for allowed in allowed_paths):
            raise CoordError("CHANGED_PATH_NOT_ALLOWED", f"changed path outside allowed write paths: {item}")
    raw_checks = data.get("checks")
    if not isinstance(raw_checks, list):
        raise CoordError("MISSING_METADATA", "checks must be a list")
    checks = []
    for entry in raw_checks:
        if isinstance(entry, str) and entry.strip():
            checks.append(entry.strip())
        elif isinstance(entry, dict) and set(entry) == {"command", "result"}:
            command = entry.get("command")
            result = entry.get("result")
            if not isinstance(command, str) or not command.strip() or not isinstance(result, str) or not result.strip():
                raise CoordError("INVALID_RECEIPT", "checks entries need non-empty command and result")
            checks.append({"command": command.strip(), "result": result.strip()})
        else:
            raise CoordError("INVALID_RECEIPT", "checks entries must be strings or {command, result} objects")
    if changed and not checks:
        raise CoordError("INVALID_RECEIPT", "checks must not be empty when changed_paths is non-empty")
    return {
        "changed_paths": sorted(set(changed)),
        "tested_sha": require_sha(data, "tested_sha"),
        "checks": checks,
        "risks": require_text_list(data, "risks", allow_empty=True),
        "retained_callers": require_text_list(data, "retained_callers", allow_empty=True),
        "blockers": require_text_list(data, "blockers", allow_empty=True),
    }


def lead_path(state_dir):
    return Path(state_dir) / "lead.json"


ATTESTATION_FIELDS = {"verified_sha", "wip", "leases", "github", "inventory"}
HANDOFF_FIELDS = {"from", "to", "reason", "attestation", "accepted", "accepted_at"}


def validate_attestation(attestation, required_sha=False):
    if attestation is None:
        if required_sha:
            raise CoordError("ATTESTATION_REQUIRED", "attestation with verified_sha is required")
        return {}
    if not isinstance(attestation, dict):
        raise CoordError("INVALID_ATTESTATION", "attestation must be an object")
    unknown = sorted(set(attestation) - ATTESTATION_FIELDS)
    if unknown:
        raise CoordError("INVALID_ATTESTATION", f"attestation unknown fields: {', '.join(unknown)}", {"unknown": unknown})
    cleaned = {}
    for key, value in attestation.items():
        if isinstance(value, list):
            entries = []
            for item in value:
                if not isinstance(item, str) or not item.strip():
                    raise CoordError("INVALID_ATTESTATION", f"attestation.{key} entries must be non-empty strings")
                entries.append(item.strip())
            cleaned[key] = entries
        elif isinstance(value, str) and value.strip():
            cleaned[key] = value.strip()
        else:
            raise CoordError("INVALID_ATTESTATION", f"attestation.{key} must be a non-empty string or list")
    if "verified_sha" in cleaned:
        sha = cleaned["verified_sha"]
        if not isinstance(sha, str) or not SHA_RE.match(sha):
            raise CoordError("INVALID_SHA", "attestation.verified_sha must be a full 40- or 64-character hex SHA")
        cleaned["verified_sha"] = sha.lower()
    elif required_sha:
        raise CoordError("ATTESTATION_REQUIRED", "attestation.verified_sha is required")
    return cleaned


def empty_lead():
    return {"holder": None, "state": "none", "fencing_token": 0, "updated_at": now_iso(), "handoff": None, "handoff_attestation": None}


def load_lead(state_dir):
    path = lead_path(state_dir)
    if not path.exists():
        return empty_lead()
    data = read_json_file(path)
    core = {"holder", "state", "fencing_token", "updated_at", "handoff"}
    if not isinstance(data, dict) or not core.issubset(set(data)) or not set(data).issubset(core | {"handoff_attestation"}):
        raise CoordError("LEAD_STATE_CORRUPT", "lead state has unexpected shape")
    if data["state"] not in ("none", "active", "draining"):
        raise CoordError("LEAD_STATE_CORRUPT", "lead state value invalid")
    if not isinstance(data["fencing_token"], int) or isinstance(data["fencing_token"], bool) or data["fencing_token"] < 0:
        raise CoordError("LEAD_STATE_CORRUPT", "lead fencing token invalid")
    if not isinstance(data.get("updated_at"), str) or not data["updated_at"].strip():
        raise CoordError("LEAD_STATE_CORRUPT", "lead updated_at invalid")
    if (data["state"] == "none") != (data["holder"] is None):
        raise CoordError("LEAD_STATE_CORRUPT", "lead holder/state mismatch")
    if data["holder"] is not None and (not isinstance(data["holder"], str) or not data["holder"].strip()):
        raise CoordError("LEAD_STATE_CORRUPT", "lead holder invalid")
    attestation = data.get("handoff_attestation")
    if attestation is not None and not isinstance(attestation, dict):
        raise CoordError("LEAD_STATE_CORRUPT", "lead handoff_attestation invalid")
    data["handoff_attestation"] = attestation
    if data["state"] == "draining":
        handoff = data["handoff"]
        if not isinstance(handoff, dict) or not {"from", "to", "reason"}.issubset(set(handoff)) or not set(handoff).issubset(HANDOFF_FIELDS):
            raise CoordError("LEAD_STATE_CORRUPT", "handoff record invalid")
        for key in ("from", "to"):
            if not isinstance(handoff[key], str) or not handoff[key].strip():
                raise CoordError("LEAD_STATE_CORRUPT", "handoff holder invalid")
        if not isinstance(handoff["reason"], str):
            raise CoordError("LEAD_STATE_CORRUPT", "handoff reason invalid")
        if handoff["from"] != data["holder"]:
            raise CoordError("LEAD_STATE_CORRUPT", "handoff from does not match holder")
        accepted = handoff.get("accepted", False)
        if not isinstance(accepted, bool):
            raise CoordError("LEAD_STATE_CORRUPT", "handoff accepted invalid")
        accepted_at = handoff.get("accepted_at")
        if accepted_at is not None and (not isinstance(accepted_at, str) or not accepted_at.strip()):
            raise CoordError("LEAD_STATE_CORRUPT", "handoff accepted_at invalid")
        if accepted and accepted_at is None:
            raise CoordError("LEAD_STATE_CORRUPT", "handoff accepted_at missing")
        handoff_attestation = handoff.get("attestation")
        if handoff_attestation is not None and not isinstance(handoff_attestation, dict):
            raise CoordError("LEAD_STATE_CORRUPT", "handoff attestation invalid")
        handoff["accepted"] = accepted
        handoff["accepted_at"] = accepted_at
        handoff["attestation"] = handoff_attestation
    elif data["handoff"] is not None:
        raise CoordError("LEAD_STATE_CORRUPT", "handoff present outside draining")
    return data


def save_lead(state_dir, lead):
    lead["updated_at"] = now_iso()
    write_json_atomic(lead_path(state_dir), lead)
    return lead


def require_holder(value, label):
    if not isinstance(value, str) or not value.strip():
        raise CoordError("MISSING_METADATA", f"{label} must be a non-empty string")
    return value.strip()


def valid_token(token):
    return isinstance(token, int) and not isinstance(token, bool)


def check_lead_token(lead, holder, token):
    if lead["holder"] != holder or not valid_token(token) or lead["fencing_token"] != token:
        raise CoordError("STALE_LEAD_TOKEN", "holder/token do not match current lead")


def lead_acquire(state_dir, holder):
    holder = require_holder(holder, "holder")
    with state_lock(state_dir):
        lead = load_lead(state_dir)
        if lead["state"] in ("active", "draining"):
            if lead["holder"] == holder and lead["state"] == "active":
                return save_lead(state_dir, lead)
            raise CoordError("LEAD_HELD", f"lead already held by {lead['holder']}", {"holder": lead["holder"], "state": lead["state"]})
        lead = {"holder": holder, "state": "active", "fencing_token": lead["fencing_token"] + 1, "updated_at": now_iso(), "handoff": None, "handoff_attestation": None}
        return save_lead(state_dir, lead)


def lead_status(state_dir):
    return load_lead(state_dir)


def lead_release(state_dir, holder, token):
    holder = require_holder(holder, "holder")
    with state_lock(state_dir):
        lead = load_lead(state_dir)
        if lead["state"] == "none":
            raise CoordError("NO_LEAD", "no lead is held")
        if lead["state"] == "draining":
            raise CoordError("HANDOFF_IN_PROGRESS", "complete or abort the handoff before releasing lead")
        if lead["holder"] != holder or lead["fencing_token"] != token:
            raise CoordError("STALE_LEAD_TOKEN", "holder/token do not match current lead")
        lead = {"holder": None, "state": "none", "fencing_token": lead["fencing_token"] + 1, "updated_at": now_iso(), "handoff": None, "handoff_attestation": None}
        return save_lead(state_dir, lead)


def lead_begin_handoff(state_dir, source, target, reason, token=None, attestation=None):
    source = require_holder(source, "from")
    target = require_holder(target, "to")
    if source == target:
        raise CoordError("HANDOFF_SAME_HOLDER", "handoff target must differ from current holder")
    if not isinstance(reason, str):
        raise CoordError("MISSING_METADATA", "reason must be a string")
    attestation = validate_attestation(attestation)
    with state_lock(state_dir):
        lead = load_lead(state_dir)
        if lead["state"] != "active" or lead["holder"] != source:
            raise CoordError("NOT_CURRENT_LEAD", "only the current active lead can begin handoff")
        check_lead_token(lead, source, token)
        if "inventory" not in attestation:
            attestation["inventory"] = sorted(record["task_id"] for record in load_all_assignments(state_dir) if record.get("status") == "active")
        lead["state"] = "draining"
        lead["handoff"] = {"from": source, "to": target, "reason": reason.strip(), "attestation": attestation, "accepted": False, "accepted_at": None}
        return save_lead(state_dir, lead)


def lead_accept_handoff(state_dir, holder, attestation=None):
    holder = require_holder(holder, "holder")
    attestation = validate_attestation(attestation, required_sha=True)
    with state_lock(state_dir):
        lead = load_lead(state_dir)
        if lead["state"] != "draining":
            raise CoordError("NO_HANDOFF", "no handoff is in progress")
        handoff = lead["handoff"]
        if handoff["to"] != holder:
            raise CoordError("HANDOFF_MISMATCH", "only the nominated target lead can accept the handoff")
        handoff["attestation"] = {**(handoff.get("attestation") or {}), **attestation}
        handoff["accepted"] = True
        handoff["accepted_at"] = now_iso()
        return save_lead(state_dir, lead)


def lead_abort_handoff(state_dir, holder, token):
    holder = require_holder(holder, "holder")
    with state_lock(state_dir):
        lead = load_lead(state_dir)
        if lead["state"] != "draining":
            raise CoordError("NO_HANDOFF", "no handoff is in progress")
        check_lead_token(lead, holder, token)
        handoff = lead["handoff"]
        pending_token = lead["fencing_token"] + 1
        for record in load_all_assignments(state_dir):
            if record.get("status") == "active" and record.get("lead_holder") == handoff["to"] and record.get("fencing_token") == pending_token:
                record["lead_holder"] = handoff["from"]
                record["fencing_token"] = lead["fencing_token"]
                record["updated_at"] = now_iso()
                write_json_atomic(assignment_path(state_dir, record["task_id"]), record)
        lead["state"] = "active"
        lead["handoff"] = None
        return save_lead(state_dir, lead)


def assignments_dir(state_dir):
    return Path(state_dir) / "assignments"


def assignment_path(state_dir, task_id):
    return assignments_dir(state_dir) / (task_id + ".json")


RECORD_FIELDS = ASSIGNMENT_FIELDS | {"status", "lead_holder", "fencing_token", "granted_at", "updated_at", "released_at", "receipt"}


def corrupt_assignment(path, message):
    raise CoordError("ASSIGNMENT_STATE_CORRUPT", f"{path}: {message}")


def check_stored_text_list(path, data, key, allow_empty):
    value = data.get(key)
    if not isinstance(value, list) or any(not isinstance(item, str) or not item.strip() for item in value):
        corrupt_assignment(path, f"{key} must be a list of non-empty strings")
    if not allow_empty and not value:
        corrupt_assignment(path, f"{key} must not be empty")
    return value


def check_stored_receipt(path, receipt):
    if receipt is None:
        return
    if not isinstance(receipt, dict) or set(receipt) != RECEIPT_FIELDS | {"received_at"}:
        corrupt_assignment(path, "receipt has unexpected shape")
    for key in RECEIPT_FIELDS - {"tested_sha", "checks"}:
        check_stored_text_list(path, receipt, key, allow_empty=True)
    if not isinstance(receipt.get("tested_sha"), str) or not SHA_RE.match(receipt["tested_sha"]):
        corrupt_assignment(path, "receipt tested_sha invalid")
    if not isinstance(receipt.get("received_at"), str) or not receipt["received_at"].strip():
        corrupt_assignment(path, "receipt received_at invalid")
    checks = receipt.get("checks")
    if not isinstance(checks, list):
        corrupt_assignment(path, "receipt checks must be a list")
    for entry in checks:
        if isinstance(entry, str) and entry.strip():
            continue
        if isinstance(entry, dict) and set(entry) == {"command", "result"} and all(isinstance(entry[key], str) and entry[key].strip() for key in entry):
            continue
        corrupt_assignment(path, "receipt checks entries invalid")


def load_assignment_file(path):
    data = read_json_file(path)
    if not isinstance(data, dict):
        corrupt_assignment(path, "assignment must be an object")
    if set(data) != RECORD_FIELDS:
        corrupt_assignment(path, f"assignment fields mismatch: missing={sorted(RECORD_FIELDS - set(data))} unknown={sorted(set(data) - RECORD_FIELDS)}")
    task_id = data.get("task_id")
    if not isinstance(task_id, str) or not TASK_ID_RE.match(task_id) or ".." in task_id:
        corrupt_assignment(path, "task_id invalid")
    if path.stem.casefold() != task_id.casefold():
        corrupt_assignment(path, "filename/task_id mismatch")
    for key in ("github_issue", "product", "business_owner", "workflow", "worker_id", "independent_reviewer", "lead_holder", "granted_at", "updated_at"):
        if not isinstance(data.get(key), str) or not data[key].strip():
            corrupt_assignment(path, f"{key} invalid")
    if data["worker_id"] == data["independent_reviewer"]:
        corrupt_assignment(path, "worker_id and independent_reviewer must differ")
    if not isinstance(data.get("base_sha"), str) or not SHA_RE.match(data["base_sha"]):
        corrupt_assignment(path, "base_sha invalid")
    paths = check_stored_text_list(path, data, "allowed_write_paths", allow_empty=False)
    if len({fold(item) for item in paths}) != len(paths):
        corrupt_assignment(path, "allowed_write_paths duplicates")
    for key in ("read_only_dependencies", "required_contracts", "resource_leases"):
        check_stored_text_list(path, data, key, allow_empty=True)
    for key in ("acceptance_criteria", "verification_commands"):
        check_stored_text_list(path, data, key, allow_empty=False)
    if data.get("status") not in ("active", "released"):
        corrupt_assignment(path, "status invalid")
    if not valid_token(data.get("fencing_token")) or data["fencing_token"] < 1:
        corrupt_assignment(path, "fencing_token invalid")
    if data["status"] == "active":
        if data.get("released_at") is not None:
            corrupt_assignment(path, "released_at must be null while active")
    elif not isinstance(data.get("released_at"), str) or not data["released_at"].strip():
        corrupt_assignment(path, "released_at invalid")
    check_stored_receipt(path, data.get("receipt"))
    return data


def load_all_assignments(state_dir):
    directory = assignments_dir(state_dir)
    if not directory.is_dir():
        return []
    records = []
    seen = {}
    for path in sorted(directory.glob("*.json")):
        record = load_assignment_file(path)
        folded = record["task_id"].casefold()
        if folded in seen:
            corrupt_assignment(path, f"duplicate task_id (case-insensitive): {record['task_id']}")
        seen[folded] = path
        records.append(record)
    return records


def load_assignment(state_dir, task_id):
    task_id = require_text({"task_id": task_id}, "task_id")
    if not TASK_ID_RE.match(task_id) or ".." in task_id:
        raise CoordError("INVALID_TASK_ID", "task_id has invalid characters")
    path = assignment_path(state_dir, task_id)
    if not path.exists() and assignments_dir(state_dir).is_dir():
        for candidate in sorted(assignments_dir(state_dir).glob("*.json")):
            if candidate.stem.casefold() == task_id.casefold():
                path = candidate
                break
    if not path.exists():
        raise CoordError("TASK_NOT_FOUND", f"assignment not found: {task_id}")
    return load_assignment_file(path)


def find_conflicts(assignment, records):
    conflicts = []
    for record in records:
        if record.get("status") != "active" or str(record.get("task_id", "")).casefold() == assignment["task_id"].casefold():
            continue
        for mine in assignment["allowed_write_paths"]:
            for theirs in record.get("allowed_write_paths", []):
                if overlaps(mine, theirs):
                    conflicts.append({"task_id": record["task_id"], "kind": "path", "mine": mine, "theirs": theirs})
        mine_resources = sorted({item.casefold() for item in assignment["resource_leases"]})
        theirs_resources = {item.casefold(): item for item in record.get("resource_leases", [])}
        for folded in sorted(theirs_resources):
            if any(resource_overlaps(mine, folded) for mine in mine_resources):
                conflicts.append({"task_id": record["task_id"], "kind": "resource", "resource": theirs_resources[folded]})
    conflicts.sort(key=lambda item: (item["task_id"], item["kind"], str(sorted(item.items()))))
    return conflicts


def lead_complete_handoff(state_dir, source, target, token, transfer_tasks, attestation=None):
    source = require_holder(source, "from")
    target = require_holder(target, "to")
    transfer = []
    transfer_folded = set()
    for item in transfer_tasks or []:
        cleaned = require_holder(item, "transfer-task")
        if cleaned.casefold() not in transfer_folded:
            transfer.append(cleaned)
            transfer_folded.add(cleaned.casefold())
    complete_attestation = validate_attestation(attestation)
    with state_lock(state_dir):
        lead = load_lead(state_dir)
        if lead["state"] != "draining":
            raise CoordError("NO_HANDOFF", "no handoff is in progress")
        handoff = lead["handoff"]
        if handoff["from"] != source or handoff["to"] != target:
            raise CoordError("HANDOFF_MISMATCH", "handoff from/to do not match pending handoff")
        check_lead_token(lead, source, token)
        if not handoff.get("accepted"):
            raise CoordError("HANDOFF_NOT_ACCEPTED", "target lead must accept the handoff before completion")
        effective_attestation = validate_attestation({**(handoff.get("attestation") or {}), **complete_attestation}, required_sha=True)
        records = load_all_assignments(state_dir)
        by_folded = {record["task_id"].casefold(): record for record in records}
        transfer_records = []
        for task_id in transfer:
            record = by_folded.get(task_id.casefold())
            if record is None or record.get("status") != "active":
                raise CoordError("TASK_NOT_ACTIVE", f"cannot transfer non-active task: {task_id}")
            transfer_records.append(record)
        for record in transfer_records:
            if record["worker_id"].casefold() == target.casefold():
                raise CoordError("LEAD_AS_WORKER", "handoff target cannot be the worker of a transferred task", {"worker_id": record["worker_id"], "lead_holder": target, "task_id": record["task_id"]})
        active_ids = sorted(record["task_id"] for record in records if record.get("status") == "active")
        pending = [task_id for task_id in active_ids if task_id.casefold() not in transfer_folded]
        if pending:
            raise CoordError("HANDOFF_BLOCKED", "active assignments block handoff", {"pending_tasks": pending})
        effective_attestation.setdefault("inventory", active_ids)
        new_token = lead["fencing_token"] + 1
        original_lead = copy.deepcopy(lead)
        snapshots = {record["task_id"]: copy.deepcopy(record) for record in transfer_records}
        new_lead = {"holder": target, "state": "active", "fencing_token": new_token, "updated_at": now_iso(), "handoff": None, "handoff_attestation": effective_attestation}
        try:
            for record in transfer_records:
                record["lead_holder"] = target
                record["fencing_token"] = new_token
                record["updated_at"] = now_iso()
                write_json_atomic(assignment_path(state_dir, record["task_id"]), record)
            save_lead(state_dir, new_lead)
        except BaseException:
            for task_id, snapshot in snapshots.items():
                with contextlib.suppress(OSError):
                    write_json_atomic(assignment_path(state_dir, task_id), snapshot)
            with contextlib.suppress(OSError):
                write_json_atomic(lead_path(state_dir), original_lead)
            raise
        return {"lead": new_lead, "transferred_tasks": sorted(record["task_id"] for record in transfer_records), "attestation": effective_attestation}


def check_assignment(state_dir, assignment):
    return find_conflicts(assignment, load_all_assignments(state_dir))


def grant_assignment(state_dir, assignment, lead_holder, fencing_token):
    lead_holder = require_holder(lead_holder, "lead-holder")
    if not isinstance(fencing_token, int) or isinstance(fencing_token, bool):
        raise CoordError("MISSING_METADATA", "fencing-token must be an integer")
    with state_lock(state_dir):
        lead = load_lead(state_dir)
        if lead["state"] == "none":
            raise CoordError("LEAD_REQUIRED", "acquire lead before granting assignments")
        if lead["state"] == "draining":
            raise CoordError("HANDOFF_IN_PROGRESS", "no new grants while lead handoff is draining")
        if lead["holder"] != lead_holder or lead["fencing_token"] != fencing_token:
            raise CoordError("STALE_LEAD_TOKEN", "lead holder/token do not match current lead")
        if assignment["worker_id"].casefold() == lead_holder.casefold():
            raise CoordError("LEAD_AS_WORKER", "current lead holder cannot be the worker", {"worker_id": assignment["worker_id"], "lead_holder": lead_holder})
        records = load_all_assignments(state_dir)
        for record in records:
            if record["task_id"].casefold() == assignment["task_id"].casefold() and record.get("status") == "active":
                raise CoordError("TASK_ID_ACTIVE", f"task already active: {assignment['task_id']}")
        active_count = sum(1 for record in records if record.get("status") == "active")
        if active_count >= MAX_ACTIVE_WORKERS:
            raise CoordError("WORKER_CAP_EXCEEDED", "active worker cap reached", {"active_workers": active_count, "limit": MAX_ACTIVE_WORKERS})
        conflicts = find_conflicts(assignment, records)
        if conflicts:
            raise CoordError("GRANT_CONFLICT", "assignment overlaps active work", {"conflicts": conflicts})
        record = dict(assignment)
        record.update({
            "status": "active",
            "lead_holder": lead_holder,
            "fencing_token": fencing_token,
            "granted_at": now_iso(),
            "updated_at": now_iso(),
            "released_at": None,
            "receipt": None,
        })
        ensure_private_dir(assignments_dir(state_dir))
        write_json_atomic(assignment_path(state_dir, assignment["task_id"]), record)
        return {"task_id": assignment["task_id"], "status": "active", "fencing_token": fencing_token}


def require_assignment_auth(state_dir, record, lead_holder, fencing_token, task_token):
    if task_token is not None:
        if not valid_token(task_token) or task_token != record.get("fencing_token"):
            raise CoordError("STALE_LEAD_TOKEN", "task fencing token does not match assignment")
        lead = load_lead(state_dir)
        if lead["state"] == "none" or lead["holder"] != record.get("lead_holder") or lead["fencing_token"] != record.get("fencing_token"):
            raise CoordError("STALE_LEAD_TOKEN", "task fencing token does not match current lead tenure")
        return
    if lead_holder is None and fencing_token is None:
        raise CoordError("AUTH_REQUIRED", "pass current lead holder/token or the task fencing token")
    lead_holder = require_holder(lead_holder, "lead-holder")
    if not valid_token(fencing_token):
        raise CoordError("MISSING_METADATA", "fencing-token must be an integer")
    lead = load_lead(state_dir)
    if lead["state"] == "none":
        raise CoordError("STALE_LEAD_TOKEN", "no lead is held")
    check_lead_token(lead, lead_holder, fencing_token)


def record_receipt(state_dir, workspace, task_id, receipt_data, lead_holder=None, fencing_token=None, task_token=None):
    with state_lock(state_dir):
        record = load_assignment(state_dir, task_id)
        if record.get("status") != "active":
            raise CoordError("TASK_NOT_ACTIVE", f"receipt requires an active task: {record['task_id']}")
        require_assignment_auth(state_dir, record, lead_holder, fencing_token, task_token)
        if record.get("receipt") is not None:
            raise CoordError("RECEIPT_EXISTS", f"receipt already recorded for task: {record['task_id']}")
        receipt = validate_receipt(receipt_data, workspace, state_dir, record.get("allowed_write_paths", []))
        receipt["received_at"] = now_iso()
        record["receipt"] = receipt
        record["updated_at"] = now_iso()
        write_json_atomic(assignment_path(state_dir, record["task_id"]), record)
        return {"task_id": record["task_id"], "receipt": receipt}


def release_assignment(state_dir, task_id, allow_no_receipt, lead_holder=None, fencing_token=None, task_token=None):
    with state_lock(state_dir):
        record = load_assignment(state_dir, task_id)
        if record.get("status") != "active":
            raise CoordError("TASK_NOT_ACTIVE", f"task is not active: {record['task_id']}")
        require_assignment_auth(state_dir, record, lead_holder, fencing_token, task_token)
        if record.get("receipt") is None and not allow_no_receipt:
            raise CoordError("RECEIPT_REQUIRED", "record a receipt before releasing, or pass --allow-no-receipt")
        record["status"] = "released"
        record["released_at"] = now_iso()
        record["updated_at"] = now_iso()
        write_json_atomic(assignment_path(state_dir, record["task_id"]), record)
        return {"task_id": record["task_id"], "status": "released"}


def list_state(state_dir):
    lead = load_lead(state_dir)
    summaries = []
    for record in load_all_assignments(state_dir):
        summaries.append({
            "task_id": record["task_id"],
            "status": record.get("status"),
            "worker_id": record.get("worker_id"),
            "independent_reviewer": record.get("independent_reviewer"),
            "allowed_write_paths": record.get("allowed_write_paths", []),
            "resource_leases": record.get("resource_leases", []),
            "lead_holder": record.get("lead_holder"),
            "fencing_token": record.get("fencing_token"),
            "granted_at": record.get("granted_at"),
            "released_at": record.get("released_at"),
            "has_receipt": record.get("receipt") is not None,
        })
    summaries.sort(key=lambda item: item["task_id"])
    return {"lead": lead, "assignments": summaries}


def build_parser():
    parser = argparse.ArgumentParser(prog="erpx_coordination", description="Private local worker coordination: lead fencing, file/resource grants, receipts.")
    parser.add_argument("--workspace", default=None, help="workspace root (default: ERPX_WORKSPACE_ROOT or repo root)")
    parser.add_argument("--state-dir", default=None, help="private state dir (default: ERPX_COORDINATION_DIR or <workspace>/.scratch/dev/coordination)")
    commands = parser.add_subparsers(dest="command", required=True)
    grant = commands.add_parser("grant", help="grant an assignment after overlap checks")
    grant.add_argument("--assignment", required=True, help="assignment JSON file")
    grant.add_argument("--lead-holder", required=True)
    grant.add_argument("--fencing-token", required=True, type=int)
    check = commands.add_parser("check", help="report overlaps without granting")
    check.add_argument("--assignment", required=True, help="assignment JSON file")
    receipt = commands.add_parser("receipt", help="record a worker receipt (requires current lead holder/token or task fencing token)")
    receipt.add_argument("--task-id", required=True)
    receipt.add_argument("--receipt", required=True, help="receipt JSON file")
    receipt.add_argument("--lead-holder", "--holder", dest="lead_holder", default=None)
    receipt.add_argument("--fencing-token", "--token", dest="fencing_token", type=int, default=None)
    receipt.add_argument("--task-token", type=int, default=None, help="assignment fencing token issued at grant/transfer")
    release = commands.add_parser("release", help="release an active assignment (requires current lead holder/token or task fencing token)")
    release.add_argument("--task-id", required=True)
    release.add_argument("--allow-no-receipt", action="store_true")
    release.add_argument("--lead-holder", "--holder", dest="lead_holder", default=None)
    release.add_argument("--fencing-token", "--token", dest="fencing_token", type=int, default=None)
    release.add_argument("--task-token", type=int, default=None, help="assignment fencing token issued at grant/transfer")
    commands.add_parser("list", help="list lead and assignments")
    lead = commands.add_parser("lead", help="single-lead lifecycle")
    lead_commands = lead.add_subparsers(dest="lead_command", required=True)
    acquire = lead_commands.add_parser("acquire", help="acquire lead when none is held")
    acquire.add_argument("--holder", required=True)
    lead_commands.add_parser("status", help="show current lead state")
    lead_release = lead_commands.add_parser("release", help="release lead with fencing token")
    lead_release.add_argument("--holder", required=True)
    lead_release.add_argument("--token", required=True, type=int)
    begin = lead_commands.add_parser("begin-handoff", help="start draining current lead (requires --token of current lead; optional attestation flags)")
    begin.add_argument("--from", dest="source", required=True)
    begin.add_argument("--to", dest="target", required=True)
    begin.add_argument("--reason", default="")
    begin.add_argument("--token", type=int, default=None, help="current lead fencing token")
    add_attestation_args(begin)
    abort = lead_commands.add_parser("abort-handoff", help="cancel a draining handoff")
    abort.add_argument("--holder", required=True)
    abort.add_argument("--token", required=True, type=int)
    accept = lead_commands.add_parser("accept-handoff", help="target lead accepts handoff with verified SHA attestation")
    accept.add_argument("--holder", required=True, help="nominated target lead holder")
    add_attestation_args(accept)
    complete = lead_commands.add_parser("complete-handoff", help="finish handoff after target acceptance, transferring named tasks")
    complete.add_argument("--from", dest="source", required=True)
    complete.add_argument("--to", dest="target", required=True)
    complete.add_argument("--token", required=True, type=int)
    complete.add_argument("--transfer-task", action="append", default=[])
    add_attestation_args(complete)
    return parser


def add_attestation_args(parser):
    parser.add_argument("--verified-sha", default=None, help="full verified HEAD SHA attestation")
    parser.add_argument("--wip", default=None, help="WIP attestation summary")
    parser.add_argument("--leases", default=None, help="resource lease attestation summary")
    parser.add_argument("--github", default=None, help="GitHub state attestation summary")
    parser.add_argument("--inventory", default=None, help="assignment inventory attestation summary")


def attestation_from_args(args):
    attestation = {}
    for key in ("verified_sha", "wip", "leases", "github", "inventory"):
        value = getattr(args, key, None)
        if value is not None:
            attestation[key] = value
    return attestation or None


def load_input_assignment(path, workspace, state_dir):
    return validate_assignment(read_json_file(path), workspace, state_dir)


def main(argv=None):
    args = build_parser().parse_args(argv)
    workspace = workspace_root(args.workspace)
    state_dir = resolve_state_dir(workspace, args.state_dir)
    try:
        if args.command == "lead":
            if args.lead_command == "acquire":
                result = {"ok": True, "lead": lead_acquire(state_dir, args.holder)}
                print(json.dumps(result, indent=2, sort_keys=True))
                return 0
            if args.lead_command == "status":
                result = {"ok": True, "lead": lead_status(state_dir)}
                print(json.dumps(result, indent=2, sort_keys=True))
                return 0
            if args.lead_command == "release":
                result = {"ok": True, "lead": lead_release(state_dir, args.holder, args.token)}
                print(json.dumps(result, indent=2, sort_keys=True))
                return 0
            if args.lead_command == "begin-handoff":
                result = {"ok": True, "lead": lead_begin_handoff(state_dir, args.source, args.target, args.reason, token=args.token, attestation=attestation_from_args(args))}
                print(json.dumps(result, indent=2, sort_keys=True))
                return 0
            if args.lead_command == "accept-handoff":
                result = {"ok": True, "lead": lead_accept_handoff(state_dir, args.holder, attestation=attestation_from_args(args))}
                print(json.dumps(result, indent=2, sort_keys=True))
                return 0
            if args.lead_command == "abort-handoff":
                result = {"ok": True, "lead": lead_abort_handoff(state_dir, args.holder, args.token)}
                print(json.dumps(result, indent=2, sort_keys=True))
                return 0
            result = {"ok": True, **lead_complete_handoff(state_dir, args.source, args.target, args.token, args.transfer_task, attestation=attestation_from_args(args))}
            print(json.dumps(result, indent=2, sort_keys=True))
            return 0
        if args.command == "grant":
            assignment = load_input_assignment(args.assignment, workspace, state_dir)
            result = {"ok": True, **grant_assignment(state_dir, assignment, args.lead_holder, args.fencing_token)}
            print(json.dumps(result, indent=2, sort_keys=True))
            return 0
        if args.command == "check":
            assignment = load_input_assignment(args.assignment, workspace, state_dir)
            conflicts = check_assignment(state_dir, assignment)
            print(json.dumps({"ok": True, "conflicts": conflicts}, indent=2, sort_keys=True))
            return 1 if conflicts else 0
        if args.command == "receipt":
            result = {"ok": True, **record_receipt(state_dir, workspace, args.task_id, read_json_file(args.receipt), lead_holder=args.lead_holder, fencing_token=args.fencing_token, task_token=args.task_token)}
            print(json.dumps(result, indent=2, sort_keys=True))
            return 0
        if args.command == "release":
            result = {"ok": True, **release_assignment(state_dir, args.task_id, args.allow_no_receipt, lead_holder=args.lead_holder, fencing_token=args.fencing_token, task_token=args.task_token)}
            print(json.dumps(result, indent=2, sort_keys=True))
            return 0
        result = {"ok": True, **list_state(state_dir)}
        print(json.dumps(result, indent=2, sort_keys=True))
        return 0
    except CoordError as exc:
        payload = {"ok": False, "error": {"code": exc.code, "message": exc.message, **exc.details}}
        print(json.dumps(payload, indent=2, sort_keys=True))
        return 1
    except OSError as exc:
        payload = {"ok": False, "error": {"code": "IO_ERROR", "message": str(exc)}}
        print(json.dumps(payload, indent=2, sort_keys=True))
        return 2


if __name__ == "__main__":
    sys.exit(main())
