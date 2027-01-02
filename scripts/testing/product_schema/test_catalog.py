import importlib.util
import io
import ipaddress
import json
import os
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from unittest.mock import patch

CATALOG = Path(__file__).resolve().parent / "catalog.py"
MIG = "migrations/postgres/holding-write/0001_probe.sql"
SYM_RE = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*(?:::[A-Za-z_][A-Za-z0-9_]*)?\Z")
PG_REDIR = (
    "PGSERVICE", "PGSERVICEFILE", "PGOPTIONS", "PGHOSTADDR", "PGLOADBALANCEHOSTS",
    "PGPASSFILE", "PGSSLMODE", "PGSSLROOTCERT", "PGSSLCERT", "PGSSLKEY", "PGSSLCRL",
    "PGSSLGSSENCRYPTION", "PGGSSENCRYPTION", "PGREQUIREAUTH", "PGREQUIRESSL",
    "PGCHANNELBINDING", "PGTARGETSESSIONATTRS", "PGMINPROTOCOLVERSION",
    "PGMAXPROTOCOLVERSION",
)
PG_KEYS = ("PGHOST", "PGPORT", "PGUSER", "PGDATABASE", "PGPASSWORD") + PG_REDIR


def pg_env():
    e = {k: v for k, v in os.environ.items() if k not in PG_KEYS}
    e.update({"PGHOST": "127.0.0.1", "PGPORT": "5432", "PGUSER": "erpx_dev", "PGDATABASE": "erpx_dev_probe"})
    return e


def _loopback(host, port):
    try:
        return ipaddress.ip_address(host).is_loopback
    except ValueError:
        pass
    try:
        rows = socket.getaddrinfo(host, port, type=socket.SOCK_STREAM)
    except (OSError, UnicodeError):
        return False
    if not rows:
        return False
    for r in rows:
        try:
            if not ipaddress.ip_address(r[4][0]).is_loopback:
                return False
        except (ValueError, IndexError, TypeError):
            return False
    return True


def probe_env(src=None):
    s = os.environ if src is None else src
    bad = [k for k in PG_REDIR if k in s]
    if not bad and not any(k in s for k in ("PGHOST", "PGPORT", "PGUSER", "PGDATABASE")):
        return None
    if bad:
        raise ValueError("producer database environment invalid: inherited " + bad[0] + " redirect")
    host = s.get("PGHOST", "")
    port = s.get("PGPORT", "")
    db = s.get("PGDATABASE", "")
    usr = s.get("PGUSER", "")
    if host not in ("127.0.0.1", "localhost", "::1"):
        raise ValueError("producer database environment invalid: PGHOST must be explicit loopback")
    if not re.fullmatch(r"(0|[1-9][0-9]*)", port or "") or not 1 <= int(port) <= 65535:
        raise ValueError("producer database environment invalid: PGPORT must be numeric")
    if not re.fullmatch(r"erpx_dev_[a-z_][a-z0-9_]*", db or ""):
        raise ValueError("producer database environment invalid: PGDATABASE must be erpx_dev_*")
    if not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", usr or ""):
        raise ValueError("producer database environment invalid: PGUSER must be explicit")
    if not _loopback(host, int(port)):
        raise ValueError("producer database environment invalid: PGHOST must be explicit loopback")
    env = {k: s[k] for k in ("PATH", "LANG", "LC_ALL", "TZ") if k in s}
    if "PGPASSWORD" in s:
        env["PGPASSWORD"] = s["PGPASSWORD"]
    env.update({"PGHOST": host, "PGHOSTADDR": "::1" if host == "::1" else "127.0.0.1", "PGPORT": port, "PGDATABASE": db, "PGUSER": usr})
    return env


def irow(table, owner="files", symbol=None, access="read", boundary="files", migration=MIG):
    return {
        "source": "modules/" + owner + "/server/src/adapters/probe_" + owner + ".rs",
        "symbol": symbol or "load_" + table,
        "table": table,
        "access": access,
        "boundary": boundary,
        "migration": migration,
    }


def trow(name):
    return {"kind": "table", "source": name, "target": name, "name": name}


def frow(src, dst, name):
    return {"kind": "fk", "source": src, "target": dst, "name": name}


def vrow(src, dst):
    return {"kind": "view", "source": src, "target": dst, "name": src}


class CatalogTest(unittest.TestCase):
    def _evidence(self, root, inv, omit_src, omit_mig, src_txt, mig_txt):
        srcs = {}
        migs = {}
        for rows in inv.values():
            if not isinstance(rows, list):
                continue
            for r in rows:
                if not isinstance(r, dict):
                    continue
                tbl = r.get("table")
                sym = r.get("symbol")
                acc = r.get("access")
                if (
                    isinstance(tbl, str)
                    and tbl
                    and isinstance(sym, str)
                    and SYM_RE.match(sym)
                    and acc in ("read", "write")
                    and isinstance(r.get("source"), str)
                ):
                    srcs.setdefault(r["source"], {}).setdefault(sym, set()).add((tbl, acc))
                mg = r.get("migration")
                if isinstance(mg, str) and mg and isinstance(tbl, str) and tbl:
                    migs.setdefault(mg, set()).add(tbl)
        for rel, fns in srcs.items():
            if rel in omit_src or Path(rel).is_absolute() or ".." in Path(rel).parts:
                continue
            if rel in src_txt:
                txt = src_txt[rel]
            else:
                parts = []
                impls = {}
                for sym in sorted(fns):
                    stmts = []
                    for n, (tbl, acc) in enumerate(sorted(fns[sym])):
                        if acc == "write":
                            sql = f"INSERT INTO {tbl} (id) VALUES ($1)"
                        else:
                            sql = f"SELECT id FROM {tbl} WHERE id = $1"
                        stmts.append(f'let q{n} = "{sql}";')
                    ret = " ".join(f"q{n}" for n in range(len(stmts)))
                    body = f"{{ {' '.join(stmts)} {ret} }}"
                    if "::" in sym:
                        typ, meth = sym.split("::", 1)
                        impls.setdefault(typ, []).append(f"pub fn {meth}() {body}")
                    else:
                        parts.append(f"pub fn {sym}() {body}")
                for typ in sorted(impls):
                    parts.append("impl " + typ + " { " + " ".join(impls[typ]) + " }")
                txt = "\n".join(parts) + "\n"
            p = root / rel
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_text(txt, encoding="utf-8")
        for rel, tbls in migs.items():
            if rel in omit_mig or Path(rel).is_absolute() or ".." in Path(rel).parts:
                continue
            if rel in mig_txt:
                txt = mig_txt[rel]
            else:
                txt = "".join(f"CREATE TABLE {t} (id text PRIMARY KEY);\n" for t in sorted(tbls))
            p = root / rel
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_text(txt, encoding="utf-8")

    def go(self, cat, inv=None, cutover=False, make_cat=True, omit_src=(), omit_mig=(), src_txt=None, mig_txt=None, raw_inv=None, extra_files=None, inv_link=False, live_env=None, live_rc=0, live_stderr="", live_stdout=None, offline=False, live_missing_psql=False):
        with tempfile.TemporaryDirectory() as td:
            root = Path(td) / "repo"
            fdir = root / "scripts/testing/product_schema/files"
            fdir.mkdir(parents=True)
            if inv is None:
                inv = {"pilot.json": [irow("attachments")]}
            for name, rows in inv.items():
                if raw_inv is not None and name in raw_inv:
                    (fdir / name).write_text(raw_inv[name], encoding="utf-8")
                elif inv_link:
                    out = Path(td) / ("outside_" + name)
                    out.write_text(json.dumps(rows), encoding="utf-8")
                    (fdir / name).symlink_to(out)
                else:
                    (fdir / name).write_text(json.dumps(rows), encoding="utf-8")
            for rel, txt in (extra_files or {}).items():
                p = root / rel
                p.parent.mkdir(parents=True, exist_ok=True)
                p.write_text(txt, encoding="utf-8")
            self._evidence(root, inv, set(omit_src), set(omit_mig), src_txt or {}, mig_txt or {})
            cpath = Path(td) / "catalog.jsonl"
            if make_cat:
                lines = [x if isinstance(x, str) else json.dumps(x) for x in cat]
                cpath.write_text("\n".join(lines) + ("\n" if lines else ""), encoding="utf-8")
            if cutover and not offline:
                return self._live(root, cpath, cat, live_env, live_rc, live_stderr, live_stdout, live_missing_psql)
            cmd = [sys.executable, str(CATALOG), "--root", str(root), "--catalog", str(cpath)]
            if cutover:
                cmd.append("--cutover")
            return subprocess.run(cmd, capture_output=True, text=True, timeout=60)

    def _live(self, root, cpath, cat, live_env, live_rc, live_stderr, live_stdout, live_missing_psql=False):
        spec = importlib.util.spec_from_file_location("catalog_gate_live", CATALOG)
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
        lines = [x if isinstance(x, str) else json.dumps(x) for x in cat]
        trusted = live_stdout if live_stdout is not None else ("\n".join(lines) + ("\n" if lines else ""))
        raw = trusted.encode() if isinstance(trusted, str) else trusted
        self.live_calls = []
        self.live_envs = []
        real = subprocess.run

        def fake(*a, **k):
            argv = list(a[0]) if a else list(k.get("args") or [])
            joined = " ".join(str(x) for x in argv)
            is_psql = bool(argv) and "psql" in str(argv[0]).rsplit("/", 1)[-1]
            if is_psql or "catalog.sql" in joined:
                self.live_calls.append(argv)
                self.live_envs.append(dict(k.get("env") or {}))
                return subprocess.CompletedProcess(
                    argv, live_rc, stdout=raw if live_rc == 0 else b"", stderr=live_stderr
                )
            return real(*a, **k)

        env = pg_env()
        for key, val in (live_env or {}).items():
            if val is None:
                env.pop(key, None)
            else:
                env[key] = val
        keys = tuple(dict.fromkeys(PG_KEYS + tuple(env)))
        saved = {key: os.environ.get(key) for key in keys}
        out = io.StringIO()
        try:
            for key in keys:
                if key in env:
                    os.environ[key] = env[key]
                else:
                    os.environ.pop(key, None)
            psql = None if live_missing_psql else "/fake/psql"
            with patch.object(mod.shutil, "which", return_value=psql), patch.object(mod.subprocess, "run", side_effect=fake), redirect_stdout(out):
                try:
                    rc = mod.main(["--root", str(root), "--live", "--cutover"])
                except SystemExit as x:
                    rc = x.code if isinstance(x.code, int) else 1
        finally:
            for key, val in saved.items():
                if val is None:
                    os.environ.pop(key, None)
                else:
                    os.environ[key] = val
        return subprocess.CompletedProcess([], rc, stdout=out.getvalue(), stderr="")

    def ok(self, cat, **kw):
        p = self.go(cat, **kw)
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)

    def bad(self, cat, **kw):
        p = self.go(cat, **kw)
        self.assertNotEqual(p.returncode, 0, p.stdout + p.stderr)

    def test_standalone_table(self):
        self.ok([trow("attachments")])
        p = self.go([trow("attachments")], cutover=True)
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn("tables=1", p.stdout)
        self.assertIn("errors=0", p.stdout)
        self.assertIn("blockers=0", p.stdout)

    def test_missing_catalog(self):
        self.bad([trow("attachments")], make_cat=False)
        self.bad([trow("attachments")], make_cat=False, cutover=True, offline=True)

    def test_malformed_catalog(self):
        cases = [
            "not json",
            "[1, 2]",
            {"kind": "table", "source": "attachments", "target": "attachments"},
            {**trow("attachments"), "extra": "x"},
            {"kind": "index", "source": "attachments", "target": "attachments", "name": "attachments"},
            {"kind": "table", "source": "attachments", "target": "other_table", "name": "attachments"},
            {"kind": "table", "source": "attachments", "target": "attachments", "name": "other_table"},
            {"kind": "table", "source": "Attachments", "target": "Attachments", "name": "Attachments"},
            {
                "kind": "table",
                "source": "public.attachments",
                "target": "public.attachments",
                "name": "public.attachments",
            },
            {"kind": "view", "source": "probe_view", "target": "attachments", "name": "probe_other"},
            {"kind": "fk", "source": "probe_child", "target": "attachments", "name": "child-parent_fk"},
            '{"kind":"table","kind":"table","source":"attachments","target":"attachments","name":"attachments"}',
            {"kind": 1, "source": "attachments", "target": "attachments", "name": "attachments"},
            {"kind": "table", "source": 1, "target": "attachments", "name": "attachments"},
            {"kind": "table", "source": "attachments", "target": "attachments", "name": None},
            {"kind": "table", "source": "", "target": "", "name": ""},
        ]
        for case in cases:
            with self.subTest(case=repr(case)):
                self.bad([case])
        self.bad(["not json"], cutover=True)
        self.bad([trow("attachments"), ""])

    def test_unknown_relation(self):
        inv = {"pilot.json": [irow("probe_child")]}
        cat = [trow("probe_child"), frow("probe_child", "probe_ghost", "probe_child_ghost_fk")]
        self.bad(cat, inv=inv)
        self.bad(cat, inv=inv, cutover=True)
        self.bad([trow("attachments"), vrow("probe_view", "probe_ghost")])

    def test_fk_same_owner(self):
        cat = [
            trow("probe_parent"),
            trow("probe_child"),
            frow("probe_child", "probe_parent", "probe_child_parent_fk"),
        ]
        inv = {"pilot.json": [irow("probe_parent"), irow("probe_child")]}
        self.ok(cat, inv=inv)
        self.ok(cat, inv=inv, cutover=True)

    def test_fk_outbound_cross_owner(self):
        cat = [
            trow("probe_parent"),
            trow("probe_child"),
            frow("probe_child", "probe_parent", "probe_child_parent_fk"),
        ]
        inv = {"pilot.json": [irow("probe_parent", owner="other"), irow("probe_child")]}
        self.ok(cat, inv=inv)
        p = self.go(cat, inv=inv, cutover=True)
        self.assertNotEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn("fk probe_child -> probe_parent [probe_child_parent_fk]: files -> other external", p.stdout)

    def test_fk_inbound_cross_owner(self):
        cat = [
            trow("probe_parent"),
            trow("probe_child"),
            frow("probe_child", "probe_parent", "probe_child_parent_fk"),
        ]
        inv = {"pilot.json": [irow("probe_parent"), irow("probe_child", owner="other")]}
        self.ok(cat, inv=inv)
        p = self.go(cat, inv=inv, cutover=True)
        self.assertNotEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn("fk probe_child -> probe_parent [probe_child_parent_fk]: other -> files external", p.stdout)

    def test_fk_unknown_owner_outbound(self):
        cat = [
            trow("probe_child"),
            trow("probe_ghost"),
            frow("probe_child", "probe_ghost", "probe_child_ghost_fk"),
        ]
        inv = {"pilot.json": [irow("probe_child")]}
        self.ok(cat, inv=inv)
        p = self.go(cat, inv=inv, cutover=True)
        self.assertNotEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn("fk probe_child -> probe_ghost [probe_child_ghost_fk]: unknown owner", p.stdout)

    def test_fk_unknown_owner_inbound(self):
        cat = [
            trow("probe_ghost"),
            trow("probe_parent"),
            frow("probe_ghost", "probe_parent", "probe_ghost_parent_fk"),
        ]
        inv = {"pilot.json": [irow("probe_parent")]}
        self.ok(cat, inv=inv)
        p = self.go(cat, inv=inv, cutover=True)
        self.assertNotEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn("fk probe_ghost -> probe_parent [probe_ghost_parent_fk]: unknown owner", p.stdout)

    def test_unsupported_fk_edges_rejected(self):
        inv = {"pilot.json": [irow("probe_parent"), irow("probe_child")]}
        base = [trow("probe_parent"), trow("probe_child")]
        self.ok(base, inv=inv)
        self.ok(base, inv=inv, cutover=True)
        cases = [
            frow("probe_ext.referrer", "probe_child", "referrer_pid_fkey"),
            frow("probe_child", "probe_ext.referrer", "child_referrer_fk"),
            frow("QuotedRef", "probe_child", "QuotedRef_pid_fkey"),
            frow("probe_referrer", "probe_child", "fk with space"),
        ]
        for case in cases:
            with self.subTest(case=case):
                self.bad(base + [case], inv=inv)
                self.bad(base + [case], inv=inv, cutover=True)

    def test_view_chain_same_owner(self):
        cat = [trow("probe_base"), vrow("probe_v1", "probe_base"), vrow("probe_v2", "probe_v1")]
        inv = {"pilot.json": [irow("probe_base")]}
        self.ok(cat, inv=inv)
        self.ok(cat, inv=inv, cutover=True)

    def test_view_cycle_no_cutover(self):
        spec = importlib.util.spec_from_file_location("catalog_gate_cycle", CATALOG)
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
        deps, errs = mod.view_deps(
            {"probe_v1": ["probe_v2"], "probe_v2": ["probe_v1"]}, {"probe_base"}
        )
        self.assertTrue(errs)
        self.assertTrue(any("dependency cycle" in e for e in errs))
        deps, errs = mod.view_deps({"probe_v1": ["probe_v1"]}, {"probe_base"})
        self.assertTrue(errs)
        dag = {
            "probe_left": ["probe_base"],
            "probe_right": ["probe_base"],
            "probe_top": ["probe_left", "probe_right"],
        }
        deps, errs = mod.view_deps(dag, {"probe_base"})
        self.assertFalse(errs)
        self.assertEqual(deps["probe_top"], {"probe_base"})
        self.assertEqual(deps["probe_left"], {"probe_base"})
        cat = [trow("probe_base"), vrow("probe_v1", "probe_v2"), vrow("probe_v2", "probe_v1")]
        inv = {"pilot.json": [irow("probe_base")]}
        self.bad(cat, inv=inv)
        p = self.go(cat, inv=inv, cutover=True)
        self.assertNotEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn("dependency cycle", p.stdout)
        self.assertIn("probe_v1 -> probe_v2 -> probe_v1", p.stdout)
        dag_cat = [
            trow("probe_base"),
            vrow("probe_left", "probe_base"),
            vrow("probe_right", "probe_base"),
            vrow("probe_top", "probe_left"),
            vrow("probe_top", "probe_right"),
        ]
        self.ok(dag_cat, inv=inv)
        p = self.go(dag_cat, inv=inv, cutover=True)
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertNotIn("dependency cycle", p.stdout)

    def test_view_chain_cross_owner(self):
        cat = [
            trow("probe_files_base"),
            trow("probe_other_base"),
            vrow("probe_v1", "probe_files_base"),
            vrow("probe_v2", "probe_v1"),
            vrow("probe_v2", "probe_other_base"),
        ]
        inv = {"pilot.json": [irow("probe_files_base"), irow("probe_other_base", owner="other")]}
        self.ok(cat, inv=inv)
        p = self.go(cat, inv=inv, cutover=True)
        self.assertNotEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn("view probe_v2: spans owners files,other", p.stdout)

    def test_view_foreign_table_evidence_gate(self):
        cat = [trow("probe_child"), trow("probe_foreign"), vrow("probe_v1", "probe_foreign")]
        inv = {"pilot.json": [irow("probe_child")]}
        self.ok(cat, inv=inv)
        p = self.go(cat, inv=inv, cutover=True)
        self.assertNotEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn("table probe_foreign: missing inventory evidence", p.stdout)
        self.assertIn("view probe_v1: depends on probe_foreign with unknown owner", p.stdout)
        inv2 = {"pilot.json": [irow("probe_child"), irow("probe_foreign")]}
        self.ok(cat, inv=inv2)
        p = self.go(cat, inv=inv2, cutover=True)
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn("tables=2", p.stdout)

    def test_view_sequence_target_fail_closed(self):
        cat = [trow("probe_child"), vrow("probe_v1", "probe_child_seq")]
        inv = {"pilot.json": [irow("probe_child")]}
        self.bad(cat, inv=inv)
        self.bad(cat, inv=inv, cutover=True)
        p = self.go(cat, inv=inv, cutover=True)
        self.assertIn("view probe_v1: unknown relation probe_child_seq", p.stdout)

    def test_partition_parent_only_mapping(self):
        cat = [
            trow("probe_receipts"),
            trow("probe_child"),
            frow("probe_child", "probe_receipts", "probe_child_receipts_fk"),
            vrow("probe_v1", "probe_receipts"),
        ]
        inv = {"pilot.json": [irow("probe_receipts"), irow("probe_child")]}
        self.ok(cat, inv=inv)
        p = self.go(cat, inv=inv, cutover=True)
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn("tables=2", p.stdout)
        self.assertIn("view: probe_v1 -> probe_receipts", p.stdout)
        part_cat = cat + [trow("probe_receipts_p2024")]
        self.ok(part_cat, inv=inv)
        p = self.go(part_cat, inv=inv, cutover=True)
        self.assertNotEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn("table probe_receipts_p2024: missing inventory evidence", p.stdout)
        fk_part = [
            trow("probe_receipts"),
            trow("probe_child"),
            frow("probe_child", "probe_receipts_p2024", "probe_child_partition_fk"),
        ]
        self.bad(fk_part, inv=inv)
        self.bad(fk_part, inv=inv, cutover=True)
        p = self.go(fk_part, inv=inv, cutover=True)
        self.assertIn("fk probe_child_partition_fk: unknown relation probe_receipts_p2024", p.stdout)
        view_part = [trow("probe_receipts"), trow("probe_child"), vrow("probe_v1", "probe_receipts_p2024")]
        self.bad(view_part, inv=inv)
        self.bad(view_part, inv=inv, cutover=True)
        p = self.go(view_part, inv=inv, cutover=True)
        self.assertIn("view probe_v1: unknown relation probe_receipts_p2024", p.stdout)

    def test_temp_named_schema_rows_rejected(self):
        names = [
            "pg_temp.probe_staging",
            "pg_temp_1.probe_staging",
            "pg_toast_temp.probe_staging",
            "pg_toast_temp_1.probe_staging",
        ]
        for name in names:
            row = {"kind": "table", "source": name, "target": name, "name": name}
            with self.subTest(name=name):
                self.bad([row])
                self.bad([row], cutover=True)
        self.ok([trow("attachments")], cutover=True)

    def test_duplicate_catalog(self):
        self.bad([trow("attachments"), trow("attachments")])
        self.bad([trow("attachments"), trow("attachments")], cutover=True)

    def test_duplicate_inventory(self):
        inv = {"pilot.json": [irow("attachments")], "extra.json": [irow("attachments")]}
        self.bad([trow("attachments")], inv=inv)
        self.bad([trow("attachments")], inv=inv, cutover=True)
        dup = irow("attachments")
        self.bad([trow("attachments")], inv={"pilot.json": [dup, dict(dup)]})

    def test_conflicting_ownership(self):
        inv = {"pilot.json": [irow("probe_shared"), irow("probe_shared", owner="other")]}
        self.ok([trow("probe_shared")], inv=inv)
        p = self.go([trow("probe_shared")], inv=inv, cutover=True)
        self.assertNotEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn("ownership conflict", p.stdout)

    def test_missing_ownership_no_evidence(self):
        cat = [trow("attachments"), trow("probe_orphan")]
        self.ok(cat)
        p = self.go(cat, cutover=True)
        self.assertNotEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn("table probe_orphan: missing inventory evidence", p.stdout)

    def test_missing_ownership_external_only(self):
        inv = {"pilot.json": [irow("probe_external", boundary="external")]}
        self.ok([trow("probe_external")], inv=inv)
        p = self.go([trow("probe_external")], inv=inv, cutover=True)
        self.assertNotEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn("unknown owner", p.stdout)

    def test_mixed_empty_inventory(self):
        inv = {"pilot.json": [irow("attachments")], "extra.json": [irow("probe_extra")]}
        cat = [trow("attachments"), trow("probe_extra")]
        self.ok(cat, inv=inv)
        self.ok(cat, inv=inv, cutover=True)
        empty = {"pilot.json": [irow("attachments")], "empty.json": []}
        self.bad([trow("attachments")], inv=empty)
        p = self.go([trow("attachments")], inv=empty, cutover=True)
        self.assertNotEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn("empty.json: inventory array must not be empty", p.stdout)

    def test_nonexistent_source_cutover(self):
        row = irow("attachments")
        p = self.go([trow("attachments")], inv={"pilot.json": [row]}, cutover=True, omit_src={row["source"]})
        self.assertNotEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn("source file missing: " + row["source"], p.stdout)

    def test_stale_migration_cutover(self):
        p = self.go(
            [trow("attachments")],
            cutover=True,
            mig_txt={MIG: "CREATE TABLE other_table (id text PRIMARY KEY);\n"},
        )
        self.assertNotEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn("migration does not create table attachments: " + MIG, p.stdout)
        p = self.go([trow("attachments")], cutover=True, omit_mig={MIG})
        self.assertNotEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn("migration file missing: " + MIG, p.stdout)

    def test_qualified_method_symbol(self):
        row = irow("attachments", symbol="ProbePort::execute")
        inv = {"pilot.json": [row]}
        self.ok([trow("attachments")], inv=inv)
        self.ok([trow("attachments")], inv=inv, cutover=True)
        wrow = irow("attachments", symbol="ProbePort::execute", access="write")
        self.ok([trow("attachments")], inv={"pilot.json": [wrow]}, cutover=True)
        bad_src = {row["source"]: 'impl ProbePort { pub fn execute() { let q0 = "SELECT id FROM other_table WHERE id = $1"; q0 } }\n'}
        self.ok([trow("attachments")], inv=inv, src_txt=bad_src)
        p = self.go([trow("attachments")], inv=inv, cutover=True, src_txt=bad_src)
        self.assertNotEqual(p.returncode, 0, p.stdout + p.stderr)

    def test_src_txt_schema_quoted_cutover(self):
        row = irow("attachments")
        src = row["source"]
        good = [
            "SELECT id FROM attachments WHERE id = $1",
            "SELECT id FROM public.attachments WHERE id = $1",
            'SELECT id FROM \\"public\\".\\"attachments\\" WHERE id = $1',
        ]
        for sql in good:
            with self.subTest(sql=sql):
                txt = f'pub fn load_attachments() {{ let q = "{sql}"; q }}\n'
                self.ok([trow("attachments")], cutover=True, src_txt={src: txt})
        bad = [
            "SELECT id FROM other_table WHERE id = $1",
            "SELECT id FROM other.attachments WHERE id = $1",
            'SELECT id FROM \\"other\\".\\"attachments\\" WHERE id = $1',
            'SELECT id FROM \\"Attachments\\" WHERE id = $1',
            'SELECT id FROM \\"PUBLIC\\".attachments WHERE id = $1',
        ]
        for sql in bad:
            with self.subTest(sql=sql):
                txt = f'pub fn load_attachments() {{ let q = "{sql}"; q }}\n'
                self.ok([trow("attachments")], src_txt={src: txt})
                p = self.go([trow("attachments")], cutover=True, src_txt={src: txt})
                self.assertNotEqual(p.returncode, 0, p.stdout + p.stderr)

    def test_mig_txt_schema_quoted_cutover(self):
        good = [
            "CREATE TABLE attachments (id text PRIMARY KEY);\n",
            "CREATE TABLE public.attachments (id text PRIMARY KEY);\n",
            'CREATE TABLE "public"."attachments" (id text PRIMARY KEY);\n',
            'CREATE TABLE "attachments" (id text PRIMARY KEY);\n',
        ]
        for mig in good:
            with self.subTest(mig=mig):
                self.ok([trow("attachments")], cutover=True, mig_txt={MIG: mig})
        bad = [
            "CREATE TABLE other.attachments (id text PRIMARY KEY);\n",
            'CREATE TABLE "Attachments" (id text PRIMARY KEY);\n',
            'CREATE TABLE "PUBLIC".attachments (id text PRIMARY KEY);\n',
        ]
        for mig in bad:
            with self.subTest(mig=mig):
                self.ok([trow("attachments")], mig_txt={MIG: mig})
                p = self.go([trow("attachments")], cutover=True, mig_txt={MIG: mig})
                self.assertNotEqual(p.returncode, 0, p.stdout + p.stderr)
                self.assertIn("migration does not create table attachments: " + MIG, p.stdout)

    def test_raw_inventory_matrix(self):
        base = irow("attachments")
        dup = '{"source": "modules/files/server/src/adapters/probe_files.rs", "source": "modules/files/server/src/adapters/probe_files.rs", "symbol": "load_attachments", "table": "attachments", "access": "read", "boundary": "files", "migration": "' + MIG + '"}'
        miss = dict(base)
        del miss["migration"]
        cases = [
            ("dupkey", "[" + dup + "]"),
            ("nonarray", json.dumps(base)),
            ("badaccess", json.dumps([{**base, "access": "delete"}])),
            ("badboundary", json.dumps([{**base, "boundary": "public"}])),
            ("filesnull", json.dumps([{**base, "migration": None}])),
            ("unresolvedmig", json.dumps([{**base, "boundary": "unresolved"}])),
            ("qualifiedtable", json.dumps([{**base, "table": "public.attachments"}])),
            ("uppertable", json.dumps([{**base, "table": "Attachments"}])),
            ("traversalsrc", json.dumps([{**base, "source": "../outside.rs"}])),
            ("traversalmig", json.dumps([{**base, "migration": "../outside.sql"}])),
            ("nonstrsym", json.dumps([{**base, "symbol": 1}])),
            ("missingkey", json.dumps([miss])),
            ("extrakey", json.dumps([{**base, "extra": "x"}])),
        ]
        for name, txt in cases:
            with self.subTest(case=name):
                self.bad([trow("attachments")], raw_inv={"pilot.json": txt})
                self.bad([trow("attachments")], cutover=True, raw_inv={"pilot.json": txt})
        self.bad([trow("attachments")], inv={})
        self.bad([trow("attachments")], inv={}, cutover=True)
        self.bad([trow("attachments")], inv_link=True)
        self.bad([trow("attachments")], inv_link=True, cutover=True)

    def test_ownerless_source_cutover(self):
        row = irow("attachments")
        row["source"] = "tools/probe_ownerless.rs"
        inv = {"pilot.json": [row]}
        self.ok([trow("attachments")], inv=inv)
        p = self.go([trow("attachments")], inv=inv, cutover=True)
        self.assertNotEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn("table attachments: unknown owner", p.stdout)

    def test_include_str_cutover(self):
        pdir = "modules/files/server/src/adapters"
        psrc = pdir + "/probe_plans.rs"
        sibling = pdir + "/probe-plans.json"
        row = irow("attachments", symbol="PROBE_PLANS_JSON")
        row["source"] = psrc
        inv = {"pilot.json": [row]}
        code = 'pub const PROBE_PLANS_JSON: &str = include_str!("probe-plans.json");\n'
        good = '{"load_attachments": "SELECT id FROM attachments WHERE id = $1"}'
        self.ok([trow("attachments")], inv=inv, cutover=True, src_txt={psrc: code}, extra_files={sibling: good})
        mutated = '{"load_attachments": "SELECT id FROM other_table WHERE id = $1"}'
        self.ok([trow("attachments")], inv=inv, src_txt={psrc: code}, extra_files={sibling: mutated})
        p = self.go([trow("attachments")], inv=inv, cutover=True, src_txt={psrc: code}, extra_files={sibling: mutated})
        self.assertNotEqual(p.returncode, 0, p.stdout + p.stderr)
        schema = '{"load_attachments": "SELECT id FROM other.attachments WHERE id = $1"}'
        p = self.go([trow("attachments")], inv=inv, cutover=True, src_txt={psrc: code}, extra_files={sibling: schema})
        self.assertNotEqual(p.returncode, 0, p.stdout + p.stderr)
        p = self.go([trow("attachments")], inv=inv, cutover=True, src_txt={psrc: code})
        self.assertNotEqual(p.returncode, 0, p.stdout + p.stderr)

    def test_fk_self_and_cycle_same_owner(self):
        cat = [trow("probe_node"), frow("probe_node", "probe_node", "probe_node_parent_fk")]
        inv = {"pilot.json": [irow("probe_node")]}
        self.ok(cat, inv=inv)
        self.ok(cat, inv=inv, cutover=True)
        cat2 = [
            trow("probe_a"),
            trow("probe_b"),
            frow("probe_a", "probe_b", "probe_a_b_fk"),
            frow("probe_b", "probe_a", "probe_b_a_fk"),
        ]
        inv2 = {"pilot.json": [irow("probe_a"), irow("probe_b")]}
        self.ok(cat2, inv=inv2)
        self.ok(cat2, inv=inv2, cutover=True)

    def test_view_source_is_table(self):
        cat = [trow("probe_base"), vrow("probe_base", "probe_base")]
        inv = {"pilot.json": [irow("probe_base")]}
        self.bad(cat, inv=inv)
        p = self.go(cat, inv=inv, cutover=True)
        self.assertNotEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn("view probe_base: source is a declared table", p.stdout)

    def test_catalog_sql_temp_exclusion_pattern(self):
        sql = (Path(__file__).resolve().parent / "catalog.sql").read_text(encoding="utf-8")
        pats = re.findall(r"!~\s*'([^']+)'", sql)
        self.assertEqual(len(pats), 5)
        self.assertEqual(set(pats), {r"^pg_(toast_)?temp(_[0-9]+)?$"})
        pat = pats[0]
        for name in ("pg_temp", "pg_temp_1", "pg_toast_temp", "pg_toast_temp_1"):
            self.assertIsNotNone(re.match(pat, name), name)
        for name in ("pg_temp_staging", "pg_toast_temp_staging", "public"):
            self.assertIsNone(re.match(pat, name), name)
        self.assertIn("relispartition", sql)
        self.assertEqual(sql.count("AND NOT c.relispartition"), 1)
        self.assertIn("AND NOT c.relispartition\n        AND c.relkind IN ('r', 'p', 'f')", sql)
        self.assertEqual(sql.count("c.relkind IN ('r', 'p', 'f')"), 1)
        self.assertEqual(sql.count("AND s0.relkind IN ('r', 'p')"), 1)
        self.assertEqual(sql.count("AND t0.relkind IN ('r', 'p')"), 1)
        self.assertEqual(sql.count("AND v.relkind IN ('v', 'm')"), 1)
        self.assertEqual(sql.count("AND t0.relkind IN ('r', 'p', 'v', 'm', 'f', 'S')"), 1)
        self.assertEqual(sql.count("NOT IN ('pg_catalog', 'information_schema', 'pg_toast')"), 5)
        self.assertIn("COALESCE(rs.root, s0.oid)", sql)
        self.assertIn("COALESCE(rt.root, t0.oid)", sql)
        self.assertEqual(sql.count("COALESCE(rt.root, t0.oid)"), 2)
        self.assertIn("'S'", sql)

    def test_catalog_sql_producer_partition_roots_and_exclusions(self):
        try:
            env = probe_env()
        except ValueError as x:
            self.fail(str(x))
        if env is None:
            self.skipTest("producer database opt-in absent: set explicit loopback erpx_dev_* PG target")
        psql = shutil.which("psql")
        if psql is None:
            self.skipTest("psql unavailable for producer catalog.sql execution")
        csql = Path(__file__).resolve().parent / "catalog.sql"
        probe = (
            "SELECT count(*) FROM pg_catalog.pg_class AS c "
            "JOIN pg_catalog.pg_namespace AS n ON n.oid = c.relnamespace "
            "WHERE n.nspname NOT IN ('pg_catalog', 'information_schema', 'pg_toast') "
            "AND c.relkind IN ('r', 'p', 'v', 'm', 'f', 'S')"
        )
        try:
            p = subprocess.run(
                [psql, "-XqAt", "-v", "ON_ERROR_STOP=1", "-c", probe],
                capture_output=True, text=True, timeout=60, env=env,
            )
        except (OSError, subprocess.SubprocessError):
            self.skipTest("disposable probe database unreachable for producer catalog.sql execution")
        if p.returncode != 0:
            self.skipTest("disposable probe database unreachable for producer catalog.sql execution")
        if p.stdout.strip() != "0":
            self.skipTest("empty disposable probe database required for producer catalog.sql execution")
        setup = "\n".join(
            [
                "CREATE SCHEMA probe_ns;",
                "CREATE TABLE public.erpx_probe_parent_part (id integer NOT NULL, PRIMARY KEY (id)) PARTITION BY RANGE (id);",
                "CREATE TABLE public.erpx_probe_parent_part_p2024 PARTITION OF public.erpx_probe_parent_part FOR VALUES FROM (0) TO (100);",
                "CREATE TABLE public.erpx_probe_child_part (id integer NOT NULL, parent_id integer NOT NULL, parent2_id integer NOT NULL, CONSTRAINT erpx_probe_child_part_parent_fk FOREIGN KEY (parent_id) REFERENCES public.erpx_probe_parent_part (id), CONSTRAINT erpx_probe_child_part_parent_fk_17 FOREIGN KEY (parent2_id) REFERENCES public.erpx_probe_parent_part (id));",
                "CREATE TABLE probe_ns.erpx_probe_ns_table (id integer NOT NULL, PRIMARY KEY (id));",
                'CREATE TABLE public."Erpx_Probe_Quoted" (id integer NOT NULL, PRIMARY KEY (id));',
                "CREATE SEQUENCE public.erpx_probe_seq;",
                "CREATE VIEW public.erpx_probe_view_part AS SELECT id FROM public.erpx_probe_parent_part_p2024;",
                "CREATE VIEW public.erpx_probe_view_seq AS SELECT nextval('public.erpx_probe_seq'::regclass) AS n;",
                "CREATE MATERIALIZED VIEW public.erpx_probe_matview_part AS SELECT id FROM public.erpx_probe_parent_part;",
                "CREATE TEMP TABLE erpx_probe_temp (id integer NOT NULL);",
                "DO $$ BEGIN IF NOT EXISTS (SELECT 1 FROM pg_catalog.pg_extension WHERE extname = 'postgres_fdw') THEN CREATE EXTENSION postgres_fdw; END IF; END $$;",
                "CREATE SERVER erpx_probe_srv FOREIGN DATA WRAPPER postgres_fdw OPTIONS (host '127.0.0.1', port '5432', dbname 'erpx_dev_probe');",
                "CREATE FOREIGN TABLE public.erpx_probe_foreign (id integer NOT NULL) SERVER erpx_probe_srv OPTIONS (table_name 'erpx_probe_foreign');",
            ]
        )
        with tempfile.TemporaryDirectory() as td:
            script = Path(td) / "probe_setup.sql"
            script.write_text(
                "\\set QUIET on\n\\pset tuples_only on\n\\pset format unaligned\nBEGIN;\n"
                + setup
                + "\n\\ir "
                + str(csql)
                + "\nROLLBACK;\n",
                encoding="utf-8",
            )
            p = subprocess.run(
                [psql, "-XqAt", "-v", "ON_ERROR_STOP=1", "-f", str(script)],
                capture_output=True, text=True, timeout=60, env=env,
            )
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        rows = [json.loads(line) for line in p.stdout.splitlines() if line.startswith("{")]
        for r in rows:
            self.assertEqual(set(r), {"kind", "source", "target", "name"})
        got = {(r["kind"], r["source"], r["target"], r["name"]) for r in rows}
        self.assertEqual(len(rows), len(got))
        self.assertEqual(
            got,
            {
                ("table", "erpx_probe_parent_part", "erpx_probe_parent_part", "erpx_probe_parent_part"),
                ("table", "erpx_probe_child_part", "erpx_probe_child_part", "erpx_probe_child_part"),
                ("table", "probe_ns.erpx_probe_ns_table", "probe_ns.erpx_probe_ns_table", "probe_ns.erpx_probe_ns_table"),
                ("table", "Erpx_Probe_Quoted", "Erpx_Probe_Quoted", "Erpx_Probe_Quoted"),
                ("table", "erpx_probe_foreign", "erpx_probe_foreign", "erpx_probe_foreign"),
                ("fk", "erpx_probe_child_part", "erpx_probe_parent_part", "erpx_probe_child_part_parent_fk"),
                ("fk", "erpx_probe_child_part", "erpx_probe_parent_part", "erpx_probe_child_part_parent_fk_17"),
                ("view", "erpx_probe_view_part", "erpx_probe_parent_part", "erpx_probe_view_part"),
                ("view", "erpx_probe_view_seq", "erpx_probe_seq", "erpx_probe_view_seq"),
                ("view", "erpx_probe_matview_part", "erpx_probe_parent_part", "erpx_probe_matview_part"),
            },
        )

    def test_producer_env_absent_opt_in(self):
        self.assertIsNone(probe_env({}))
        self.assertIsNone(probe_env({"PATH": "/usr/bin"}))
        self.assertIsNone(probe_env({"PGPASSWORD": "probe-secret"}))

    def test_producer_env_valid_target(self):
        src = {
            "PATH": "/usr/bin",
            "PGHOST": "127.0.0.1",
            "PGPORT": "5432",
            "PGUSER": "erpx_dev",
            "PGDATABASE": "erpx_dev_probe",
            "PGPASSWORD": "probe-secret",
        }
        env = probe_env(src)
        self.assertIsNotNone(env)
        for k in ("PGHOST", "PGPORT", "PGUSER", "PGDATABASE", "PGPASSWORD"):
            self.assertEqual(env[k], src[k])
        self.assertEqual(env["PGHOSTADDR"], "127.0.0.1")
        self.assertTrue(ipaddress.ip_address(env["PGHOSTADDR"]).is_loopback)
        for k in ("PGSERVICE", "PGSERVICEFILE", "PGOPTIONS", "PGLOADBALANCEHOSTS", "PGPASSFILE", "PGSSLMODE", "PGSSLROOTCERT", "PGSSLCERT", "PGSSLKEY", "PGSSLCRL", "PGSSLGSSENCRYPTION", "PGGSSENCRYPTION", "PGREQUIREAUTH", "PGREQUIRESSL", "PGCHANNELBINDING", "PGTARGETSESSIONATTRS", "PGMINPROTOCOLVERSION", "PGMAXPROTOCOLVERSION"):
            self.assertNotIn(k, env)

    def test_producer_absent_opt_in_skips_without_subprocess(self):
        calls = []

        def fake(*a, **k):
            calls.append(a[0] if a else k.get("args"))
            raise AssertionError("producer subprocess reached")

        case_test = CatalogTest("test_catalog_sql_producer_partition_roots_and_exclusions")
        with patch.dict(os.environ, {"PATH": "/usr/bin"}, clear=True), patch.object(shutil, "which", return_value="/fake/psql"), patch.object(subprocess, "run", side_effect=fake):
            with self.assertRaises(unittest.SkipTest):
                case_test.test_catalog_sql_producer_partition_roots_and_exclusions()
        self.assertEqual(calls, [])

    def test_producer_rejects_unsafe_targets_without_subprocess(self):
        good = {
            "PGHOST": "127.0.0.1",
            "PGPORT": "5432",
            "PGUSER": "erpx_dev",
            "PGDATABASE": "erpx_dev_probe",
        }
        cases = []
        for k, v in (
            ("PGHOST", "db.example.com"),
            ("PGHOST", ""),
            ("PGPORT", "abc"),
            ("PGPORT", "0"),
            ("PGPORT", "70000"),
            ("PGUSER", "bad-user"),
            ("PGUSER", ""),
            ("PGDATABASE", "erpx_prod"),
            ("PGDATABASE", "erpx_stage_probe"),
            ("PGDATABASE", "production"),
            ("PGDATABASE", ""),
        ):
            cases.append({**good, k: v})
        for k in ("PGHOST", "PGPORT", "PGUSER", "PGDATABASE"):
            cases.append({kk: vv for kk, vv in good.items() if kk != k})
        for k in ("PGSERVICE", "PGSERVICEFILE", "PGOPTIONS", "PGHOSTADDR", "PGLOADBALANCEHOSTS", "PGPASSFILE", "PGSSLMODE", "PGSSLROOTCERT", "PGSSLCERT", "PGSSLKEY", "PGSSLCRL", "PGSSLGSSENCRYPTION", "PGGSSENCRYPTION", "PGREQUIREAUTH", "PGREQUIRESSL", "PGCHANNELBINDING", "PGTARGETSESSIONATTRS", "PGMINPROTOCOLVERSION", "PGMAXPROTOCOLVERSION"):
            cases.append({**good, k: "probe-redirect"})
        cases.append({**good, "PGSERVICE": ""})
        cases.append({**good, "PGSERVICEFILE": "/dev/null"})
        case_test = CatalogTest("test_catalog_sql_producer_partition_roots_and_exclusions")
        for bad in cases:
            with self.subTest(env=repr(bad)):
                with self.assertRaises(ValueError):
                    probe_env(bad)
                calls = []

                def fake(*a, **k):
                    calls.append(a[0] if a else k.get("args"))
                    raise AssertionError("producer subprocess reached")

                with patch.dict(os.environ, bad, clear=True), patch.object(shutil, "which", return_value="/fake/psql"), patch.object(subprocess, "run", side_effect=fake):
                    with self.assertRaises(AssertionError):
                        case_test.test_catalog_sql_producer_partition_roots_and_exclusions()
                self.assertEqual(calls, [])

    def test_producer_env_pins_actual_loopback(self):
        src = {"PGHOST": "localhost", "PGPORT": "5432", "PGUSER": "erpx_dev", "PGDATABASE": "erpx_dev_probe"}
        remote = [(socket.AF_INET, socket.SOCK_STREAM, 6, "", ("10.0.0.5", 5432))]
        with patch.object(socket, "getaddrinfo", return_value=remote):
            with self.assertRaises(ValueError):
                probe_env(src)
        local = [(socket.AF_INET, socket.SOCK_STREAM, 6, "", ("127.0.0.1", 5432))]
        with patch.object(socket, "getaddrinfo", return_value=local):
            env = probe_env(src)
        self.assertIsNotNone(env)
        self.assertEqual(env["PGHOST"], "localhost")
        self.assertEqual(env["PGHOSTADDR"], "127.0.0.1")
        self.assertTrue(ipaddress.ip_address(env["PGHOSTADDR"]).is_loopback)
        env6 = probe_env({**src, "PGHOST": "::1"})
        self.assertEqual(env6["PGHOSTADDR"], "::1")

    def test_changed_during_validation_matrix(self):
        spec = importlib.util.spec_from_file_location("catalog_gate_matrix", CATALOG)
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
        real = subprocess.run
        with tempfile.TemporaryDirectory() as td:
            root = Path(td) / "repo"
            fdir = root / "scripts/testing/product_schema/files"
            fdir.mkdir(parents=True)
            row = irow("attachments")
            prow = irow("attachments", symbol="PROBE_PLANS_JSON")
            prow["source"] = "modules/files/server/src/adapters/probe_plans.rs"
            inv_rows = [row, prow]
            src_rel = row["source"]
            plan_rel = prow["source"]
            sibling = "modules/files/server/src/adapters/probe-plans.json"
            code = 'pub const PROBE_PLANS_JSON: &str = include_str!("probe-plans.json");\n'
            good_src = 'pub fn load_attachments(){ sqlx::query("SELECT id FROM attachments"); }'
            good_plan = '{"load_attachments": "SELECT id FROM attachments WHERE id = $1"}'
            good_mig = "CREATE TABLE attachments(id text PRIMARY KEY);"

            def reset():
                (fdir / "pilot.json").write_text(json.dumps(inv_rows), encoding="utf-8")
                (root / src_rel).parent.mkdir(parents=True, exist_ok=True)
                (root / src_rel).write_text(good_src, encoding="utf-8")
                (root / plan_rel).parent.mkdir(parents=True, exist_ok=True)
                (root / plan_rel).write_text(code, encoding="utf-8")
                (root / sibling).write_text(good_plan, encoding="utf-8")
                (root / MIG).parent.mkdir(parents=True, exist_ok=True)
                (root / MIG).write_text(good_mig, encoding="utf-8")

            def run(mut):
                reset()
                state = {"validated": False, "psql": 0}
                secret = "probe-secret-marker"

                def wrap(*a, **k):
                    argv = list(a[0]) if a else []
                    joined = " ".join(str(x) for x in argv)
                    is_psql = bool(argv) and "psql" in str(argv[0]).rsplit("/", 1)[-1]
                    if is_psql or "catalog.sql" in joined:
                        state["psql"] += 1
                        if mut == "live_fail" and state["validated"]:
                            return subprocess.CompletedProcess(
                                argv, 2, stdout=b"", stderr="psql: FATAL: authentication failed " + secret + "\n"
                            )
                        row = trow("other_table") if mut == "catalog" and state["validated"] else trow("attachments")
                        return subprocess.CompletedProcess(
                            argv, 0, stdout=(json.dumps(row) + "\n").encode(), stderr=""
                        )
                    p = real(*a, **k)
                    self.assertEqual(p.returncode, 0, p.stdout + (p.stderr or ""))
                    state["validated"] = True
                    if mut == "migration":
                        (root / MIG).write_text("CREATE TABLE other(id text PRIMARY KEY);", encoding="utf-8")
                    elif mut == "source":
                        (root / src_rel).write_text("pub fn changed() {}\n", encoding="utf-8")
                    elif mut == "inventory":
                        (fdir / "pilot.json").write_text(json.dumps(inv_rows) + "\n", encoding="utf-8")
                    elif mut == "include":
                        (root / sibling).write_text('{"load_attachments": "SELECT id FROM other_table WHERE id = $1"}', encoding="utf-8")
                    elif mut == "live_target":
                        os.environ["PGDATABASE"] = "erpx_dev_other"
                    elif mut == "live_role":
                        os.environ["PGUSER"] = "erpx_dev_other"
                    return p

                out = io.StringIO()
                with patch.dict(os.environ, pg_env(), clear=True), patch.object(mod.shutil, "which", return_value="/fake/psql"), patch.object(mod.subprocess, "run", side_effect=wrap) as m, redirect_stdout(out):
                    rc = mod.main(["--root", str(root), "--live", "--cutover"])
                return rc, out.getvalue(), m.call_count, state["psql"], secret

            rc, txt, n, npsql, _secret = run(None)
            self.assertEqual(rc, 0, txt)
            self.assertGreaterEqual(n, 1, txt)
            self.assertEqual(npsql, 2, txt)
            for mut, msg in (
                ("migration", "migration changed during validation"),
                ("source", "source changed during validation"),
                ("catalog", "catalog changed during validation"),
                ("live_target", "catalog changed during validation"),
                ("live_role", "catalog changed during validation"),
                ("inventory", "inventory changed during validation"),
                ("include", "included file changed during validation"),
            ):
                with self.subTest(mut=mut):
                    rc, txt, n, npsql, _secret = run(mut)
                    self.assertGreaterEqual(n, 1, txt)
                    self.assertEqual(npsql, 2, txt)
                    self.assertEqual(rc, 1, txt)
                    self.assertIn(msg, txt)
            rc, txt, n, npsql, secret = run("live_fail")
            self.assertGreaterEqual(n, 1, txt)
            self.assertEqual(npsql, 2, txt)
            self.assertEqual(rc, 1, txt)
            self.assertIn("catalog changed during validation", txt)
            self.assertNotIn(secret, txt)

    def test_checker_changed_during_validation(self):
        real = subprocess.run
        src_dir = Path(__file__).resolve().parent
        chk_names = ("catalog.py", "validate.py", "sql_access.py", "catalog.sql")
        with tempfile.TemporaryDirectory() as td:
            td = Path(td)
            chk = td / "chk"
            chk.mkdir()
            originals = {}
            for nm in chk_names:
                data = (src_dir / nm).read_bytes()
                originals[nm] = data
                (chk / nm).write_bytes(data)
            cspec = importlib.util.spec_from_file_location("catalog_gate_checker_copy", chk / "catalog.py")
            cmod = importlib.util.module_from_spec(cspec)
            cspec.loader.exec_module(cmod)
            root = td / "repo"
            fdir = root / "scripts/testing/product_schema/files"
            fdir.mkdir(parents=True)
            row = irow("attachments")
            src_rel = row["source"]
            cpath = td / "catalog.jsonl"

            def reset():
                for nm, data in originals.items():
                    (chk / nm).write_bytes(data)
                (fdir / "pilot.json").write_text(json.dumps([row]), encoding="utf-8")
                (root / src_rel).parent.mkdir(parents=True, exist_ok=True)
                (root / src_rel).write_text(
                    'pub fn load_attachments(){ sqlx::query("SELECT id FROM attachments"); }',
                    encoding="utf-8",
                )
                (root / MIG).parent.mkdir(parents=True, exist_ok=True)
                (root / MIG).write_text("CREATE TABLE attachments(id text PRIMARY KEY);", encoding="utf-8")
                cpath.write_text(json.dumps(trow("attachments")) + "\n", encoding="utf-8")

            def run(phase, name):
                reset()

                def mutate():
                    tgt = chk / name
                    marker = b"\n-- changed\n" if name.endswith(".sql") else b"\n# changed\n"
                    tgt.write_bytes(tgt.read_bytes() + marker)

                def wrap(*a, **k):
                    argv = list(a[0]) if a else []
                    joined = " ".join(str(x) for x in argv)
                    is_psql = bool(argv) and "psql" in str(argv[0]).rsplit("/", 1)[-1]
                    if is_psql or "catalog.sql" in joined:
                        if phase == "live" and name:
                            mutate()
                        return subprocess.CompletedProcess(
                            argv, 0, stdout=(json.dumps(trow("attachments")) + "\n").encode(), stderr=""
                        )
                    p = real(*a, **k)
                    self.assertEqual(p.returncode, 0, p.stdout + (p.stderr or ""))
                    if phase == "validate" and name:
                        mutate()
                    return p

                out = io.StringIO()
                with patch.dict(os.environ, pg_env(), clear=True), patch.object(cmod.shutil, "which", return_value="/fake/psql"), patch.object(cmod.subprocess, "run", side_effect=wrap) as m, redirect_stdout(out):
                    rc = cmod.main(["--root", str(root), "--live", "--cutover"])
                return rc, out.getvalue(), m.call_count

            rc, txt, n = run(None, None)
            self.assertEqual(rc, 0, txt)
            self.assertGreaterEqual(n, 1, txt)
            for phase in ("live", "validate"):
                for name in chk_names:
                    with self.subTest(phase=phase, name=name):
                        rc, txt, n = run(phase, name)
                        self.assertGreaterEqual(n, 1, txt)
                        self.assertEqual(rc, 1, txt)
                        self.assertIn("checker changed during validation", txt)

    def mock_cutover(self, mut_last=None, val_rc=None, val_out=None, inv=None, cat=None):
        src_dir = Path(__file__).resolve().parent
        chk_names = ("catalog.py", "validate.py", "sql_access.py", "catalog.sql")
        with tempfile.TemporaryDirectory() as td:
            td = Path(td)
            chk = td / "chk"
            chk.mkdir()
            for nm in chk_names:
                (chk / nm).write_bytes((src_dir / nm).read_bytes())
            spec = importlib.util.spec_from_file_location("catalog_gate_mock", chk / "catalog.py")
            mod = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(mod)
            root = td / "repo"
            fdir = root / "scripts/testing/product_schema/files"
            fdir.mkdir(parents=True)
            rows = inv if inv is not None else [irow("attachments")]
            cat_rows = cat if cat is not None else [trow("attachments")]
            if val_out is None:
                val_out = "".join(
                    "blocker: pilot.json[" + str(i) + "]: " + r["source"] + " " + r["symbol"] + " " + r["table"] + " " + r["access"] + " " + r["boundary"] + "\n"
                    for i, r in enumerate(rows)
                    if isinstance(r, dict) and r.get("boundary") in ("external", "unresolved")
                )
                nblk = val_out.count("blocker: ")
                val_out += "scope: pilot files/*.json inventory only; full coverage not claimed\n"
                val_out += "summary: files=1 rows=" + str(len(rows)) + " errors=0 blockers=" + str(nblk) + " mode=cutover\n"
                if val_rc is None:
                    val_rc = 1 if nblk else 0
            elif val_rc is None:
                val_rc = 0
            (fdir / "pilot.json").write_text(json.dumps(rows), encoding="utf-8")
            migs = {}
            for r in rows:
                p = root / r["source"]
                p.parent.mkdir(parents=True, exist_ok=True)
                p.write_text('pub fn load_attachments(){ sqlx::query("SELECT id FROM attachments"); }', encoding="utf-8")
                if r.get("migration"):
                    migs.setdefault(r["migration"], set()).add(r["table"])
            for rel, tbls in migs.items():
                p = root / rel
                p.parent.mkdir(parents=True, exist_ok=True)
                p.write_text("".join(f"CREATE TABLE {t} (id text PRIMARY KEY);\n" for t in sorted(tbls)), encoding="utf-8")
            calls = {"psql": 0, "val": 0}
            good = b"".join((json.dumps(r) + "\n").encode() for r in cat_rows)

            def wrap(*a, **k):
                argv = list(a[0]) if a else list(k.get("args") or [])
                joined = " ".join(str(x) for x in argv)
                if argv and "psql" in str(argv[0]).rsplit("/", 1)[-1]:
                    calls["psql"] += 1
                    if mut_last and calls["psql"] == 2:
                        tgt = chk / mut_last
                        marker = b"\n-- changed\n" if mut_last.endswith(".sql") else b"\n# changed\n"
                        tgt.write_bytes(tgt.read_bytes() + marker)
                    return subprocess.CompletedProcess(argv, 0, stdout=good, stderr=b"")
                if "validate.py" in joined:
                    calls["val"] += 1
                    return subprocess.CompletedProcess(argv, val_rc, stdout=val_out, stderr="")
                raise AssertionError("unexpected subprocess: " + joined)

            out = io.StringIO()
            with patch.dict(os.environ, pg_env(), clear=True), patch.object(mod.shutil, "which", return_value="/fake/psql"), patch.object(mod.subprocess, "run", side_effect=wrap), redirect_stdout(out):
                rc = mod.main(["--root", str(root), "--live", "--cutover"])
            return rc, out.getvalue(), calls

    def test_checker_mutation_during_last_live_query(self):
        rc, txt, calls = self.mock_cutover()
        self.assertEqual(rc, 0, txt)
        self.assertEqual(calls["psql"], 2, txt)
        self.assertEqual(calls["val"], 1, txt)
        for nm in ("catalog.py", "validate.py", "sql_access.py", "catalog.sql"):
            with self.subTest(name=nm):
                rc, txt, calls = self.mock_cutover(mut_last=nm)
                self.assertEqual(calls["psql"], 2, txt)
                self.assertEqual(rc, 1, txt)
                self.assertIn("checker changed during validation", txt)

    def test_blocker_only_validation_no_spurious_error(self):
        ext = irow("attachments", boundary="external")
        rc, txt, calls = self.mock_cutover(inv=[ext], val_rc=1, val_out="blocker: pilot.json[0]: modules/files/server/src/adapters/probe_files.rs load_attachments attachments read external\nscope: pilot files/*.json inventory only; full coverage not claimed\nsummary: files=1 rows=1 errors=0 blockers=1 mode=cutover\n")
        self.assertEqual(calls["val"], 1, txt)
        self.assertEqual(calls["psql"], 2, txt)
        self.assertEqual(rc, 1, txt)
        self.assertIn("blocker:", txt)
        self.assertNotIn("validate.py failed in cutover mode", txt)
        summ = [ln for ln in txt.splitlines() if ln.startswith("summary: catalog=")]
        self.assertEqual(len(summ), 1, txt)
        self.assertIn("errors=0", summ[0])
        self.assertIn("blockers=2", summ[0])
        self.assertEqual(txt.count("blocker: pilot.json[0]: modules/files/server/src/adapters/probe_files.rs load_attachments attachments read external"), 1, txt)

    def test_malformed_nonzero_validation_fails_closed(self):
        secret = "probe-secret-marker"
        for vrc, vout in ((2, "garbage " + secret + "\n"), (1, "")):
            with self.subTest(val_rc=vrc):
                rc, txt, calls = self.mock_cutover(val_rc=vrc, val_out=vout)
                self.assertEqual(calls["val"], 1, txt)
                self.assertEqual(rc, 1, txt)
                self.assertIn("validate.py failed in cutover mode", txt)
                self.assertNotIn(secret, txt)

    def test_ddl_changed_during_validation(self):
        spec = importlib.util.spec_from_file_location("catalog_gate", CATALOG)
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
        real = subprocess.run
        with tempfile.TemporaryDirectory() as td:
            root = Path(td) / "repo"
            fdir = root / "scripts/testing/product_schema/files"
            fdir.mkdir(parents=True)
            row = irow("attachments")
            (fdir / "pilot.json").write_text(json.dumps([row]), encoding="utf-8")
            (root / row["source"]).parent.mkdir(parents=True, exist_ok=True)
            (root / row["source"]).write_text(
                'pub fn load_attachments(){ sqlx::query("SELECT id FROM attachments"); }',
                encoding="utf-8",
            )
            (root / MIG).parent.mkdir(parents=True, exist_ok=True)
            cpath = Path(td) / "catalog.jsonl"
            cpath.write_text(json.dumps(trow("attachments")) + "\n", encoding="utf-8")

            def run(mut):
                (root / MIG).write_text("CREATE TABLE attachments(id text PRIMARY KEY);", encoding="utf-8")

                def wrap(*a, **k):
                    argv = list(a[0]) if a else []
                    joined = " ".join(str(x) for x in argv)
                    is_psql = bool(argv) and "psql" in str(argv[0]).rsplit("/", 1)[-1]
                    if is_psql or "catalog.sql" in joined:
                        return subprocess.CompletedProcess(
                            argv, 0, stdout=(json.dumps(trow("attachments")) + "\n").encode(), stderr=""
                        )
                    p = real(*a, **k)
                    self.assertEqual(p.returncode, 0, p.stdout + (p.stderr or ""))
                    if mut:
                        (root / MIG).write_text("CREATE TABLE other(id text PRIMARY KEY);", encoding="utf-8")
                    return p

                out = io.StringIO()
                with patch.dict(os.environ, pg_env(), clear=True), patch.object(mod.shutil, "which", return_value="/fake/psql"), patch.object(mod.subprocess, "run", side_effect=wrap) as m, redirect_stdout(out):
                    rc = mod.main(["--root", str(root), "--live", "--cutover"])
                return rc, out.getvalue(), m.call_count

            rc, txt, n = run(False)
            self.assertEqual(rc, 0, txt)
            self.assertGreaterEqual(n, 1, txt)
            rc, txt, n = run(True)
            self.assertGreaterEqual(n, 1, txt)
            self.assertEqual(rc, 1, txt)
            self.assertIn("changed", txt)

    def test_offline_cutover_cannot_certify(self):
        p = self.go([trow("attachments")], cutover=True, offline=True)
        self.assertNotEqual(p.returncode, 0, p.stdout + p.stderr)

    def test_live_cutover_mocked_trusted_output(self):
        p = self.go([trow("attachments")], cutover=True)
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn("tables=1", p.stdout)
        self.assertIn("errors=0", p.stdout)
        self.assertGreaterEqual(len(self.live_calls), 1)

    def test_live_child_env_omits_service_redirects(self):
        spec = importlib.util.spec_from_file_location("catalog_gate_child_env", CATALOG)
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
        p = self.go([trow("attachments")], cutover=True)
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertGreaterEqual(len(self.live_envs), 1)
        for env in self.live_envs:
            self.assertNotIn("PGSERVICE", env)
            self.assertNotIn("PGSERVICEFILE", env)
            self.assertEqual(env.get("PGOPTIONS"), "-c default_transaction_read_only=on")
            self.assertEqual(env.get("PGHOSTADDR"), "::1" if env.get("PGHOST") == "::1" else "127.0.0.1")
            self.assertTrue(ipaddress.ip_address(env["PGHOSTADDR"]).is_loopback)
            self.assertIn(env.get("PGHOST"), ("127.0.0.1", "localhost", "::1"))
            self.assertTrue(mod._loopback(env["PGHOST"], int(env["PGPORT"])), env.get("PGHOST"))
            self.assertRegex(env.get("PGDATABASE", ""), r"\Aerpx_dev_[a-z_][a-z0-9_]*\Z")
            self.assertRegex(env.get("PGUSER", ""), r"\A[A-Za-z_][A-Za-z0-9_]*\Z")
        p = self.go([trow("attachments")], cutover=True, live_env={"PGSERVICE": ""})
        self.assertNotEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertEqual(self.live_calls, [])
        for host, addr in (("localhost", "127.0.0.1"), ("::1", "::1")):
            with self.subTest(host=host):
                p = self.go([trow("attachments")], cutover=True, live_env={"PGHOST": host})
                self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
                self.assertGreaterEqual(len(self.live_envs), 1)
                for env in self.live_envs:
                    self.assertEqual(env.get("PGHOST"), host)
                    self.assertEqual(env.get("PGHOSTADDR"), addr)

    def test_live_ignores_ambient_redirect_env(self):
        for k in PG_REDIR:
            with self.subTest(k=k), patch.dict(os.environ, {k: "probe"}):
                p = self.go([trow("attachments")], cutover=True)
                self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
                self.assertGreaterEqual(len(self.live_calls), 1)

    def test_live_rejects_non_development_db_without_connection(self):
        for db in ("erpx_stage_probe", "erpx_probe", "erpx_prod", "production"):
            with self.subTest(db=db):
                p = self.go([trow("attachments")], cutover=True, live_env={"PGDATABASE": db})
                self.assertNotEqual(p.returncode, 0, p.stdout + p.stderr)
                self.assertEqual(self.live_calls, [])

    def test_live_rejects_missing_db_without_connection(self):
        p = self.go([trow("attachments")], cutover=True, live_env={"PGDATABASE": None})
        self.assertNotEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertEqual(self.live_calls, [])

    def test_live_rejects_non_loopback_host_without_connection(self):
        for host in ("db.example.com", "192.0.2.10", "10.0.0.5"):
            with self.subTest(host=host):
                p = self.go([trow("attachments")], cutover=True, live_env={"PGHOST": host})
                self.assertNotEqual(p.returncode, 0, p.stdout + p.stderr)
                self.assertEqual(self.live_calls, [])
        for host in ("localhost", "::1"):
            with self.subTest(host=host):
                p = self.go([trow("attachments")], cutover=True, live_env={"PGHOST": host})
                self.assertEqual(p.returncode, 0, p.stdout + p.stderr)

    def test_live_subprocess_failure_fails_closed_without_leaking_stderr(self):
        secret = "probe-secret-marker"
        p = self.go(
            [trow("attachments")],
            cutover=True,
            live_rc=2,
            live_stderr="psql: FATAL: authentication failed " + secret + "\n",
        )
        self.assertNotEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertNotIn(secret, p.stdout + p.stderr)
        self.assertGreaterEqual(len(self.live_calls), 1)

    def test_live_garbage_output_fails_closed(self):
        p = self.go([trow("attachments")], cutover=True, live_stdout="not json\n")
        self.assertNotEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertGreaterEqual(len(self.live_calls), 1)

    def test_live_missing_psql_fails_closed_without_connection(self):
        p = self.go([trow("attachments")], cutover=True, live_missing_psql=True)
        self.assertNotEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertIn("psql not found", p.stdout + p.stderr)
        self.assertEqual(self.live_calls, [])


if __name__ == "__main__":
    unittest.main()
