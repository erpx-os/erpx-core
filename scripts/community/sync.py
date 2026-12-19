#!/usr/bin/env python3
import argparse
import fcntl
import json
import os
import re
import shutil
import subprocess
import sys
import time
from pathlib import Path

VER = 1
MS = "<!-- erpx:managed:start -->"
ME = "<!-- erpx:managed:end -->"
IDRX = re.compile(r"<!--\s*erpx:task-id=([A-Za-z0-9][A-Za-z0-9_-]*)\s*-->")
KEYRX = re.compile(r"^[A-Za-z0-9][A-Za-z0-9_-]*$")
REPO_RX = re.compile(r"^[\w.-]+/[\w.-]+$")
DATE_RX = re.compile(r"^\d{4}-\d{2}-\d{2}$")


class Fail(Exception):
    def __init__(self, msg, code=1):
        super().__init__(msg)
        self.code = code


def load(p):
    try:
        return json.loads(Path(p).read_text(encoding="utf-8"))
    except FileNotFoundError:
        raise Fail(f"mapping not found: {p}", 2)
    except json.JSONDecodeError as e:
        raise Fail(f"mapping is not valid JSON: {e.msg} at line {e.lineno}", 2)
    except OSError as e:
        raise Fail(f"cannot read mapping {p}: {e.strerror or e}", 2)


def check(m):
    e = []
    if not isinstance(m, dict):
        return ["top level must be a JSON object"]
    top = {"version", "repository", "project", "milestones", "issues"}
    for k in sorted(set(m) - top):
        e.append(f"unknown top-level key: {k}")
    for k in sorted(top - set(m)):
        e.append(f"missing top-level key: {k}")
    if m.get("version") != VER:
        e.append("version must be 1")
    repo = m.get("repository")
    if not isinstance(repo, str) or not REPO_RX.match(repo):
        e.append("repository must look like owner/name")
    pr = m.get("project")
    if not isinstance(pr, dict):
        e.append("project must be an object")
    else:
        for k in sorted(set(pr) - {"owner", "number", "title"}):
            e.append(f"unknown project key: {k}")
        for k in ("owner", "title"):
            if not isinstance(pr.get(k), str) or not pr[k].strip():
                e.append(f"project.{k} must be a non-empty string")
        n = pr.get("number")
        if n is not None and (not isinstance(n, int) or isinstance(n, bool) or n < 1):
            e.append("project.number must be a positive integer or null")
    ms = m.get("milestones")
    if not isinstance(ms, list):
        e.append("milestones must be an array")
        ms = []
    mids = set()
    mtitles = set()
    for i, x in enumerate(ms):
        w = f"milestones[{i}]"
        if not isinstance(x, dict):
            e.append(f"{w} must be an object")
            continue
        for k in sorted(set(x) - {"id", "title", "description", "due_on"}):
            e.append(f"{w}: unknown key {k}")
        mid = x.get("id")
        if not isinstance(mid, str) or not KEYRX.match(mid):
            e.append(f"{w}.id must be a stable key")
        elif mid in mids:
            e.append(f"{w}.id duplicates milestone ID {mid}")
        else:
            mids.add(mid)
        t = x.get("title")
        if not isinstance(t, str) or not t.strip():
            e.append(f"{w}.title must be a non-empty string")
        elif t in mtitles:
            e.append(f"{w}.title duplicates milestone title {t}")
        else:
            mtitles.add(t)
        if "description" in x and not isinstance(x["description"], str):
            e.append(f"{w}.description must be a string")
        d = x.get("due_on")
        if d is not None and (not isinstance(d, str) or not DATE_RX.match(d)):
            e.append(f"{w}.due_on must be YYYY-MM-DD or null")
    iss = m.get("issues")
    if not isinstance(iss, list):
        e.append("issues must be an array")
        iss = []
    seen = set()
    for i, x in enumerate(iss):
        w = f"issues[{i}]"
        if not isinstance(x, dict):
            e.append(f"{w} must be an object")
            continue
        for k in sorted(set(x) - {"task_id", "title", "body", "labels", "milestone", "state"}):
            e.append(f"{w}: unknown key {k}")
        t = x.get("task_id")
        if not isinstance(t, str) or not KEYRX.match(t):
            e.append(f"{w}.task_id must be a stable identifier")
        elif t in seen:
            e.append(f"{w}.task_id duplicates task ID {t}")
        else:
            seen.add(t)
        if not isinstance(x.get("title"), str) or not x["title"].strip():
            e.append(f"{w}.title must be a non-empty string")
        if "body" in x and not isinstance(x["body"], str):
            e.append(f"{w}.body must be a string")
        lb = x.get("labels", [])
        if not isinstance(lb, list) or any(not isinstance(v, str) or not v.strip() for v in lb):
            e.append(f"{w}.labels must be an array of non-empty strings")
        elif len(set(lb)) != len(lb):
            e.append(f"{w}.labels contains duplicates")
        ref = x.get("milestone")
        if ref is not None and ref not in mids:
            e.append(f"{w}.milestone references unknown milestone {ref}")
        if x.get("state", "open") != "open":
            e.append(f"{w}.state must be open; this tool never closes or deletes issues")
    return e


def mark(t):
    return f"<!-- erpx:task-id={t} -->"


def sect(body):
    b = (body or "").strip()
    return f"{MS}\n{b}\n{ME}" if b else f"{MS}\n{ME}"


def fresh(x):
    return f"{mark(x['task_id'])}\n\n{sect(x.get('body', ''))}\n"


def merge(old, x):
    old = old or ""
    want = sect(x.get("body", ""))
    if MS in old and ME in old and old.index(MS) < old.index(ME):
        a = old.index(MS)
        b = old.index(ME) + len(ME)
        out = old[:a] + want + old[b:]
    elif old.strip():
        out = old.rstrip() + "\n\n" + want + "\n"
    else:
        out = want + "\n"
    if mark(x["task_id"]) not in out:
        out = mark(x["task_id"]) + "\n\n" + out
    return out if out.endswith("\n") else out + "\n"


def tid_of(body):
    hit = IDRX.search(body or "")
    return hit.group(1) if hit else None


def transient(t):
    s = t.lower()
    if "rate limit" in s or "secondary rate" in s or "429" in s:
        return True
    if "403" in s and "abuse" in s:
        return True
    if re.search(r"\b5\d\d\b", s):
        return True
    words = ("bad gateway", "service unavailable", "gateway timeout", "internal server error", "timeout", "connection reset", "connection closed", "try again", "temporar", "broken pipe", "no such host", "name resolution", "tls handshake", "server closed", "unexpected eof")
    return any(w in s for w in words)


def wait(t, d):
    hit = re.search(r"retry-after[:\s]+(\d+)", t, re.I)
    if hit:
        return min(300, int(hit.group(1)))
    return min(60.0, d)


def line(t):
    for s in (t or "").splitlines():
        if s.strip():
            return s.strip()[:200]
    return "no output"


class Gh:
    def __init__(self, exe, retries, base):
        self.exe = exe
        self.retries = max(1, retries)
        self.base = base

    def has(self):
        return shutil.which(self.exe) is not None

    def run(self, args, inp=None):
        last = "no output"
        for n in range(self.retries):
            try:
                r = subprocess.run([self.exe] + args, input=inp, capture_output=True, text=True)
            except OSError as e:
                raise Fail(f"cannot run {self.exe}: {e.strerror or e}", 4)
            if r.returncode == 0:
                return r.stdout
            txt = (r.stderr or "") + "\n" + (r.stdout or "")
            last = line(r.stderr or r.stdout)
            if not transient(txt):
                break
            if n + 1 < self.retries:
                time.sleep(wait(txt, self.base * (2 ** n)))
        raise Fail(f"gh {' '.join(args[:2])} failed: {last}")

    def auth(self):
        if not self.has():
            return False
        try:
            self.run(["auth", "status"])
            return True
        except Fail:
            return False

    def js(self, args, inp=None):
        out = self.run(args, inp)
        try:
            return json.loads(out)
        except json.JSONDecodeError:
            raise Fail("gh returned unexpected output")


def rows(data):
    pages = data if isinstance(data, list) else [data]
    for pg in pages:
        if isinstance(pg, list):
            yield from pg
        elif isinstance(pg, dict):
            yield pg


def remote(g, repo):
    iss = []
    for x in rows(g.js(["api", "--paginate", "--slurp", f"repos/{repo}/issues?state=all&per_page=100"])):
        if "pull_request" in x:
            continue
        iss.append({
            "number": x.get("number"), "title": x.get("title") or "", "body": x.get("body") or "",
            "state": x.get("state") or "", "url": x.get("html_url") or "",
            "labels": [v.get("name") for v in x.get("labels") or [] if isinstance(v, dict)],
            "milestone": (x.get("milestone") or {}).get("title"),
            "task_id": tid_of(x.get("body") or ""),
        })
    mss = []
    for x in rows(g.js(["api", "--paginate", "--slurp", f"repos/{repo}/milestones?state=all&per_page=100"])):
        mss.append({
            "number": x.get("number"), "title": x.get("title") or "",
            "description": x.get("description") or "", "due_on": ((x.get("due_on") or "")[:10] or None),
            "state": x.get("state") or "", "url": x.get("html_url") or "",
        })
    lab = g.js(["label", "list", "--repo", repo, "--limit", "1000", "--json", "name"])
    names = [v.get("name") for v in lab if isinstance(v, dict)] if isinstance(lab, list) else []
    return {"issues": iss, "milestones": mss, "labels": names}


def try_remote(g, repo, offline):
    if offline:
        return None, "offline flag set"
    if not g.has():
        return None, "gh not found on PATH"
    if not g.auth():
        return None, "gh is not authenticated"
    try:
        return remote(g, repo), ""
    except Fail as e:
        return None, f"remote fetch failed: {e}"


def strict_remote(g, repo):
    if not g.has():
        raise Fail("gh not found on PATH; install and authenticate the gh CLI", 4)
    if not g.auth():
        raise Fail("gh is not authenticated; run gh auth login first", 4)
    return remote(g, repo)


def ent(kind, ref, action, reason, number=None, url=""):
    return {"kind": kind, "id": ref, "action": action, "reason": reason, "number": number, "url": url}


def mkplan(m, rem):
    out = []
    ms_t = {x["id"]: x["title"] for x in m["milestones"]}
    if rem is None:
        for x in m["milestones"]:
            out.append(ent("milestone", x["id"], "CREATE", "remote unavailable; assuming absent"))
        for x in m["issues"]:
            out.append(ent("issue", x["task_id"], "CREATE", "remote unavailable; assuming absent"))
        return out
    by_t = {}
    for r in rem["milestones"]:
        by_t.setdefault(r["title"], r)
    for x in m["milestones"]:
        r = by_t.get(x["title"])
        if r is None:
            out.append(ent("milestone", x["id"], "CREATE", "no remote milestone with this title"))
        elif r["state"] != "open":
            out.append(ent("milestone", x["id"], "SKIP", f"remote milestone #{r['number']} is {r['state']}; never modified", r["number"], r["url"]))
        elif r["description"].strip() == (x.get("description") or "").strip() and r["due_on"] == x.get("due_on"):
            out.append(ent("milestone", x["id"], "SKIP", f"remote milestone #{r['number']} unchanged", r["number"], r["url"]))
        else:
            out.append(ent("milestone", x["id"], "UPDATE", f"remote milestone #{r['number']} differs in description or due date", r["number"], r["url"]))
    groups = {}
    for r in rem["issues"]:
        if r["task_id"]:
            groups.setdefault(r["task_id"], []).append(r)
    wanted = set()
    for x in m["issues"]:
        t = x["task_id"]
        wanted.add(t)
        grp = sorted(groups.get(t, []), key=lambda r: r["number"] or 0)
        if len(grp) > 1:
            nums = ", ".join(f"#{r['number']}" for r in grp)
            out.append(ent("issue", t, "CONFLICT", f"duplicate remote issues {nums} share this task ID; none modified"))
        elif not grp:
            out.append(ent("issue", t, "CREATE", "no remote issue carries this task ID"))
        else:
            r = grp[0]
            if r["state"] != "open":
                out.append(ent("issue", t, "SKIP", f"remote #{r['number']} is {r['state']}; never reopened or deleted", r["number"], r["url"]))
                continue
            diffs = []
            if r["title"] != x["title"]:
                diffs.append("title")
            if merge(r["body"], x) != r["body"]:
                diffs.append("managed body")
            if set(r["labels"]) != set(x.get("labels") or []):
                diffs.append("labels")
            if x.get("milestone") and r["milestone"] != ms_t[x["milestone"]]:
                diffs.append("milestone")
            if diffs:
                out.append(ent("issue", t, "UPDATE", f"remote #{r['number']} differs in {', '.join(diffs)}", r["number"], r["url"]))
            else:
                out.append(ent("issue", t, "SKIP", f"remote #{r['number']} unchanged", r["number"], r["url"]))
    for t in sorted(set(groups) - wanted):
        nums = ", ".join(f"#{r['number']}" for r in sorted(groups[t], key=lambda r: r["number"] or 0))
        out.append(ent("issue", t, "ORPHAN", f"remote {nums} carry this task ID but are absent from the mapping; never deleted"))
    return out


def margs(x):
    a = ["-f", f"title={x['title']}", "-f", f"description={x.get('description') or ''}"]
    d = x.get("due_on")
    if d:
        a += ["-f", f"due_on={d}T00:00:00Z"]
    return a


def proj_num(g, m):
    n = m["project"].get("number")
    if n:
        return n
    try:
        data = g.js(["project", "list", "--owner", m["project"]["owner"], "--format", "json", "--limit", "100"])
    except Fail:
        return None
    items = data.get("projects") if isinstance(data, dict) else data
    for x in items or []:
        if isinstance(x, dict) and x.get("title") == m["project"]["title"]:
            return x.get("number")
    return None


def apply(g, m, rem, pl):
    repo = m["repository"]
    done = []
    fails = []
    have = set(rem["labels"])
    for x in m["issues"]:
        for lb in x.get("labels") or []:
            if lb in have:
                continue
            try:
                g.run(["label", "create", "--repo", repo, "--color", "ededed", lb])
                have.add(lb)
                done.append(f"created label {lb}")
            except Fail as e:
                fails.append(f"label {lb}: {e}")
    mby = {x["id"]: x for x in m["milestones"]}
    iby = {x["task_id"]: x for x in m["issues"]}
    mt = {x["id"]: x["title"] for x in m["milestones"]}
    by_num = {r["number"]: r for r in rem["issues"]}
    urls = {}
    for p in pl:
        try:
            if p["kind"] == "milestone" and p["action"] == "CREATE":
                x = mby[p["id"]]
                g.js(["api", f"repos/{repo}/milestones", "-X", "POST"] + margs(x))
                done.append(f"created milestone {p['id']}")
            elif p["kind"] == "milestone" and p["action"] == "UPDATE":
                x = mby[p["id"]]
                g.js(["api", f"repos/{repo}/milestones/{p['number']}", "-X", "PATCH"] + margs(x))
                done.append(f"updated milestone {p['id']}")
            elif p["kind"] == "issue" and p["action"] == "CREATE":
                x = iby[p["id"]]
                a = ["issue", "create", "--repo", repo, "--title", x["title"], "--body-file", "-"]
                for lb in x.get("labels") or []:
                    a += ["--label", lb]
                if x.get("milestone"):
                    a += ["--milestone", mt[x["milestone"]]]
                u = line(g.run(a, fresh(x)))
                if u.startswith("http"):
                    urls[p["id"]] = u
                done.append(f"created issue {p['id']}")
            elif p["kind"] == "issue" and p["action"] == "UPDATE":
                x = iby[p["id"]]
                r = by_num.get(p["number"]) or {}
                a = ["issue", "edit", str(p["number"]), "--repo", repo, "--title", x["title"], "--body-file", "-"]
                for lb in x.get("labels") or []:
                    a += ["--add-label", lb]
                for lb in r.get("labels") or []:
                    if lb not in (x.get("labels") or []):
                        a += ["--remove-label", lb]
                if x.get("milestone"):
                    a += ["--milestone", mt[x["milestone"]]]
                g.run(a, merge(r.get("body", ""), x))
                if p["url"]:
                    urls[p["id"]] = p["url"]
                done.append(f"updated issue {p['id']}")
            elif p["kind"] == "issue" and p["action"] == "SKIP" and p["url"]:
                urls[p["id"]] = p["url"]
        except Fail as e:
            fails.append(f"{p['kind']} {p['id']}: {e}")
    n = proj_num(g, m)
    if urls and n:
        for t in sorted(urls):
            try:
                g.run(["project", "item-add", str(n), "--owner", m["project"]["owner"], "--url", urls[t], "--format", "json"])
                done.append(f"linked issue {t} to project")
            except Fail as e:
                fails.append(f"project link {t}: {e}")
    elif urls:
        done.append("project number unresolved; skipped project linking")
    return done, fails


class Lock:
    def __init__(self, p):
        self.p = Path(p)
        self.f = None

    def __enter__(self):
        self.p.parent.mkdir(parents=True, exist_ok=True)
        self.f = open(self.p, "a+", encoding="utf-8")
        try:
            fcntl.flock(self.f, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            self.f.close()
            self.f = None
            raise Fail(f"another sync holds the lock: {self.p}", 3)
        self.f.seek(0)
        self.f.truncate()
        self.f.write(f"pid={os.getpid()}\n")
        self.f.flush()
        return self

    def __exit__(self, *a):
        if self.f is not None:
            fcntl.flock(self.f, fcntl.LOCK_UN)
            self.f.close()
            self.f = None


def lock_state(p):
    p = Path(p)
    if not p.exists():
        return "free (no lock file)"
    try:
        f = open(p, "r+")
    except OSError:
        return "held or unreadable"
    try:
        fcntl.flock(f, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        f.close()
        return "held"
    fcntl.flock(f, fcntl.LOCK_UN)
    f.close()
    return "free"


def counts(pl):
    c = {}
    for p in pl:
        c[p["action"]] = c.get(p["action"], 0) + 1
    return c


def show(pl, note):
    for p in pl:
        tail = f" #{p['number']}" if p["number"] else ""
        print(f"{p['action']:<9} {p['kind']:<9} {p['id']}{tail}  {p['reason']}")
    c = counts(pl)
    parts = ", ".join(f"{k.lower()}={c[k]}" for k in sorted(c))
    print(f"summary: {parts or 'empty'}")
    if note:
        print(f"note: {note}")


def get(a):
    m = load(a.mapping)
    e = check(m)
    if e:
        raise Fail("\n".join(e), 2)
    return m


def cmd_validate(a):
    m = get(a)
    if a.json:
        print(json.dumps({"valid": True, "repository": m["repository"], "milestones": len(m["milestones"]), "issues": len(m["issues"])}, indent=2))
    else:
        print(f"valid: {m['repository']} with {len(m['milestones'])} milestone(s) and {len(m['issues'])} issue(s)")
    return 0


def cmd_status(a):
    m = get(a)
    g = Gh(a.gh, a.retries, a.backoff)
    auth = g.auth()
    repo_ok = False
    if auth:
        try:
            g.js(["repo", "view", m["repository"], "--json", "nameWithOwner"])
            repo_ok = True
        except Fail:
            repo_ok = False
    st = {
        "repository": m["repository"], "milestones": len(m["milestones"]), "issues": len(m["issues"]),
        "gh_found": g.has(), "gh_authenticated": auth, "repository_visible": repo_ok,
        "lock": lock_state(a.lock), "project_owner": m["project"]["owner"],
        "project_title": m["project"]["title"], "project_number": m["project"].get("number"),
    }
    if a.json:
        print(json.dumps(st, indent=2))
    else:
        print(f"repository: {st['repository']}")
        print(f"mapping: {st['milestones']} milestone(s), {st['issues']} issue(s)")
        print(f"project: {st['project_owner']} / {st['project_title']} (number: {st['project_number']})")
        print(f"gh: found={str(st['gh_found']).lower()} authenticated={str(auth).lower()} repository_visible={str(repo_ok).lower()}")
        print(f"lock: {st['lock']}")
    return 0


def cmd_plan(a):
    m = get(a)
    g = Gh(a.gh, a.retries, a.backoff)
    rem, note = try_remote(g, m["repository"], a.offline)
    pl = mkplan(m, rem)
    if a.json:
        print(json.dumps({"remote_available": rem is not None, "note": note, "plan": pl, "summary": counts(pl)}, indent=2))
    else:
        show(pl, note)
    return 0


def cmd_sync(a):
    m = get(a)
    g = Gh(a.gh, a.retries, a.backoff)
    if a.dry_run:
        rem, note = try_remote(g, m["repository"], a.offline)
        pl = mkplan(m, rem)
        if a.json:
            print(json.dumps({"dry_run": True, "remote_available": rem is not None, "note": note, "plan": pl, "summary": counts(pl)}, indent=2))
        else:
            print("dry run: no changes will be made")
            show(pl, note)
        return 0
    fails = []
    with Lock(a.lock):
        rem = strict_remote(g, m["repository"])
        pl = mkplan(m, rem)
        for p in pl:
            if p["action"] in ("CONFLICT", "ORPHAN"):
                print(f"warning: {p['action']} {p['kind']} {p['id']}: {p['reason']}")
        done, fails = apply(g, m, rem, pl)
        for d in done:
            print(f"done: {d}")
        for f in fails:
            print(f"error: {f}", file=sys.stderr)
        print(f"summary: {len(done)} change(s), {len(fails)} failure(s)")
    return 1 if fails else 0


def fetch(a, m, g):
    with Lock(a.lock):
        if a.offline:
            return None, "offline flag set"
        return strict_remote(g, m["repository"]), ""


def split(pl):
    drift = [p for p in pl if p["action"] != "SKIP"]
    ok = [p for p in pl if p["action"] == "SKIP"]
    return drift, ok


def cmd_report(a):
    m = get(a)
    g = Gh(a.gh, a.retries, a.backoff)
    rem, note = fetch(a, m, g)
    pl = mkplan(m, rem)
    drift, ok = split(pl)
    dup = {}
    orph = []
    if rem is not None:
        groups = {}
        for r in rem["issues"]:
            if r["task_id"]:
                groups.setdefault(r["task_id"], []).append(r["number"])
        wanted = {x["task_id"] for x in m["issues"]}
        for t in sorted(groups):
            nums = sorted(groups[t])
            if len(nums) > 1:
                dup[t] = nums
            if t not in wanted:
                orph.append({"task_id": t, "numbers": nums})
    rep = {
        "repository": m["repository"], "remote_available": rem is not None, "note": note,
        "mapping_milestones": len(m["milestones"]), "mapping_issues": len(m["issues"]),
        "remote_issues": len(rem["issues"]) if rem else None,
        "remote_milestones": len(rem["milestones"]) if rem else None,
        "plan_summary": counts(pl), "verified": ok, "drift": drift, "in_sync": rem is not None and not drift,
        "duplicate_task_ids": dup, "orphan_task_ids": orph,
        "project": {"owner": m["project"]["owner"], "title": m["project"]["title"], "number": m["project"].get("number")},
    }
    if a.json:
        print(json.dumps(rep, indent=2))
    else:
        print(f"repository: {rep['repository']}")
        print(f"mapping: {rep['mapping_milestones']} milestone(s), {rep['mapping_issues']} issue(s)")
        print(f"remote: available={str(rem is not None).lower()} issues={rep['remote_issues']} milestones={rep['remote_milestones']}")
        print(f"plan: {rep['plan_summary']}")
        print(f"verified: {len(ok)} item(s) unchanged")
        print(f"duplicate remote task IDs: {dup or 'none'}")
        print(f"orphan remote task IDs: {[o['task_id'] for o in orph] or 'none'}")
        if note:
            print(f"note: {note}")
    return 0


def cmd_reconcile(a):
    m = get(a)
    g = Gh(a.gh, a.retries, a.backoff)
    rem, note = fetch(a, m, g)
    pl = mkplan(m, rem)
    drift, ok = split(pl)
    if a.json:
        print(json.dumps({"remote_available": rem is not None, "note": note, "drift": drift, "verified": ok, "in_sync": rem is not None and not drift, "summary": counts(pl)}, indent=2))
    else:
        for p in drift:
            print(f"drift {p['action']:<9} {p['kind']:<9} {p['id']}  {p['reason']}")
        print(f"verified: {len(ok)} item(s) unchanged")
        print(f"summary: {len(drift)} drift item(s)")
        if note:
            print(f"note: {note}")
    return 1 if drift else 0


def main():
    p = argparse.ArgumentParser(prog="community-sync", description="Synchronize the Community mapping to GitHub through the gh CLI.")
    p.add_argument("--mapping", default="docs/community/mapping.json")
    p.add_argument("--lock", default=".scratch/dev/community-sync.lock")
    p.add_argument("--gh", default="gh")
    p.add_argument("--retries", type=int, default=5)
    p.add_argument("--backoff", type=float, default=1.0)
    s = p.add_subparsers(dest="cmd", required=True)
    s.add_parser("validate").add_argument("--json", action="store_true")
    s.add_parser("status").add_argument("--json", action="store_true")
    for n in ("plan", "report"):
        q = s.add_parser(n)
        q.add_argument("--json", action="store_true")
        q.add_argument("--offline", action="store_true")
    q = s.add_parser("sync")
    q.add_argument("--dry-run", action="store_true")
    q.add_argument("--offline", action="store_true")
    q.add_argument("--json", action="store_true")
    q = s.add_parser("reconcile")
    q.add_argument("--json", action="store_true")
    q.add_argument("--offline", action="store_true")
    a = p.parse_args()
    if a.cmd == "sync" and not a.dry_run:
        p.error("Local publication retired. Read and update GitHub Project 1 with scripts/community/board.py.")
    fn = {"validate": cmd_validate, "status": cmd_status, "plan": cmd_plan, "sync": cmd_sync, "report": cmd_report, "reconcile": cmd_reconcile}[a.cmd]
    return fn(a)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Fail as e:
        for ln in str(e).splitlines() or [str(e)]:
            print(f"error: {ln}", file=sys.stderr)
        sys.exit(e.code)
    except BrokenPipeError:
        sys.exit(1)
