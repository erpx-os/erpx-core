import json
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

VALIDATE = Path(__file__).resolve().parent / "validate.py"
SRC = "modules/files/server/src/adapters/attachment.rs"
MIG = "migrations/postgres/holding-write/0001_attachments.sql"
TABLE = "attachments"
CODE = (
    'pub fn load_attachment() { let q = "SELECT id FROM attachments WHERE id = $1"; q }\n'
    'pub fn store_attachment() { let q = "INSERT INTO attachments (id) VALUES ($1)"; q }\n'
)
SQL = f"CREATE TABLE {TABLE} (id text PRIMARY KEY);\n"
PDIR = "modules/files/server/src/adapters"
PSRC = PDIR + "/attachment_plans.rs"
PJSON = PDIR + "/attachments-plans.json"
PCONST = "ATTACHMENT_PLANS_JSON"
PCODE = 'pub const ' + PCONST + ': &str = include_str!("attachments-plans.json");\n'
PSELECT = '{"load_attachment": "SELECT id FROM attachments WHERE id = $1"}'


def row(**kw):
    r = {
        "source": SRC,
        "symbol": "load_attachment",
        "table": TABLE,
        "access": "read",
        "boundary": "files",
        "migration": MIG,
    }
    r.update(kw)
    return r


class ValidateTest(unittest.TestCase):
    def go(self, rows, srcs=None, migs=None, cutover=False, outside=False, inv="normal", extra_inv=(), links=(), outside_files=None, inv_dirs=(), raw_inv=None):
        with tempfile.TemporaryDirectory() as td:
            root = Path(td) / "repo"
            fdir = root / "scripts/testing/product_schema/files"
            fdir.parent.mkdir(parents=True, exist_ok=True)
            if inv == "dir":
                odir = Path(td) / "outside_inv"
                odir.mkdir(parents=True)
                (odir / "pilot.json").write_text(json.dumps(rows), encoding="utf-8")
                fdir.symlink_to(odir, target_is_directory=True)
            elif inv == "missing":
                pass
            elif inv == "empty":
                fdir.mkdir()
            else:
                fdir.mkdir()
                if inv == "file":
                    ofile = Path(td) / "outside.json"
                    ofile.write_text(json.dumps(rows), encoding="utf-8")
                    (fdir / "pilot.json").symlink_to(ofile)
                else:
                    if raw_inv is None:
                        (fdir / "pilot.json").write_text(json.dumps(rows), encoding="utf-8")
                    elif isinstance(raw_inv, bytes):
                        (fdir / "pilot.json").write_bytes(raw_inv)
                    else:
                        (fdir / "pilot.json").write_text(raw_inv, encoding="utf-8")
                    for en, er in extra_inv:
                        (fdir / en).write_text(json.dumps(er), encoding="utf-8")
                    for d in inv_dirs:
                        (fdir / d).mkdir(parents=True, exist_ok=True)
            for rel, txt in (srcs or {}).items():
                p = root / rel
                p.parent.mkdir(parents=True, exist_ok=True)
                p.write_text(txt, encoding="utf-8")
            for rel, txt in (migs or {}).items():
                p = root / rel
                p.parent.mkdir(parents=True, exist_ok=True)
                p.write_text(txt, encoding="utf-8")
            if outside:
                (Path(td) / "outside.rs").write_text(CODE, encoding="utf-8")
                (Path(td) / "outside.sql").write_text(SQL, encoding="utf-8")
            for rel, txt in (outside_files or {}).items():
                (Path(td) / rel).write_text(txt, encoding="utf-8")
            for rel, tgt in links:
                p = root / rel
                p.parent.mkdir(parents=True, exist_ok=True)
                t = Path(tgt)
                p.symlink_to(t if t.is_absolute() else Path(td) / tgt)
            cmd = [sys.executable, str(VALIDATE), "--root", str(root)]
            if cutover:
                cmd.append("--cutover")
            return subprocess.run(cmd, capture_output=True, text=True, timeout=60)

    def ok(self, rows, cutover=False, **kw):
        p = self.go(rows, cutover=cutover, **kw)
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)

    def bad(self, rows, cutover=False, **kw):
        p = self.go(rows, cutover=cutover, **kw)
        self.assertNotEqual(p.returncode, 0, p.stdout + p.stderr)

    def pkw(self, code=PCODE, jsn=PSELECT, jname="attachments-plans.json", mig=SQL):
        srcs = {PSRC: code}
        if jsn is not None:
            srcs[PDIR + "/" + jname] = jsn
        return {"srcs": srcs, "migs": {MIG: mig}}

    def test_valid_owned(self):
        rows = [row(), row(access="write", symbol="store_attachment")]
        kw = {"srcs": {SRC: CODE}, "migs": {MIG: SQL}}
        self.ok(rows, **kw)
        self.ok(rows, cutover=True, **kw)

    def test_duplicate(self):
        self.bad([row(), row()], srcs={SRC: CODE}, migs={MIG: SQL})

    def test_traversal(self):
        self.bad([row(source="../outside.rs")], srcs={}, migs={MIG: SQL}, outside=True)
        self.bad([row(migration="../outside.sql")], srcs={SRC: CODE}, migs={}, outside=True)

    def test_stale_source(self):
        self.bad([row()], srcs={SRC: "pub fn other() {}\n"}, migs={MIG: SQL})
        self.bad([row()], srcs={}, migs={MIG: SQL})

    def test_external_blocks_cutover(self):
        rows = [row(boundary="external")]
        kw = {"srcs": {SRC: CODE}, "migs": {MIG: SQL}}
        self.ok(rows, **kw)
        self.bad(rows, cutover=True, **kw)

    def test_unresolved_blocks_cutover(self):
        rows = [row(boundary="unresolved", migration=None)]
        kw = {"srcs": {SRC: CODE}, "migs": {}}
        self.ok(rows, **kw)
        self.bad(rows, cutover=True, **kw)

    def test_boundary_migration_combinations(self):
        kw = {"srcs": {SRC: CODE}, "migs": {MIG: SQL}}
        self.ok([row(boundary="external", migration=None)], **kw)
        self.bad([row(boundary="external", migration=None)], cutover=True, **kw)
        self.bad([row(migration=None)], **kw)
        self.bad([row(migration=None)], cutover=True, **kw)
        self.bad([row(boundary="unresolved")], **kw)
        self.bad([row(boundary="unresolved")], cutover=True, **kw)
        self.bad([row(boundary="unresolved", migration="migrations/postgres/holding-write/missing.sql")], **kw)
        self.bad([row(boundary="external")], srcs={SRC: CODE}, migs={})
        self.bad([row()], srcs={SRC: CODE}, migs={})
        self.bad([row(migration="")], **kw)
        self.bad([row(boundary="unresolved", migration="")], **kw)
        self.bad([row(migration=1)], **kw)
        for bnd in ("FILES", "public", "other", "", None):
            with self.subTest(boundary=bnd):
                self.bad([row(boundary=bnd)], **kw)
                self.bad([row(boundary=bnd)], cutover=True, **kw)

    def test_inv_dir_link(self):
        kw = {"srcs": {SRC: CODE}, "migs": {MIG: SQL}}
        self.bad([row()], inv="dir", **kw)
        self.bad([row()], inv="dir", cutover=True, **kw)

    def test_inv_file_link(self):
        kw = {"srcs": {SRC: CODE}, "migs": {MIG: SQL}}
        self.bad([row()], inv="file", **kw)
        self.bad([row()], inv="file", cutover=True, **kw)

    def test_empty_inv(self):
        kw = {"srcs": {SRC: CODE}, "migs": {MIG: SQL}}
        self.bad([row()], inv="empty", **kw)
        self.bad([row()], inv="empty", cutover=True, **kw)
        self.bad([row()], inv="missing", **kw)
        self.bad([], **kw)

    def test_create_table_parser(self):
        kw = {"srcs": {SRC: CODE}}
        self.ok([row()], migs={MIG: SQL}, **kw)
        self.ok(
            [row()],
            migs={MIG: f"CREATE TABLE public.{TABLE} (id text PRIMARY KEY);\n"},
            **kw,
        )
        self.ok(
            [row()],
            migs={MIG: f"CREATE TABLE IF NOT EXISTS {TABLE} (id text PRIMARY KEY);\n"},
            **kw,
        )
        self.bad(
            [row()],
            migs={MIG: f"-- CREATE TABLE {TABLE} (id text PRIMARY KEY);\n"},
            **kw,
        )
        self.bad(
            [row()],
            migs={MIG: "CREATE TABLE other_table (id text PRIMARY KEY);\n"},
            **kw,
        )

    def test_create_table_schema_and_quoted(self):
        kw = {"srcs": {SRC: CODE}}
        cap = TABLE.capitalize()
        for ref in (
            f"PUBLIC.{TABLE}",
            TABLE.upper(),
            f'"{TABLE}"',
            f'public."{TABLE}"',
            f'"public".{TABLE}',
            f'"public"."{TABLE}"',
        ):
            with self.subTest(ref=ref):
                self.ok([row()], migs={MIG: f"CREATE TABLE {ref} (id text PRIMARY KEY);\n"}, **kw)
        self.ok(
            [row()],
            cutover=True,
            migs={MIG: f'CREATE TABLE "public"."{TABLE}" (id text PRIMARY KEY);\n'},
            **kw,
        )
        for mig in (
            f"CREATE TABLE other.{TABLE} (id text PRIMARY KEY);\n",
            f'CREATE TABLE "other".{TABLE} (id text PRIMARY KEY);\n',
            f'CREATE TABLE other."{TABLE}" (id text PRIMARY KEY);\n',
            f'CREATE TABLE public."{cap}" (id text PRIMARY KEY);\n',
            f'CREATE TABLE "{cap}" (id text PRIMARY KEY);\n',
            f'CREATE TABLE "{TABLE.upper()}" (id text PRIMARY KEY);\n',
            f'CREATE TABLE "PUBLIC".{TABLE} (id text PRIMARY KEY);\n',
            f"CREATE TABLE catalog.public.{TABLE} (id text PRIMARY KEY);\n",
            f"/* CREATE TABLE public.{TABLE} (id text PRIMARY KEY); */\n",
            f"SELECT 'CREATE TABLE {TABLE} (id text PRIMARY KEY);';\n",
        ):
            with self.subTest(mig=mig):
                self.bad([row()], migs={MIG: mig}, **kw)

    def test_sql_schema_and_quoted(self):
        cap = TABLE.capitalize()
        for ref in (
            TABLE,
            TABLE.upper(),
            f"public.{TABLE}",
            f"PUBLIC.{TABLE.upper()}",
            f'\\"{TABLE}\\"',
            f'public.\\"{TABLE}\\"',
            f'\\"public\\".{TABLE}',
            f'\\"public\\".\\"{TABLE}\\"',
        ):
            with self.subTest(ref=ref):
                src = f'pub fn load_attachment() {{ let q = "SELECT id FROM {ref} WHERE id = $1"; q }}\n'
                self.ok([row()], srcs={SRC: src}, migs={MIG: SQL})
        src = 'pub fn load_attachment() { let q = "SELECT id FROM \\"public\\".\\"attachments\\" WHERE id = $1"; q }\n'
        self.ok([row()], cutover=True, srcs={SRC: src}, migs={MIG: SQL})
        for sql in (
            f"SELECT id FROM other.{TABLE} WHERE id = $1",
            f'SELECT id FROM \\"other\\".{TABLE} WHERE id = $1',
            f'SELECT id FROM other.\\"{TABLE}\\" WHERE id = $1',
            f'SELECT id FROM public.\\"{cap}\\" WHERE id = $1',
            f'SELECT id FROM \\"{cap}\\" WHERE id = $1',
            f'SELECT id FROM \\"{TABLE.upper()}\\" WHERE id = $1',
            f'SELECT id FROM \\"PUBLIC\\".{TABLE} WHERE id = $1',
            f"SELECT id FROM catalog.public.{TABLE} WHERE id = $1",
            "SELECT id FROM other_table /* FROM attachments */ WHERE id = $1",
            "SELECT id FROM other_table WHERE note = 'FROM attachments'",
            "SELECT id FROM other_table -- FROM attachments\\nWHERE id = $1",
        ):
            with self.subTest(sql=sql):
                src = f'pub fn load_attachment() {{ let q = "{sql}"; q }}\n'
                self.bad([row()], srcs={SRC: src}, migs={MIG: SQL})
        src = 'pub fn load_attachment() { // "SELECT id FROM attachments WHERE id = $1"\n q }\n'
        self.bad([row()], srcs={SRC: src}, migs={MIG: SQL})

    def test_sql_write_lock_include_schema(self):
        bad = 'pub fn store_attachment() { let q = "INSERT INTO other.attachments (id) VALUES ($1)"; q }\n'
        self.bad([row(access="write", symbol="store_attachment")], srcs={SRC: bad}, migs={MIG: SQL})
        good = 'pub fn store_attachment() { let q = "INSERT INTO \\"public\\".\\"attachments\\" (id) VALUES ($1)"; q }\n'
        self.ok([row(access="write", symbol="store_attachment")], srcs={SRC: good}, migs={MIG: SQL})
        lock = 'pub fn lock_attachment_ownership_sources() { let q = "LOCK TABLE other.attachments IN SHARE MODE"; q }\n'
        lrow = [row(access="write", symbol="lock_attachment_ownership_sources")]
        self.bad(lrow, srcs={SRC: lock}, migs={MIG: SQL})
        rows = [row(source=PSRC, symbol=PCONST)]
        bad_jsn = '{"load_attachment": "SELECT id FROM \\"PUBLIC\\".attachments WHERE id = $1"}'
        self.bad(rows, **self.pkw(jsn=bad_jsn))
        good_jsn = '{"load_attachment": "SELECT id FROM \\"public\\".\\"attachments\\" WHERE id = $1"}'
        self.ok(rows, cutover=True, **self.pkw(jsn=good_jsn))

    def test_sql_mutation_quoted_foreign_schema(self):
        refs = (
            '\\"other\\".attachments',
            'other.\\"attachments\\"',
            '\\"other\\".\\"attachments\\"',
            '\\"PUBLIC\\".attachments',
            '\\"catalog\\".\\"public\\".\\"attachments\\"',
        )
        verbs = (
            ("store_attachment", "INSERT INTO {} (id) VALUES ($1)"),
            ("store_attachment", "UPDATE {} SET id = $2 WHERE id = $1"),
            ("store_attachment", "DELETE FROM {} WHERE id = $1"),
            ("lock_attachment_ownership_sources", "LOCK TABLE {} IN SHARE MODE"),
        )
        for sym, tmpl in verbs:
            for ref in refs:
                with self.subTest(sym=sym, ref=ref):
                    src = f'pub fn {sym}() {{ let q = "{tmpl.format(ref)}"; q }}\n'
                    r = [row(access="write", symbol=sym)]
                    self.bad(r, srcs={SRC: src}, migs={MIG: SQL})
                    self.bad(r, cutover=True, srcs={SRC: src}, migs={MIG: SQL})
        for sym, sql in (
            ("store_attachment", 'UPDATE \\"public\\".\\"attachments\\" SET id = $2 WHERE id = $1'),
            ("store_attachment", 'DELETE FROM \\"public\\".attachments WHERE id = $1'),
            ("lock_attachment_ownership_sources", 'LOCK TABLE \\"public\\".\\"attachments\\" IN SHARE MODE'),
        ):
            with self.subTest(sym=sym, sql=sql):
                src = f'pub fn {sym}() {{ let q = "{sql}"; q }}\n'
                r = [row(access="write", symbol=sym)]
                self.ok(r, srcs={SRC: src}, migs={MIG: SQL})
                self.ok(r, cutover=True, srcs={SRC: src}, migs={MIG: SQL})
        w = [row(source=PSRC, symbol=PCONST, access="write")]
        bad_jsn = '{"store_attachment": "INSERT INTO \\"other\\".\\"attachments\\" (id) VALUES ($1)"}'
        self.bad(w, **self.pkw(jsn=bad_jsn))
        self.bad(w, cutover=True, **self.pkw(jsn=bad_jsn))
        good_jsn = '{"store_attachment": "UPDATE \\"public\\".\\"attachments\\" SET id = $2 WHERE id = $1"}'
        self.ok(w, **self.pkw(jsn=good_jsn))
        self.ok(w, cutover=True, **self.pkw(jsn=good_jsn))

    def test_sql_mutation_other_verbs_quoted_schema(self):
        foreign = ('\\"other\\".\\"attachments\\"', '\\"PUBLIC\\".attachments')
        verbs = (
            ("store_attachment", "COPY {} FROM STDIN"),
            ("store_attachment", "MERGE INTO {} USING other_table AS o ON o.id = $1 WHEN MATCHED THEN DO NOTHING"),
            ("store_attachment", "TRUNCATE TABLE {}"),
            ("store_attachment", "DELETE FROM {} USING other_table AS o WHERE o.id = $1"),
            ("store_attachment", "INSERT INTO {} (id) SELECT id FROM attachments WHERE id = $1"),
            ("store_attachment", "WITH x AS (INSERT INTO {} (id) VALUES ($1) RETURNING id) SELECT id FROM x"),
        )
        for sym, tmpl in verbs:
            for ref in foreign:
                with self.subTest(sym=sym, ref=ref, tmpl=tmpl):
                    src = f'pub fn {sym}() {{ let q = "{tmpl.format(ref)}"; q }}\n'
                    r = [row(access="write", symbol=sym)]
                    self.bad(r, srcs={SRC: src}, migs={MIG: SQL})
                    self.bad(r, cutover=True, srcs={SRC: src}, migs={MIG: SQL})
            with self.subTest(sym=sym, tmpl=tmpl):
                ref = '\\"public\\".\\"attachments\\"'
                src = f'pub fn {sym}() {{ let q = "{tmpl.format(ref)}"; q }}\n'
                r = [row(access="write", symbol=sym)]
                self.ok(r, srcs={SRC: src}, migs={MIG: SQL})
                self.ok(r, cutover=True, srcs={SRC: src}, migs={MIG: SQL})
        for mig in (
            f"CREATE VIEW {TABLE} AS SELECT id FROM {TABLE};\n",
            f'CREATE VIEW "other".{TABLE} AS SELECT id FROM {TABLE};\n',
            f'CREATE VIEW public."{TABLE}" AS SELECT id FROM {TABLE};\n',
        ):
            with self.subTest(mig=mig):
                self.bad([row()], srcs={SRC: CODE}, migs={MIG: mig})
                self.bad([row()], cutover=True, srcs={SRC: CODE}, migs={MIG: mig})

    def test_wrong_sql_table(self):
        src = 'pub fn load_attachment() { let q = "SELECT id FROM other_table WHERE id = $1"; q }\n'
        kw = {"srcs": {SRC: src}, "migs": {MIG: SQL}}
        self.bad([row()], **kw)
        self.bad([row()], cutover=True, **kw)

    def test_unrelated_symbol(self):
        src = CODE + "pub fn unrelated_fn() { let x = 1; x }\n"
        kw = {"srcs": {SRC: src}, "migs": {MIG: SQL}}
        self.bad([row(symbol="unrelated_fn")], **kw)
        self.bad([row(symbol="unrelated_fn")], cutover=True, **kw)

    def test_for_update_not_write(self):
        src = (
            'pub fn lock_attachment() { let q = "SELECT id FROM attachments WHERE id = $1 FOR UPDATE"; q }\n'
        )
        kw = {"srcs": {SRC: src}, "migs": {MIG: SQL}}
        self.bad([row(symbol="lock_attachment", access="write")], **kw)
        self.bad([row(symbol="lock_attachment", access="write")], cutover=True, **kw)
        self.ok([row(symbol="lock_attachment")], **kw)
        self.ok([row(symbol="lock_attachment")], cutover=True, **kw)

    def test_sql_const_reference(self):
        src = (
            'const LOAD_SQL: &str = "SELECT id FROM attachments WHERE id = $1";\n'
            "pub fn load_attachment() { LOAD_SQL }\n"
        )
        kw = {"srcs": {SRC: src}, "migs": {MIG: SQL}}
        self.ok([row()], **kw)
        self.ok([row()], cutover=True, **kw)
        self.ok([row(symbol="LOAD_SQL")], **kw)
        self.ok([row(symbol="LOAD_SQL")], cutover=True, **kw)

    def test_task_state_sql_retained_fallback(self):
        src = "modules/files/server/src/adapters/native_r3_uploads.rs"
        code = 'pub const TASK_STATE_SQL: &str = "SELECT state FROM staff_tasks WHERE id=$1 AND company_id=$2";\n'
        mig = "migrations/postgres/holding-write/0001_baseline.sql"
        rows = [row(source=src, symbol="TASK_STATE_SQL", table="staff_tasks", boundary="external", migration=mig)]
        kw = {"srcs": {src: code}, "migs": {mig: "CREATE TABLE staff_tasks (id text PRIMARY KEY);\n"}}
        self.ok(rows, **kw)
        self.bad(rows, cutover=True, **kw)
        self.bad(rows, srcs={src: "pub fn other() {}\n"}, migs={mig: "CREATE TABLE staff_tasks (id text PRIMARY KEY);\n"})
        root = Path(__file__).resolve().parents[3]
        rp = root / src
        pat = r'pub\s+const\s+TASK_STATE_SQL\s*:\s*&str\s*=\s*"[^"]*FROM staff_tasks'
        if rp.is_file() and re.search(pat, rp.read_text(encoding="utf-8")):
            found = []
            for p in sorted((root / "scripts/testing/product_schema/files").glob("*.json")):
                found += json.loads(p.read_text(encoding="utf-8"))
            self.assertIn(rows[0], found)

    def test_mixed_empty_inv(self):
        kw = {"srcs": {SRC: CODE}, "migs": {MIG: SQL}}
        self.ok([row()], extra_inv=[("extra.json", [row(access="write", symbol="store_attachment")])], **kw)
        self.bad([row()], extra_inv=[("empty.json", [])], **kw)
        self.bad([row()], cutover=True, extra_inv=[("empty.json", [])], **kw)

    def test_lock_table_write(self):
        src = 'pub fn lock_attachment_ownership_sources() { let q = "LOCK TABLE attachments IN SHARE MODE"; q }\n'
        kw = {"srcs": {SRC: src}, "migs": {MIG: SQL}}
        rows = [row(access="write", symbol="lock_attachment_ownership_sources")]
        self.ok(rows, **kw)
        self.ok(rows, cutover=True, **kw)
        src = 'pub fn lock_attachment_ownership_sources() { let q = "LOCK TABLE public.attachments, public.attachment_sets IN SHARE MODE NOWAIT"; q }\n'
        mig = SQL + "CREATE TABLE attachment_sets (id text PRIMARY KEY);\n"
        kw = {"srcs": {SRC: src}, "migs": {MIG: mig}}
        rows = rows + [row(access="write", symbol="lock_attachment_ownership_sources", table="attachment_sets")]
        self.ok(rows, **kw)
        self.ok(rows, cutover=True, **kw)

    def test_cte_union_lateral(self):
        src = (
            'const SOURCE: &str = r#"WITH root AS (SELECT l.attachment_id FROM attachment_links l WHERE l.id=$1), att AS (SELECT a.id FROM root r JOIN attachments a ON a.id=r.attachment_id) SELECT a.id FROM att a CROSS JOIN LATERAL (VALUES (\'source-attachment\', a.id)) v(path,kind) UNION ALL SELECT r.attachment_id FROM root r"#;\n'
            "pub fn load_attachment() { SOURCE }\n"
        )
        kw = {"srcs": {SRC: src}, "migs": {MIG: SQL}}
        self.ok([row(symbol="SOURCE")], **kw)
        self.ok([row(symbol="SOURCE")], cutover=True, **kw)
        self.ok([row()], **kw)
        self.ok([row()], cutover=True, **kw)

    def test_cte_sql_fragments(self):
        src = (
            "struct A;\nstruct B;\n"
            'impl A { pub fn cte_sql(&self) -> &\'static str { r#"file_a AS (SELECT a.id FROM attachments a)"# } }\n'
            'impl B { pub fn cte_sql(&self) -> &\'static str { r#"file_b AS (SELECT b.id FROM attachments b)"# } }\n'
        )
        kw = {"srcs": {SRC: src}, "migs": {MIG: SQL}}
        self.ok([row(symbol="cte_sql")], **kw)
        self.ok([row(symbol="cte_sql")], cutover=True, **kw)

    def test_temp_table_format(self):
        src = (
            'const SOURCE: &str = "SELECT id FROM attachments WHERE id=$1";\n'
            "pub fn inspect_attachment() {\n"
            '    let exists = "SELECT EXISTS(SELECT 1 FROM attachments WHERE id=$1)";\n'
            '    let table = "erpx_tmp";\n'
            '    let sql = format!("CREATE TEMP TABLE {table} ON COMMIT DROP AS {SOURCE}");\n'
            "    (exists, sql)\n"
            "}\n"
        )
        kw = {"srcs": {SRC: src}, "migs": {MIG: SQL}}
        self.ok([row(symbol="inspect_attachment")], **kw)
        self.ok([row(symbol="inspect_attachment")], cutover=True, **kw)

    def test_statement_helper(self):
        src = (
            'fn statement(kind: &str) -> &\'static str { match kind { "load" => "SELECT id FROM attachments WHERE id=$1", _ => "" } }\n'
            'pub fn load_attachment() { sqlx::query(statement("load")) }\n'
        )
        kw = {"srcs": {SRC: src}, "migs": {MIG: SQL}}
        self.ok([row()], **kw)
        self.ok([row()], cutover=True, **kw)

    def test_concat_subquery(self):
        src = (
            "const SQL_PORTAL: &str = concat!(\n"
            '    "SELECT b.id FROM attachments b\\n",\n'
            '    " JOIN (",\n'
            '    "SELECT \\"id\\" FROM attachments",\n'
            '    ") o ON o.id=b.id WHERE b.id=$1\\n",\n'
            ");\n"
            "pub fn load_attachment() { SQL_PORTAL }\n"
        )
        kw = {"srcs": {SRC: src}, "migs": {MIG: SQL}}
        self.ok([row(symbol="SQL_PORTAL")], **kw)
        self.ok([row(symbol="SQL_PORTAL")], cutover=True, **kw)
        self.ok([row()], **kw)

    def test_include_str_select_read(self):
        rows = [row(source=PSRC, symbol=PCONST)]
        self.ok(rows, **self.pkw())
        self.ok(rows, cutover=True, **self.pkw())

    def test_include_str_lock_read(self):
        jsn = '{"lock_attachments": "LOCK TABLE attachments,attachment_sets IN SHARE MODE"}'
        mig = SQL + "CREATE TABLE attachment_sets (id text PRIMARY KEY);\n"
        rows = [
            row(source=PSRC, symbol=PCONST),
            row(source=PSRC, symbol=PCONST, table="attachment_sets"),
        ]
        self.ok(rows, **self.pkw(jsn=jsn, mig=mig))
        self.ok(rows, cutover=True, **self.pkw(jsn=jsn, mig=mig))
        share = '{"share_attachment": "SELECT id FROM attachments WHERE id = $1 FOR SHARE"}'
        self.ok([row(source=PSRC, symbol=PCONST)], **self.pkw(jsn=share))

    def test_include_str_write_requires_mutation(self):
        w = [row(source=PSRC, symbol=PCONST, access="write")]
        self.bad(w, **self.pkw())
        self.bad(w, cutover=True, **self.pkw())
        share = '{"share_attachment": "SELECT id FROM attachments WHERE id = $1 FOR SHARE"}'
        self.bad(w, **self.pkw(jsn=share))
        ins = '{"store_attachment": "INSERT INTO attachments (id) VALUES ($1)"}'
        self.ok(w, **self.pkw(jsn=ins))
        self.ok(w, cutover=True, **self.pkw(jsn=ins))
        self.bad([row(source=PSRC, symbol=PCONST)], **self.pkw(jsn=ins))

    def test_include_str_wrong_and_unrelated(self):
        rows = [row(source=PSRC, symbol=PCONST)]
        wrong = '{"load_attachment": "SELECT id FROM other_table WHERE id = $1"}'
        self.bad(rows, **self.pkw(jsn=wrong))
        self.bad(rows, cutover=True, **self.pkw(jsn=wrong))
        code = f'pub const {PCONST}: &str = include_str!("unrelated-plans.json");\n'
        kw = self.pkw(code=code, jsn='{"note": "Attachment plans"}', jname="unrelated-plans.json")
        kw["srcs"][PJSON] = PSELECT
        self.bad(rows, **kw)
        self.bad(rows, **self.pkw(jsn='["SELECT id FROM attachments WHERE id = $1"]'))
        nested = '{"load_attachment": {"sql": "SELECT id FROM attachments WHERE id = $1"}}'
        self.bad(rows, **self.pkw(jsn=nested))

    def test_include_str_duplicate_keys(self):
        rows = [row(source=PSRC, symbol=PCONST)]
        dup = (
            '{"load_attachment": "SELECT id FROM other_table WHERE id = $1", '
            '"load_attachment": "SELECT id FROM attachments WHERE id = $1"}'
        )
        self.bad(rows, **self.pkw(jsn=dup))
        self.bad(rows, cutover=True, **self.pkw(jsn=dup))

    def test_include_str_missing_evidence(self):
        rows = [row(source=PSRC, symbol=PCONST)]
        self.bad(rows, **self.pkw(jsn=None))
        self.bad(rows, cutover=True, **self.pkw(jsn=None))
        self.bad(rows, **self.pkw(jsn="{}"))
        self.bad(rows, **self.pkw(jsn='{"load_attachment": 1}'))

    def test_include_str_path_escape(self):
        rows = [row(source=PSRC, symbol=PCONST)]
        code = 'pub const ' + PCONST + ': &str = include_str!("' + "../" * 6 + 'outside.json");\n'
        kw = self.pkw(code=code, jsn=None)
        kw["outside_files"] = {"outside.json": PSELECT}
        self.bad(rows, **kw)
        self.bad(rows, cutover=True, **kw)

    def test_include_str_symlink(self):
        rows = [row(source=PSRC, symbol=PCONST)]
        kw = self.pkw(jsn=None)
        kw["outside_files"] = {"outside.json": PSELECT}
        kw["links"] = [(PJSON, "outside.json")]
        self.bad(rows, **kw)
        self.bad(rows, cutover=True, **kw)

    def test_include_str_comment_only(self):
        rows = [row(source=PSRC, symbol=PCONST)]
        line = f'// pub const {PCONST}: &str = include_str!("attachments-plans.json");\n'
        block = f'/* pub const {PCONST}: &str = include_str!("attachments-plans.json"); */\n'
        self.bad(rows, **self.pkw(code=line))
        self.bad(rows, cutover=True, **self.pkw(code=line))
        self.bad(rows, **self.pkw(code=block))

    def test_qualified_require_current_disambiguates_impls(self):
        src = (
            "struct RetainedAttachment;\n"
            "struct RetainedSet;\n"
            "impl RetainedAttachment {\n"
            '    pub async fn require_current(&self) { let q = "SELECT id FROM attachments WHERE id = $1"; q }\n'
            "}\n"
            "impl RetainedSet {\n"
            '    pub async fn require_current(&self) { let q = "SELECT id FROM attachment_sets WHERE id = $1"; q }\n'
            "}\n"
        )
        mig = SQL + "CREATE TABLE attachment_sets (id text PRIMARY KEY);\n"
        kw = {"srcs": {SRC: src}, "migs": {MIG: mig}}
        rows = [
            row(symbol="RetainedAttachment::require_current"),
            row(symbol="RetainedSet::require_current", table="attachment_sets"),
        ]
        self.ok(rows, **kw)
        self.ok(rows, cutover=True, **kw)
        self.bad([row(symbol="RetainedAttachment::require_current", table="attachment_sets")], **kw)
        self.bad([row(symbol="RetainedAttachment::require_current", table="attachment_sets")], cutover=True, **kw)
        self.bad([row(symbol="RetainedSet::require_current")], **kw)
        self.bad([row(symbol="RetainedSet::require_current")], cutover=True, **kw)

    def test_qualified_execute_skips_trait_impl(self):
        src = (
            "trait AttachmentPort { fn execute(&self); }\n"
            "struct PostgresAttachmentPort;\n"
            "impl PostgresAttachmentPort {\n"
            '    pub fn execute() { let q = "SELECT id FROM attachments WHERE id = $1"; q }\n'
            "}\n"
            "impl AttachmentPort for PostgresAttachmentPort {\n"
            '    fn execute(&self) { let q = "INSERT INTO attachment_sets (id) VALUES ($1)"; q }\n'
            "}\n"
        )
        mig = SQL + "CREATE TABLE attachment_sets (id text PRIMARY KEY);\n"
        kw = {"srcs": {SRC: src}, "migs": {MIG: mig}}
        rows = [row(symbol="PostgresAttachmentPort::execute")]
        self.ok(rows, **kw)
        self.ok(rows, cutover=True, **kw)
        bad = [row(symbol="PostgresAttachmentPort::execute", table="attachment_sets", access="write")]
        self.bad(bad, **kw)
        self.bad(bad, cutover=True, **kw)
        bad = [row(symbol="PostgresAttachmentPort::execute", table="attachment_sets")]
        self.bad(bad, **kw)
        self.bad(bad, cutover=True, **kw)

    def test_qualified_symbol_unknown_malformed_wrong_table(self):
        src = (
            "struct OnlyAttachment;\n"
            "impl OnlyAttachment {\n"
            '    pub async fn require_current(&self) { let q = "SELECT id FROM attachments WHERE id = $1"; q }\n'
            "}\n"
        )
        mig = SQL + "CREATE TABLE attachment_sets (id text PRIMARY KEY);\n"
        kw = {"srcs": {SRC: src}, "migs": {MIG: mig}}
        rows = [row(symbol="OnlyAttachment::require_current")]
        self.ok(rows, **kw)
        self.ok(rows, cutover=True, **kw)
        self.bad([row(symbol="OnlyAttachment::require_current", table="attachment_sets")], **kw)
        self.bad([row(symbol="OnlyAttachment::require_current", table="attachment_sets")], cutover=True, **kw)
        for sym in (
            "MissingAttachment::require_current",
            "OnlyAttachment::missing",
            "OnlyAttachment::require_current::extra",
            "OnlyAttachment:::require_current",
            "OnlyAttachment::",
            "::require_current",
            "OnlyAttachment:require_current",
        ):
            with self.subTest(symbol=sym):
                self.bad([row(symbol=sym)], **kw)
                self.bad([row(symbol=sym)], cutover=True, **kw)

    def test_preceding_dynamic_sql_keeps_literal_evidence(self):
        actor_src = (
            'fn renumber(sql: &str) -> String { let mut out = String::new(); out.push_str(sql); out }\n'
            "pub fn current_actor() {\n"
            "    for statement in statements { let q = sqlx::query(sqlx::AssertSqlSafe(renumber(&statement.sql))); }\n"
            '    let cleared = sqlx::query("DELETE FROM command_assertions WHERE command_id=$1");\n'
            "    cleared\n"
            "}\n"
            'pub fn unrelated_fn() { let q = "DELETE FROM command_assertions WHERE command_id=$1"; q }\n'
        )
        actor_mig = "CREATE TABLE command_assertions (id text PRIMARY KEY);\n"
        actor_rows = [row(symbol="current_actor", table="command_assertions", access="write")]
        kw = {"srcs": {SRC: actor_src}, "migs": {MIG: actor_mig}}
        self.ok(actor_rows, **kw)
        self.ok(actor_rows, cutover=True, **kw)
        actor_deny_src = (
            'fn renumber(sql: &str) -> String { let mut out = String::new(); out.push_str(sql); out }\n'
            "pub fn current_actor() {\n"
            "    for statement in statements { let q = sqlx::query(sqlx::AssertSqlSafe(renumber(&statement.sql))); }\n"
            "    checked\n"
            "}\n"
            'pub fn unrelated_fn() { let q = "DELETE FROM command_assertions WHERE command_id=$1"; q }\n'
        )
        kw = {"srcs": {SRC: actor_deny_src}, "migs": {MIG: actor_mig}}
        self.bad(actor_rows, **kw)
        self.bad(actor_rows, cutover=True, **kw)
        bind_src = (
            'fn owner_sql(kind: &str) -> &str { lookup(kind).unwrap_or("") }\n'
            "pub fn bind() {\n"
            '    for link in links { let updated = sqlx::query(AssertSqlSafe(owner_sql("SR_058"))); }\n'
            '    sqlx::query("INSERT INTO attachment_events (id) VALUES ($1) ON CONFLICT (id) DO NOTHING");\n'
            '    let bound = sqlx::query_scalar("SELECT count(*) FROM attachment_sets WHERE id=$1");\n'
            "    bound\n"
            "}\n"
            'pub fn unrelated_fn() { let q = "INSERT INTO attachment_events (id) VALUES ($1)"; q }\n'
        )
        bind_mig = (
            "CREATE TABLE attachment_events (id text PRIMARY KEY);\n"
            "CREATE TABLE attachment_sets (id text PRIMARY KEY);\n"
        )
        bind_rows = [
            row(symbol="bind", table="attachment_events", access="write"),
            row(symbol="bind", table="attachment_sets"),
        ]
        kw = {"srcs": {SRC: bind_src}, "migs": {MIG: bind_mig}}
        self.ok(bind_rows, **kw)
        self.ok(bind_rows, cutover=True, **kw)
        bind_deny_src = (
            'fn owner_sql(kind: &str) -> &str { lookup(kind).unwrap_or("") }\n'
            "pub fn bind() {\n"
            '    for link in links { let updated = sqlx::query(AssertSqlSafe(owner_sql("SR_058"))); }\n'
            "    bound\n"
            "}\n"
            'pub fn unrelated_fn() { let a = "INSERT INTO attachment_events (id) VALUES ($1)"; let b = "SELECT count(*) FROM attachment_sets WHERE id=$1"; (a, b) }\n'
        )
        kw = {"srcs": {SRC: bind_deny_src}, "migs": {MIG: bind_mig}}
        self.bad(bind_rows, **kw)
        self.bad(bind_rows, cutover=True, **kw)

    def test_fake_symbol_in_string_literal(self):
        fake_fn = 'const EXAMPLE: &str = "fn load_attachment() { let q = \\"SELECT id FROM attachments WHERE id = $1\\"; }";\n'
        kw = {"srcs": {SRC: fake_fn}, "migs": {MIG: SQL}}
        self.bad([row()], **kw)
        self.bad([row()], cutover=True, **kw)
        fake_raw = 'const EXAMPLE: &str = r#"fn load_attachment() { let q = "SELECT id FROM attachments WHERE id = $1"; }"#;\n'
        self.bad([row()], srcs={SRC: fake_raw}, migs={MIG: SQL})
        in_fn = 'pub fn other() { let s = "fn load_attachment() { let q = \\"SELECT id FROM attachments WHERE id = $1\\"; }"; s }\n'
        self.bad([row()], srcs={SRC: in_fn}, migs={MIG: SQL})
        fake_const = 'const TEXT: &str = "const LOAD_SQL: &str = \\"SELECT id FROM attachments WHERE id = $1\\";";\n'
        self.bad([row(symbol="LOAD_SQL")], srcs={SRC: fake_const}, migs={MIG: SQL})
        self.bad([row(symbol="LOAD_SQL")], cutover=True, srcs={SRC: fake_const}, migs={MIG: SQL})
        self.ok([row()], srcs={SRC: CODE}, migs={MIG: SQL})
        self.ok([row()], srcs={SRC: fake_fn + CODE}, migs={MIG: SQL})
        real_const = 'const LOAD_SQL: &str = "SELECT id FROM attachments WHERE id = $1";\n'
        self.ok([row(symbol="LOAD_SQL")], srcs={SRC: real_const}, migs={MIG: SQL})

    def test_malformed_inv_entries(self):
        kw = {"srcs": {SRC: CODE}, "migs": {MIG: SQL}}
        self.ok([row()], **kw)
        dangling = [("scripts/testing/product_schema/files/dangling.json", "missing.json")]
        self.bad([row()], links=dangling, **kw)
        self.bad([row()], cutover=True, links=dangling, **kw)
        self.bad([row()], inv_dirs=["broken.json"], **kw)
        self.bad([row()], cutover=True, inv_dirs=["broken.json"], **kw)
        inv_kw = {
            "srcs": {SRC: CODE, "real_pilot.json": json.dumps([row()])},
            "migs": {MIG: SQL},
            "inv": "missing",
            "links": [("scripts/testing/product_schema/files/pilot.json", "repo/real_pilot.json")],
        }
        self.bad([row()], **inv_kw)
        self.bad([row()], cutover=True, **inv_kw)

    def test_malformed_inventory_content(self):
        kw = {"srcs": {SRC: CODE}, "migs": {MIG: SQL}}
        self.ok([row()], **kw)
        for raw in (
            '{"source": "x"}',
            '"hello"',
            "[1]",
            '[{"source": "a"}]',
            '[{"source": "a", "source": "b"}]',
            "{not json",
            b"\xff\xfe[]",
        ):
            with self.subTest(raw=raw):
                self.bad([row()], raw_inv=raw, **kw)
                self.bad([row()], raw_inv=raw, cutover=True, **kw)
        for r in (
            row(table=1),
            row(source=None),
            row(symbol=""),
            row(table="Attachments"),
            row(table="1bad"),
            row(symbol="load-attachment"),
            row(access="append"),
            row(access="WRITE"),
        ):
            with self.subTest(r=r):
                self.bad([r], **kw)
                self.bad([r], cutover=True, **kw)
        extra = dict(row())
        extra["extra"] = 1
        self.bad([extra], **kw)
        self.bad([extra], cutover=True, **kw)

    def test_inside_root_symlinked_evidence(self):
        self.ok([row()], srcs={SRC: CODE}, migs={MIG: SQL})
        real_src = "modules/files/server/src/adapters/real_attachment.rs"
        src_kw = {"srcs": {real_src: CODE}, "migs": {MIG: SQL}, "links": [(SRC, "repo/" + real_src)]}
        self.bad([row()], **src_kw)
        self.bad([row()], cutover=True, **src_kw)
        real_mig = "migrations/postgres/holding-write/real_attachments.sql"
        mig_kw = {"srcs": {SRC: CODE}, "migs": {real_mig: SQL}, "links": [(MIG, "repo/" + real_mig)]}
        self.bad([row()], **mig_kw)
        self.bad([row()], cutover=True, **mig_kw)

    def test_sql_scope_and_effect_regressions(self):
        mig = {MIG: SQL}
        imp = (
            "use other::T;\n"
            "pub fn load_attachment() {\n"
            '    { const T: &str = "public.attachments"; let _ = T; }\n'
            '    let q = format!("SELECT id FROM {}", T); q\n'
            "}\n"
        )
        self.bad([row()], srcs={SRC: imp}, migs=mig)
        self.bad([row()], cutover=True, srcs={SRC: imp}, migs=mig)
        amb = (
            'const T: &str = "public.attachments";\n'
            "pub fn load_attachment() {\n"
            '    { const T: &str = "other.attachments"; let _ = T; }\n'
            '    let q = format!("SELECT id FROM {}", T); q\n'
            "}\n"
        )
        self.ok([row()], srcs={SRC: amb}, migs=mig)
        self.ok([row()], cutover=True, srcs={SRC: amb}, migs=mig)
        rev = (
            'const T: &str = "other.attachments";\n'
            "pub fn load_attachment() {\n"
            '    { const T: &str = "public.attachments"; let _ = T; }\n'
            '    let q = format!("SELECT id FROM {}", T); q\n'
            "}\n"
        )
        self.bad([row()], srcs={SRC: rev}, migs=mig)
        self.bad([row()], cutover=True, srcs={SRC: rev}, migs=mig)
        glob = (
            'const T: &str = "public.attachments";\n'
            'pub fn load_attachment() { let q = format!("SELECT id FROM {}", T); q }\n'
        )
        self.ok([row()], srcs={SRC: glob}, migs=mig)
        self.ok([row()], cutover=True, srcs={SRC: glob}, migs=mig)
        wrow = [row(access="write", symbol="store_attachment")]
        pgtemp = 'pub fn store_attachment() { let q = "CREATE TABLE pg_temp.attachments (id text); INSERT INTO attachments VALUES ($1)"; q }\n'
        self.bad(wrow, srcs={SRC: pgtemp}, migs=mig)
        self.bad(wrow, cutover=True, srcs={SRC: pgtemp}, migs=mig)
        tempkw = 'pub fn store_attachment() { let q = "CREATE TEMP TABLE attachments (id text); INSERT INTO attachments VALUES ($1)"; q }\n'
        self.bad(wrow, srcs={SRC: tempkw}, migs=mig)
        realw = 'pub fn store_attachment() { let q = "INSERT INTO attachments (id) VALUES ($1)"; q }\n'
        self.ok(wrow, srcs={SRC: realw}, migs=mig)
        self.ok(wrow, cutover=True, srcs={SRC: realw}, migs=mig)
        qset = 'pub fn load_attachment() { let q = "SET \\"search_path\\" TO other; SELECT id FROM attachments WHERE id = $1"; q }\n'
        self.bad([row()], srcs={SRC: qset}, migs=mig)
        self.bad([row()], cutover=True, srcs={SRC: qset}, migs=mig)
        uset = 'pub fn load_attachment() { let q = "SET search_path TO other; SELECT id FROM attachments WHERE id = $1"; q }\n'
        self.bad([row()], srcs={SRC: uset}, migs=mig)
        pset = 'pub fn load_attachment() { let q = "SET search_path TO public; SELECT id FROM attachments WHERE id = $1"; q }\n'
        self.ok([row()], srcs={SRC: pset}, migs=mig)
        qpub = 'pub fn load_attachment() { let q = "SET \\"search_path\\" TO public; SELECT id FROM attachments WHERE id = $1"; q }\n'
        self.ok([row()], srcs={SRC: qpub}, migs=mig)
        tsel = 'pub fn load_attachment() { let q = "CREATE TEMP TABLE tmp_evidence AS SELECT id FROM public.attachments WHERE id = $1"; q }\n'
        self.ok([row()], srcs={SRC: tsel}, migs=mig)
        self.ok([row()], cutover=True, srcs={SRC: tsel}, migs=mig)
        semi = 'pub fn load_attachment() { let q = "SELECT id FROM other_table AS \\";\\" , attachments WHERE id = $1"; q }\n'
        self.ok([row()], srcs={SRC: semi}, migs=mig)
        self.ok([row()], cutover=True, srcs={SRC: semi}, migs=mig)
        comma = 'pub fn load_attachment() { let q = "SELECT id FROM other_table AS \\",\\" , attachments WHERE id = $1"; q }\n'
        self.ok([row()], srcs={SRC: comma}, migs=mig)
        alias_only = 'pub fn load_attachment() { let q = "SELECT id FROM other_table AS \\";\\" WHERE id = $1"; q }\n'
        self.bad([row()], srcs={SRC: alias_only}, migs=mig)
        anzf = 'pub fn store_attachment() { let q = "EXPLAIN (ANALYZE FALSE) DELETE FROM attachments WHERE id = $1"; q }\n'
        self.bad(wrow, srcs={SRC: anzf}, migs=mig)
        self.bad(wrow, cutover=True, srcs={SRC: anzf}, migs=mig)
        anzt = 'pub fn store_attachment() { let q = "EXPLAIN (ANALYZE TRUE) DELETE FROM attachments WHERE id = $1"; q }\n'
        self.ok(wrow, srcs={SRC: anzt}, migs=mig)
        self.ok(wrow, cutover=True, srcs={SRC: anzt}, migs=mig)
        pexpl = 'pub fn store_attachment() { let q = "EXPLAIN DELETE FROM attachments WHERE id = $1"; q }\n'
        self.bad(wrow, srcs={SRC: pexpl}, migs=mig)

    def test_sql_late_import_and_quoted_analyze(self):
        mig = {MIG: SQL}
        late = (
            'const T: &str = "public.attachments";\n'
            "pub fn load_attachment() {\n"
            '    let q = format!("SELECT id FROM {}", T);\n'
            "    use other::T;\n"
            "    q\n"
            "}\n"
        )
        self.bad([row()], srcs={SRC: late}, migs=mig)
        self.bad([row()], cutover=True, srcs={SRC: late}, migs=mig)
        late_inner = (
            'const T: &str = "public.attachments";\n'
            "pub fn load_attachment() {\n"
            "    {\n"
            '        let q = format!("SELECT id FROM {}", T);\n'
            "        use other::T;\n"
            "        q\n"
            "    }\n"
            "}\n"
        )
        self.bad([row()], srcs={SRC: late_inner}, migs=mig)
        self.bad([row()], cutover=True, srcs={SRC: late_inner}, migs=mig)
        early = (
            'const T: &str = "public.attachments";\n'
            "pub fn load_attachment() {\n"
            "    use other::T;\n"
            '    let q = format!("SELECT id FROM {}", T);\n'
            "    q\n"
            "}\n"
        )
        self.bad([row()], srcs={SRC: early}, migs=mig)
        self.bad([row()], cutover=True, srcs={SRC: early}, migs=mig)
        glob_only = (
            'const T: &str = "public.attachments";\n'
            "pub fn load_attachment() {\n"
            '    let q = format!("SELECT id FROM {}", T);\n'
            "    q\n"
            "}\n"
        )
        self.ok([row()], srcs={SRC: glob_only}, migs=mig)
        self.ok([row()], cutover=True, srcs={SRC: glob_only}, migs=mig)
        inner_only = (
            'const T: &str = "public.attachments";\n'
            "pub fn load_attachment() {\n"
            '    let q = format!("SELECT id FROM {}", T);\n'
            "    { use other::T; let _ = T; }\n"
            "    q\n"
            "}\n"
        )
        self.ok([row()], srcs={SRC: inner_only}, migs=mig)
        self.ok([row()], cutover=True, srcs={SRC: inner_only}, migs=mig)
        wrow = [row(access="write", symbol="store_attachment")]
        for opt in ("'false'", "'FALSE'", "'off'", "'no'", "'0'"):
            with self.subTest(opt=opt):
                src = f'pub fn store_attachment() {{ let q = "EXPLAIN (ANALYZE {opt}) DELETE FROM attachments WHERE id = $1"; q }}\n'
                self.bad(wrow, srcs={SRC: src}, migs=mig)
                self.bad(wrow, cutover=True, srcs={SRC: src}, migs=mig)
        for sql in (
            "EXPLAIN (ANALYZE='false') DELETE FROM attachments WHERE id = $1",
            "EXPLAIN (BUFFERS, ANALYZE 'false') DELETE FROM attachments WHERE id = $1",
            "EXPLAIN (ANALYZE 'false', BUFFERS) DELETE FROM attachments WHERE id = $1",
        ):
            with self.subTest(sql=sql):
                src = f'pub fn store_attachment() {{ let q = "{sql}"; q }}\n'
                self.bad(wrow, srcs={SRC: src}, migs=mig)
                self.bad(wrow, cutover=True, srcs={SRC: src}, migs=mig)
        for opt in ("'true'", "'TRUE'", "'on'", "'yes'", "'1'"):
            with self.subTest(opt=opt):
                src = f'pub fn store_attachment() {{ let q = "EXPLAIN (ANALYZE {opt}) DELETE FROM attachments WHERE id = $1"; q }}\n'
                self.ok(wrow, srcs={SRC: src}, migs=mig)
                self.ok(wrow, cutover=True, srcs={SRC: src}, migs=mig)
        for sql in (
            "EXPLAIN ANALYZE DELETE FROM attachments WHERE id = $1",
            "EXPLAIN (ANALYZE) DELETE FROM attachments WHERE id = $1",
            "EXPLAIN (ANALYZE TRUE) DELETE FROM attachments WHERE id = $1",
            "EXPLAIN (ANALYZE='true') DELETE FROM attachments WHERE id = $1",
        ):
            with self.subTest(sql=sql):
                src = f'pub fn store_attachment() {{ let q = "{sql}"; q }}\n'
                self.ok(wrow, srcs={SRC: src}, migs=mig)
                self.ok(wrow, cutover=True, srcs={SRC: src}, migs=mig)


if __name__ == "__main__":
    unittest.main()
