#!/bin/sh
set -eu
ERPX_DB39_SCRIPT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
export ERPX_DB39_SCRIPT_DIR
exec python3 - "$@" <<'ERPX_DB39_PY'
import base64
import hashlib
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import time
import urllib.parse
from datetime import datetime, timezone

os.umask(0o077)
EXPECTED_DBS = [
    "erpx_dev_control",
    "erpx_dev_control_read",
    "erpx_dev_h001_write",
    "erpx_dev_h001_read",
    "erpx_dev_h002_write",
    "erpx_dev_h002_read",
    "erpx_dev_h003_write",
    "erpx_dev_h003_read",
    "erpx_dev_h004_write",
    "erpx_dev_h004_read",
]
IMAGE = "postgres:18.6-trixie@sha256:979bccfde35445db618c65107d27d08c6c21339d8dc3ad4c830c6633947be0e4"
FINAL_TARGET_CONTAINER = "erpx-devdest-erpx-3595247530-arm64-operator-postgres-1"
DEVDEST_PROJECT = "erpx-devdest-erpx-3595247530-arm64-dest"
KEY_RE = re.compile(r"^[a-z0-9][a-z0-9-]*[a-z0-9]$")
IDENT_RE = re.compile(r"^[a-z][a-z0-9_]*$")
SECRETS = set()


class Fail(Exception):
    pass


def scrub(text):
    out = str(text)
    for value in sorted(SECRETS, key=len, reverse=True):
        if value and len(value) > 3:
            out = out.replace(value, "***")
    out = re.sub(r"postgresql?://[^/\s:@]+:[^/\s@]+@", "postgresql://***@", out)
    return out


def clean_lines(text, limit=12):
    lines = []
    for line in scrub(text).splitlines():
        if "password" in line.lower():
            lines.append("REDACTED")
        elif line.strip():
            lines.append(line.strip())
    errors = [line for line in lines if line.startswith("ERROR")]
    rest = [line for line in lines if not line.startswith("ERROR")]
    return " | ".join((errors + rest)[:limit])


def find_repo():
    start = pathlib.Path(os.environ.get("ERPX_DB39_SCRIPT_DIR", ".")).resolve()
    for cand in [start, *start.parents]:
        if (cand / "scripts/local/provision.ts").is_file():
            return cand
    raise Fail("REPO_ROOT_NOT_FOUND from script dir " + str(start))


def run_cmd(args, env_extra=None, inp=None, timeout=300):
    env = dict(os.environ)
    env.pop("PGPASSWORD", None)
    env.pop("PGPASSFILE", None)
    if env_extra:
        env.update(env_extra)
    proc = subprocess.run(args, input=inp, capture_output=True, text=True, env=env, timeout=timeout)
    if proc.returncode != 0:
        detail = clean_lines(proc.stderr or proc.stdout)
        raise Fail("CMD_FAILED " + scrub(args[0]) + " rc=" + str(proc.returncode) + " " + detail)
    return proc


def parse_env_file(path):
    out = {}
    for raw in path.read_text(errors="replace").splitlines():
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        if line.startswith("export "):
            line = line[7:].strip()
        if "=" not in line:
            continue
        key, value = line.split("=", 1)
        value = value.strip()
        if len(value) >= 2 and value[0] == value[-1] and value[0] in ("'", '"'):
            value = value[1:-1]
        out[key.strip()] = value
    return out


def url_password(raw):
    parsed = urllib.parse.urlparse(raw)
    pw = urllib.parse.unquote(parsed.password or "")
    if pw:
        SECRETS.add(pw)
    return parsed, pw


def valid_secret_pw(pw, role):
    if not re.fullmatch(r"[A-Za-z0-9._~+/@-]{12,128}", pw or ""):
        raise Fail("PASSWORD_SHAPE_INVALID " + role)
    return pw


def load_source(repo):
    cfg = repo / ".runtime/local-test/config"
    prov_path = cfg / "provisioning.json"
    dbs_path = cfg / "databases.json"
    env_path = repo / ".env.local"
    for p in (prov_path, dbs_path, env_path):
        if not p.is_file():
            raise Fail("SOURCE_CONFIG_MISSING " + str(p.relative_to(repo)))
    prov = json.loads(prov_path.read_text())
    manifests = json.loads(dbs_path.read_text()).get("databases", {})
    manifest_dbs = sorted({urllib.parse.urlparse(v).path.lstrip("/") for v in manifests.values()})
    if manifest_dbs != sorted(EXPECTED_DBS):
        raise Fail("MANIFEST_DB_SET_MISMATCH expected=10 got=" + ",".join(manifest_dbs))
    env = parse_env_file(env_path)
    passwords = {}
    for db in EXPECTED_DBS:
        for kind in ("app", "jobs", "migration"):
            role = db + "_" + kind
            pw = prov.get(role)
            if not isinstance(pw, str) or not pw:
                raise Fail("PROVISIONING_ROLE_MISSING " + role)
            passwords[role] = valid_secret_pw(pw, role)
            SECRETS.add(pw)
    extra = set(prov.keys()) - {db + "_" + k for db in EXPECTED_DBS for k in ("app", "jobs", "migration")}
    if extra:
        raise Fail("PROVISIONING_EXTRA_ROLES " + ",".join(sorted(extra)))
    admin_parsed, admin_pw = url_password(env.get("ERPX_ADMIN_DATABASE_URL", ""))
    if admin_parsed.username != "erpx_dev_admin" or admin_parsed.hostname != "127.0.0.1" or admin_parsed.port != 5432:
        raise Fail("ADMIN_URL_SHAPE_INVALID expected erpx_dev_admin@127.0.0.1:5432")
    passwords["erpx_dev_admin"] = valid_secret_pw(admin_pw, "erpx_dev_admin")
    test_parsed, test_pw = url_password(env.get("ERPX_TEST_ADMIN_URL", ""))
    if test_parsed.username != "erpx_test_admin" or test_parsed.hostname != "127.0.0.1" or test_parsed.port != 5432:
        raise Fail("TEST_ADMIN_URL_SHAPE_INVALID expected erpx_test_admin@127.0.0.1:5432")
    passwords["erpx_test_admin"] = valid_secret_pw(test_pw, "erpx_test_admin")
    return {
        "passwords": passwords,
        "admin_user": "erpx_dev_admin",
        "admin_pw": passwords["erpx_dev_admin"],
        "host": "127.0.0.1",
        "port": "5432",
    }


def pg_paths():
    cand = os.environ.get("ERPX_PG_BIN", "").strip()
    dirs = []
    if cand:
        dirs.append(pathlib.Path(cand))
    dirs.append(pathlib.Path("/opt/homebrew/opt/postgresql@18/bin"))
    found = shutil.which("pg_dump")
    if found:
        dirs.append(pathlib.Path(found).parent)
    for d in dirs:
        if (d / "pg_dump").is_file() and (d / "psql").is_file():
            ver = run_cmd([str(d / "pg_dump"), "--version"]).stdout
            m = re.search(r"PostgreSQL\)?\s+(\d+)\.", ver)
            if not m or int(m.group(1)) < 18:
                raise Fail("PG_CLIENT_MAJOR_LT_18 " + scrub(ver.strip()))
            return {"dir": str(d), "psql": str(d / "psql"), "pg_dump": str(d / "pg_dump"), "version": ver.strip()}
    raise Fail("PG18_CLIENT_NOT_FOUND set ERPX_PG_BIN")


def qident(name):
    if not IDENT_RE.fullmatch(name):
        raise Fail("IDENT_INVALID " + scrub(name))
    return '"' + name.replace('"', '""') + '"'


def sql_lit(value):
    if any(ord(c) < 32 for c in value):
        raise Fail("SQL_LITERAL_CONTROL_CHAR")
    return "'" + value.replace("'", "''") + "'"


def source_psql(src, bins, role, db, sql, timeout=600):
    env = {"PGPASSWORD": src["passwords"][role], "PGOPTIONS": "-c default_transaction_read_only=on", "PGCONNECT_TIMEOUT": "15"}
    args = [bins["psql"], "-X", "-q", "-v", "ON_ERROR_STOP=1", "-t", "-A", "-F", "|", "-h", src["host"], "-p", src["port"], "-U", role, "-d", db, "-c", sql]
    return run_cmd(args, env_extra=env, timeout=timeout).stdout


def source_psql_stdin(src, bins, role, db, sql, timeout=1800):
    env = {"PGPASSWORD": src["passwords"][role], "PGOPTIONS": "-c default_transaction_read_only=on", "PGCONNECT_TIMEOUT": "15"}
    args = [bins["psql"], "-X", "-q", "-v", "ON_ERROR_STOP=1", "-t", "-A", "-F", "|", "-h", src["host"], "-p", src["port"], "-U", role, "-d", db]
    return run_cmd(args, env_extra=env, inp=sql, timeout=timeout).stdout


def rows_of(text):
    return [line.split("|") for line in text.splitlines() if line != ""]


def allowlist_roles():
    roles = []
    for db in EXPECTED_DBS:
        for kind in ("app", "jobs", "migration"):
            roles.append(db + "_" + kind)
    roles.append("erpx_dev_admin")
    roles.append("erpx_test_admin")
    return roles


def role_attrs_source(src, bins):
    allow = allowlist_roles()
    in_list = ",".join(sql_lit(r) for r in allow)
    sql = (
        "SELECT rolname||'|'||rolsuper||'|'||rolcreaterole||'|'||rolcreatedb||'|'||rolcanlogin||'|'||"
        "rolreplication||'|'||rolbypassrls||'|'||rolconnlimit||'|'||coalesce(rolvaliduntil::text,'') FROM pg_roles WHERE rolname IN (" + in_list + ") ORDER BY rolname;"
    )
    rows = rows_of(source_psql(src, bins, "erpx_dev_admin", "postgres", sql))
    attrs = {}
    for r in rows:
        if len(r) != 9:
            raise Fail("ROLE_ATTRS_SHAPE")
        attrs[r[0]] = {"rolsuper": r[1], "rolcreaterole": r[2], "rolcreatedb": r[3], "rolcanlogin": r[4], "rolreplication": r[5], "rolbypassrls": r[6], "rolconnlimit": r[7], "rolvaliduntil": r[8], "config": []}
    if sorted(attrs.keys()) != sorted(allow):
        missing = sorted(set(allow) - set(attrs.keys()))
        extra = sorted(set(attrs.keys()) - set(allow))
        raise Fail("ROLE_ALLOWLIST_MISMATCH missing=" + ",".join(missing) + " extra=" + ",".join(extra))
    cfg_sql = (
        "SELECT r.rolname||'|'||encode(convert_to(u.entry,'UTF8'),'base64') FROM pg_roles r, "
        "LATERAL unnest(coalesce(r.rolconfig, ARRAY[]::text[])) AS u(entry) WHERE r.rolname IN (" + in_list + ") ORDER BY 1;"
    )
    for r in rows_of(source_psql(src, bins, "erpx_dev_admin", "postgres", cfg_sql)):
        if len(r) == 2 and r[0] in attrs:
            attrs[r[0]]["config"].append(base64.b64decode(r[1]).decode("utf-8", "replace"))
    return attrs


def memberships_source(src, bins):
    allow = allowlist_roles()
    in_list = ",".join(sql_lit(r) for r in allow)
    sql = (
        "SELECT m.rolname||'|'||g.rolname||'|'||am.admin_option||'|'||am.inherit_option||'|'||am.set_option||'|'||gr.rolname "
        "FROM pg_auth_members am JOIN pg_roles m ON m.oid = am.member JOIN pg_roles g ON g.oid = am.roleid JOIN pg_roles gr ON gr.oid = am.grantor "
        "WHERE m.rolname IN (" + in_list + ") ORDER BY 1;"
    )
    out = []
    for r in rows_of(source_psql(src, bins, "erpx_dev_admin", "postgres", sql)):
        if len(r) != 6:
            raise Fail("MEMBERSHIP_SHAPE")
        out.append(tuple(r))
    return sorted(out)


def db_acl_source(src, bins):
    in_list = ",".join(sql_lit(d) for d in EXPECTED_DBS)
    sql = "SELECT datname||'|'||coalesce(datacl::text,'NULL') FROM pg_database WHERE datname IN (" + in_list + ") ORDER BY datname;"
    out = {}
    for r in rows_of(source_psql(src, bins, "erpx_dev_admin", "postgres", sql)):
        if len(r) == 2:
            out[r[0]] = r[1]
    if sorted(out.keys()) != sorted(EXPECTED_DBS):
        raise Fail("DB_ACL_COUNT mismatch got=" + str(len(out)))
    return out


def parse_datacl(text):
    if text == "NULL" or text == "":
        return None
    if not (text.startswith("{") and text.endswith("}")):
        raise Fail("DB_ACL_SHAPE_INVALID")
    inner = text[1:-1]
    out = {}
    if not inner:
        return out
    for entry in inner.split(","):
        if "=" not in entry:
            raise Fail("DB_ACL_ENTRY_SHAPE")
        grantee, rest = entry.split("=", 1)
        privs = rest.split("/", 1)[0]
        letters = frozenset(c for c in privs if c != "*")
        if any(c not in "CTc" for c in privs if c != "*"):
            raise Fail("DB_ACL_PRIV_UNKNOWN " + scrub(privs))
        if "*" in privs:
            raise Fail("DB_ACL_GRANTABLE_UNSUPPORTED " + scrub(grantee or "PUBLIC"))
        out[grantee] = letters
    return out


def predicted_db_acl(db):
    return {
        db + "_migration": frozenset("CTc"),
        db + "_app": frozenset("C"),
        db + "_jobs": frozenset("C"),
        "erpx_dev_admin": frozenset("C"),
    }


def assert_db_acl_predicted(db_acl):
    for db in EXPECTED_DBS:
        parsed = parse_datacl(db_acl[db])
        predicted = predicted_db_acl(db)
        if parsed is None:
            raise Fail("DB_ACL_UNPREDICTED " + db + " source=NULL predicted=explicit")
        if parsed != predicted:
            got = sorted((g or "PUBLIC") + "=" + "".join(sorted(p)) for g, p in parsed.items())
            want = sorted(g + "=" + "".join(sorted(p)) for g, p in predicted.items())
            raise Fail("DB_ACL_UNPREDICTED " + db + " got=" + ",".join(got) + " predicted=" + ",".join(want))


def writers_active(src, bins):
    in_list = ",".join(sql_lit(d) for d in EXPECTED_DBS)
    sql = (
        "SELECT datname||'|'||usename||'|'||count(*)::text FROM pg_stat_activity WHERE datname IN (" + in_list + ") "
        "AND backend_type = 'client backend' AND pid <> pg_backend_pid() GROUP BY datname, usename ORDER BY 1;"
    )
    rows = rows_of(source_psql(src, bins, "erpx_dev_admin", "postgres", sql))
    total = sum(int(r[2]) for r in rows if len(r) == 3)
    return rows, total


def assert_source_writers_stopped(src, bins):
    rows, total = writers_active(src, bins)
    if total != 0:
        detail = ";".join("|".join(r) for r in rows)
        raise Fail("FINAL_SOURCE_WRITERS_ACTIVE backends=" + str(total) + " " + detail)


FINGERPRINT_QUERIES = [
    ("extensions", "SELECT extname||'='||extversion||' owner='||pg_get_userbyid(extowner) FROM pg_extension WHERE extname <> 'plpgsql' ORDER BY 1;"),
    ("plpgsql", "SELECT 'plpgsql='||extversion FROM pg_extension WHERE extname = 'plpgsql';"),
    ("namespaces", "SELECT nspname||' owner='||pg_get_userbyid(nspowner)||' acl='||coalesce(nspacl::text,'NULL') FROM pg_namespace WHERE nspname !~ '^pg_' AND nspname <> 'information_schema' ORDER BY 1;"),
    ("default_acl", "SELECT pg_get_userbyid(defaclrole)||'|'||coalesce(defaclnamespace::regnamespace::text,'ALL')||'|'||defaclobjtype::text||'|'||coalesce(defaclacl::text,'NULL') FROM pg_default_acl ORDER BY 1;"),
    ("classes", "SELECT c.relkind::text||' '||n.nspname||'.'||c.relname||' owner='||pg_get_userbyid(c.relowner)||' acl='||coalesce(c.relacl::text,'NULL')||' opts='||coalesce(array_to_string(c.reloptions,','),'NULL') FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname !~ '^pg_' AND n.nspname <> 'information_schema' ORDER BY 1;"),
    ("columns", "SELECT c.relkind::text||' '||n.nspname||'.'||c.relname||'.'||a.attname||' n='||a.attnum||' type='||format_type(a.atttypid,a.atttypmod)||' notnull='||a.attnotnull||' ident='||a.attidentity::text||' defmd5='||coalesce(md5(pg_get_expr(ad.adbin, ad.adrelid)),'') FROM pg_attribute a JOIN pg_class c ON c.oid = a.attrelid JOIN pg_namespace n ON n.oid = c.relnamespace LEFT JOIN pg_attrdef ad ON ad.adrelid = c.oid AND ad.adnum = a.attnum WHERE a.attnum > 0 AND NOT a.attisdropped AND n.nspname !~ '^pg_' AND n.nspname <> 'information_schema' ORDER BY 1;"),
    ("indexes", "SELECT schemaname||'.'||indexname||' on '||schemaname||'.'||tablename||' md5='||md5(indexdef) FROM pg_indexes WHERE schemaname !~ '^pg_' AND schemaname <> 'information_schema' ORDER BY 1;"),
    ("constraints", "SELECT n.nspname||'.'||con.conname||' type='||con.contype::text||' rel='||con.conrelid::regclass::text||' def='||pg_get_constraintdef(con.oid) FROM pg_constraint con JOIN pg_namespace n ON n.oid = con.connamespace WHERE n.nspname !~ '^pg_' AND n.nspname <> 'information_schema' ORDER BY 1;"),
    ("triggers", "SELECT tgrelid::regclass::text||'.'||tgname||' md5='||md5(pg_get_triggerdef(oid,true)) FROM pg_trigger WHERE NOT tgisinternal ORDER BY 1;"),
    ("functions", "SELECT n.nspname||'.'||p.proname||'('||pg_get_function_arguments(p.oid)||') ret='||pg_get_function_result(p.oid)||' lang='||l.lanname||' owner='||pg_get_userbyid(p.proowner)||' acl='||coalesce(p.proacl::text,'NULL')||' secdef='||p.prosecdef||' srcmd5='||md5(coalesce(p.prosrc,''))||' ext='||(SELECT count(*) FROM pg_depend d WHERE d.objid = p.oid AND d.classid = 'pg_proc'::regclass AND d.deptype = 'e') FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace JOIN pg_language l ON l.oid = p.prolang WHERE n.nspname !~ '^pg_' AND n.nspname <> 'information_schema' ORDER BY 1;"),
    ("sequences", "SELECT n.nspname||'.'||c.relname||' start='||s.seqstart||' inc='||s.seqincrement||' max='||s.seqmax||' min='||s.seqmin||' cache='||s.seqcache||' cycle='||s.seqcycle FROM pg_sequence s JOIN pg_class c ON c.oid = s.seqrelid JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname !~ '^pg_' AND n.nspname <> 'information_schema' ORDER BY 1;"),
    ("views", "SELECT schemaname||'.'||viewname||' md5='||md5(definition) FROM pg_views WHERE schemaname !~ '^pg_' AND schemaname <> 'information_schema' ORDER BY 1;"),
    ("matviews", "SELECT m.schemaname||'.'||m.matviewname||' owner='||pg_get_userbyid(cls.relowner)||' md5='||md5(m.definition) FROM pg_matviews m JOIN pg_class cls ON cls.relname = m.matviewname JOIN pg_namespace n ON n.oid = cls.relnamespace AND n.nspname = m.schemaname WHERE m.schemaname !~ '^pg_' AND m.schemaname <> 'information_schema' ORDER BY 1;"),
    ("policies", "SELECT schemaname||'.'||tablename||'.'||policyname||' roles='||array_to_string(roles,',')||' cmd='||cmd||' qualmd5='||md5(coalesce(qual,''))||' withmd5='||md5(coalesce(with_check,'')) FROM pg_policies ORDER BY 1;"),
    ("types", "SELECT n.nspname||'.'||t.typname||' type='||t.typtype::text||' len='||typlen||' base='||format_type(t.typbasetype,0)||' enum='||coalesce((SELECT string_agg(e.enumlabel,',' ORDER BY e.enumsortorder) FROM pg_enum e WHERE e.enumtypid = t.oid),'') FROM pg_type t JOIN pg_namespace n ON n.oid = t.typnamespace WHERE n.nspname !~ '^pg_' AND n.nspname <> 'information_schema' AND t.typrelid = 0 AND t.typtype IN ('e','c','d') ORDER BY 1;"),
]


def normalize_acl_line(line):
    def repl(match):
        entries = match.group(1).split(",")
        if all("=" in e and "/" in e for e in entries):
            return "acl={" + ",".join(sorted(entries)) + "}"
        return match.group(0)
    return re.sub(r"acl=\{([^{}]*)\}", repl, line)


def strip_parens_collapse(text):
    out = []
    i = 0
    in_single = False
    in_double = False
    while i < len(text):
        c = text[i]
        if in_single:
            out.append(c)
            if c == "'":
                if i + 1 < len(text) and text[i + 1] == "'":
                    out.append(text[i + 1])
                    i += 2
                    continue
                in_single = False
            i += 1
            continue
        if in_double:
            out.append(c)
            if c == '"':
                if i + 1 < len(text) and text[i + 1] == '"':
                    out.append(text[i + 1])
                    i += 2
                    continue
                in_double = False
            i += 1
            continue
        if c == "'":
            in_single = True
            out.append(c)
        elif c == '"':
            in_double = True
            out.append(c)
        elif c in "()":
            pass
        elif c.isspace():
            if out and out[-1] != " ":
                out.append(" ")
        else:
            out.append(c)
        i += 1
    return "".join(out).strip()


def normalize_fingerprint_line(section, line):
    line = normalize_acl_line(line)
    if section == "constraints" and " def=" in line:
        prefix, definition = line.split(" def=", 1)
        return prefix + " md5=" + hashlib.md5(strip_parens_collapse(definition).encode()).hexdigest()
    if section == "columns" and line[:1] in ("i", "I") and line[1:2] == " ":
        return re.sub(r"^([iI] \S+\.)\S+( n=.*)$", lambda m: m.group(1) + "idxcol" + m.group(2), line)
    if section == "functions" and " ext=" in line and not line.rstrip().endswith("ext=0"):
        return re.sub(r"owner=[a-z][a-z0-9_]*", "owner=EXTMEMBER", line)
    owner_match = re.search(r"owner=([a-z][a-z0-9_]*)", line)
    if not owner_match:
        return line
    owner = owner_match.group(1)
    if section == "classes":
        defaults = {"r": "arwdDxtm", "p": "arwdDxtm", "v": "arwdDxtm", "m": "arwdDxtm", "S": "rwxU"}
        privs = defaults.get(line[:1], "")
        if privs:
            only_owner = "acl={" + owner + "=" + privs + "/" + owner + "}"
            if " acl=NULL" in line:
                return line.replace("acl=NULL", only_owner)
            if only_owner in line and line.count("=") == 3:
                return line.replace(only_owner, "acl=NULL")
        return line
    if section == "functions":
        if "acl=NULL" in line:
            return line.replace("acl=NULL", "acl=DEFAULTFUNC")
        allowed = {"=X/" + owner, owner + "=X/" + owner}
        m = re.search(r"acl=\{([^{}]*)\}", line)
        if m and set(m.group(1).split(",")) <= allowed:
            return line[:m.start()] + "acl=DEFAULTFUNC" + line[m.end():]
        return line
    if section == "namespaces":
        if "acl=NULL" in line:
            return line.replace("acl=NULL", "acl=DEFAULTSCHEMA")
        allowed = {"=U/" + owner, owner + "=UC/" + owner}
        m = re.search(r"acl=\{([^{}]*)\}", line)
        if m and set(m.group(1).split(",")) <= allowed:
            return line[:m.start()] + "acl=DEFAULTSCHEMA" + line[m.end():]
        return line
    return line


def fingerprint_with(query_one, db):
    sections = {}
    overall = hashlib.sha256()
    for name, sql in FINGERPRINT_QUERIES:
        lines = sorted(normalize_fingerprint_line(name, line) for line in query_one(db, sql))
        digest = hashlib.sha256(("\n".join(lines)).encode()).hexdigest()
        sections[name] = {"count": len(lines), "sha256": digest, "lines": lines}
        overall.update(name.encode())
        overall.update(digest.encode())
    return {"sha256": overall.hexdigest(), "sections": sections}


def class_list(query_one, db):
    sql = "SELECT n.nspname||'|'||c.relname FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE c.relkind IN ('r','p','v','m') AND n.nspname !~ '^pg_' AND n.nspname <> 'information_schema' ORDER BY 1;"
    out = []
    for line in query_one(db, sql):
        parts = line.split("|")
        if len(parts) == 2:
            out.append((parts[0], parts[1]))
    return out


def count_sql(classes):
    parts = []
    for schema, name in classes:
        parts.append(
            "SELECT " + sql_lit(schema) + "||chr(31)||" + sql_lit(name) + "||chr(31)||count(*) FROM "
            + '"' + schema.replace('"', '""') + '"."' + name.replace('"', '""') + '"'
        )
    return "BEGIN TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY;\n" + "\nUNION ALL\n".join(parts) + ";\nCOMMIT;\n"


def parse_counts(text):
    out = {}
    for line in text.splitlines():
        if chr(31) not in line:
            continue
        parts = line.split(chr(31))
        if len(parts) == 3:
            try:
                out[(parts[0], parts[1])] = int(parts[2])
            except ValueError:
                raise Fail("COUNT_PARSE_FAILED")
    return out


def sizes_source(src, bins):
    out = {}
    for db in EXPECTED_DBS:
        role = db + "_migration"
        text = source_psql(src, bins, role, db, "SELECT pg_database_size(current_database())::text;")
        out[db] = int(text.strip().splitlines()[-1])
    return out


def docker_ctx():
    return os.environ.get("ERPX_DB39_CONTEXT", "colima-erpx-foundation").strip() or "colima-erpx-foundation"


def docker(args, inp=None, timeout=600):
    return run_cmd(["docker", "--context", docker_ctx(), *args], inp=inp, timeout=timeout)


def docker_ok(args):
    proc = subprocess.run(["docker", "--context", docker_ctx(), *args], capture_output=True, text=True, timeout=120)
    return proc.returncode == 0, proc.stdout, proc.stderr


def inspect_container(name):
    ok, out, err = docker_ok(["container", "inspect", name])
    if not ok:
        return None
    return json.loads(out)[0]


def inspect_volume(name):
    ok, out, err = docker_ok(["volume", "inspect", name])
    if not ok:
        return None
    return json.loads(out)[0]


def rehearsal_names(key):
    return {
        "key": key,
        "container": "erpx-db39-" + key + "-rehearsal-postgres-1",
        "data_volume": "erpx-db39-" + key + "-rehearsal-postgres",
        "secrets_volume": "erpx-db39-" + key + "-rehearsal-secrets",
    }


def validate_key(key):
    if not KEY_RE.fullmatch(key or ""):
        raise Fail("KEY_INVALID set ERPX_DB39_KEY to a lowercase checkout-architecture-db39 key")
    return key


def dest_psql(container, db, sql, timeout=600):
    if not IDENT_RE.fullmatch(db):
        raise Fail("DEST_DB_INVALID " + scrub(db))
    script = "export PGPASSWORD=\"$(cat /run/erpx-secrets/postgres)\"; exec psql -X -q -v ON_ERROR_STOP=1 -t -A -F '|' -h 127.0.0.1 -p 5432 -U postgres -d \"$0\""
    proc = docker(["exec", "-i", container, "sh", "-c", script, db], inp=sql, timeout=timeout)
    return proc.stdout


def dest_psql_stdin(container, db, sql, timeout=1800):
    return dest_psql(container, db, sql, timeout=timeout)


def dest_psql_ro(container, db, sql, timeout=600):
    if not IDENT_RE.fullmatch(db):
        raise Fail("DEST_DB_INVALID " + scrub(db))
    script = "export PGOPTIONS=\"-c default_transaction_read_only=on\"; export PGPASSWORD=\"$(cat /run/erpx-secrets/postgres)\"; exec psql -X -q -v ON_ERROR_STOP=1 -t -A -F '|' -h 127.0.0.1 -p 5432 -U postgres -d \"$0\""
    proc = docker(["exec", "-i", container, "sh", "-c", script, db], inp=sql, timeout=timeout)
    return proc.stdout


def dest_query_lines(container, db, sql):
    return [line for line in dest_psql(container, db, sql).splitlines() if line != ""]


def dest_query_lines_ro(container, db, sql):
    return [line for line in dest_psql_ro(container, db, sql).splitlines() if line != ""]


def dest_role_names(container):
    return [line.strip() for line in dest_query_lines_ro(container, "postgres", "SELECT rolname FROM pg_roles ORDER BY rolname;") if line.strip()]


def dest_backends_on(container, dbs):
    if not dbs:
        return []
    in_list = ",".join(sql_lit(d) for d in dbs)
    sql = (
        "SELECT datname||'|'||usename||'|'||count(*)::text FROM pg_stat_activity WHERE datname IN (" + in_list + ") "
        "AND backend_type = 'client backend' AND pid <> pg_backend_pid() GROUP BY datname, usename ORDER BY 1;"
    )
    return [line for line in dest_query_lines_ro(container, "postgres", sql) if "|" in line]


def wait_ready(container, timeout_s=180):
    deadline = time.time() + timeout_s
    last = ""
    while time.time() < deadline:
        info = inspect_container(container)
        if info:
            state = info.get("State", {})
            health = (state.get("Health") or {}).get("Status", "")
            last = state.get("Status", "") + "/" + health
            if state.get("Running") and health in ("healthy", ""):
                try:
                    out = dest_psql(container, "postgres", "SELECT 1;", timeout=30)
                    if out.strip() == "1":
                        return
                except Fail:
                    pass
        time.sleep(2)
    raise Fail("DEST_NOT_READY " + scrub(last))


def ensure_rehearsal_container(key):
    names = rehearsal_names(key)
    info = inspect_container(names["container"])
    data_vol = inspect_volume(names["data_volume"])
    sec_vol = inspect_volume(names["secrets_volume"])
    if info is not None:
        labels = (info.get("Config") or {}).get("Labels") or {}
        if labels.get("erpx.db39.role") != "rehearsal" or labels.get("erpx.db39.key") != key:
            raise Fail("REHEARSAL_CONTAINER_LABEL_MISMATCH " + names["container"])
        if (info.get("HostConfig") or {}).get("NetworkMode") != "none":
            raise Fail("REHEARSAL_CONTAINER_NETWORK_NOT_NONE")
        if (info.get("HostConfig") or {}).get("PortBindings"):
            raise Fail("REHEARSAL_CONTAINER_PORTS_PUBLISHED")
        mounts = {m.get("Destination"): m.get("Name") for m in info.get("Mounts") or []}
        if mounts.get("/var/lib/postgresql") != names["data_volume"] or mounts.get("/run/erpx-secrets") != names["secrets_volume"]:
            raise Fail("REHEARSAL_CONTAINER_MOUNT_MISMATCH")
        if not (info.get("State") or {}).get("Running"):
            docker(["start", names["container"]])
        wait_ready(names["container"])
        return names
    if data_vol is not None:
        labels = data_vol.get("Labels") or {}
        if labels.get("erpx.db39.role") != "rehearsal" or labels.get("erpx.db39.key") != key:
            raise Fail("REHEARSAL_DATA_VOLUME_LABEL_MISMATCH " + names["data_volume"])
    else:
        docker(["volume", "create", "--label", "erpx.db39.role=rehearsal", "--label", "erpx.db39.key=" + key, names["data_volume"]])
    if sec_vol is None:
        docker(["volume", "create", "--label", "erpx.db39.role=rehearsal", "--label", "erpx.db39.key=" + key, names["secrets_volume"]])
        gen = (
            "umask 077; "
            "if [ ! -s /run/erpx-secrets/postgres ]; then "
            "if command -v openssl >/dev/null 2>&1; then openssl rand -hex 32 > /run/erpx-secrets/postgres; "
            "else od -An -tx1 -v /dev/urandom | tr -d ' \\n' | head -c 64 > /run/erpx-secrets/postgres; fi; fi; "
            "chmod 600 /run/erpx-secrets/postgres; "
            "printf 'db39-rehearsal %s\\n' \"$ERPX_DB39_KEY\" > /run/erpx-secrets/marker; chmod 600 /run/erpx-secrets/marker"
        )
        docker(["run", "--rm", "--network", "none", "-e", "ERPX_DB39_KEY=" + key, "-v", names["secrets_volume"] + ":/run/erpx-secrets", IMAGE, "sh", "-c", gen])
    docker([
        "run", "-d", "--name", names["container"],
        "--label", "erpx.db39.role=rehearsal", "--label", "erpx.db39.key=" + key,
        "--network", "none",
        "-v", names["data_volume"] + ":/var/lib/postgresql",
        "-v", names["secrets_volume"] + ":/run/erpx-secrets:ro",
        "-e", "POSTGRES_USER=postgres", "-e", "POSTGRES_DB=postgres",
        "-e", "POSTGRES_PASSWORD_FILE=/run/erpx-secrets/postgres",
        "--health-cmd", "pg_isready -h 127.0.0.1 -U postgres -d postgres",
        "--health-interval", "2s", "--health-timeout", "3s", "--health-retries", "60", "--health-start-period", "5s",
        IMAGE,
    ])
    wait_ready(names["container"])
    return names


def dest_db_list(container):
    lines = dest_query_lines_ro(container, "postgres", "SELECT datname FROM pg_database ORDER BY datname;")
    return [line.strip() for line in lines]


def bool_word(v):
    return "true" if v in ("t", "true") else "false"


def norm_memberships(rows):
    return sorted((m, g, a, i, s, "SELF" if gr == m else "SUPERUSER") for m, g, a, i, s, gr in rows)


def build_roles_sql(src, attrs, memberships, current_memberships):
    lines = []
    for role in sorted(attrs.keys()):
        a = attrs[role]
        lines.append(
            "DO $db39$ BEGIN IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = " + sql_lit(role) + ") THEN CREATE ROLE " + qident(role) + "; END IF; END $db39$;"
        )
        stmt = (
            "ALTER ROLE " + qident(role) + " WITH "
            + ("SUPERUSER " if a["rolsuper"] in ("t", "true") else "NOSUPERUSER ")
            + ("CREATEDB " if a["rolcreatedb"] in ("t", "true") else "NOCREATEDB ")
            + ("CREATEROLE " if a["rolcreaterole"] in ("t", "true") else "NOCREATEROLE ")
            + ("LOGIN " if a["rolcanlogin"] in ("t", "true") else "NOLOGIN ")
            + ("REPLICATION " if a["rolreplication"] in ("t", "true") else "NOREPLICATION ")
            + ("BYPASSRLS " if a["rolbypassrls"] in ("t", "true") else "NOBYPASSRLS ")
            + "CONNECTION LIMIT " + str(int(a["rolconnlimit"]))
        )
        if a["rolvaliduntil"]:
            if not re.fullmatch(r"[0-9 :+\-.A-Za-z]+", a["rolvaliduntil"]):
                raise Fail("ROLVALIDUNTIL_SHAPE " + role)
            stmt += " VALID UNTIL " + sql_lit(a["rolvaliduntil"])
        stmt += " PASSWORD " + sql_lit(src["passwords"][role]) + ";"
        lines.append(stmt)
        for entry in a["config"]:
            if "=" not in entry:
                raise Fail("ROLCONFIG_SHAPE " + role)
            param, value = entry.split("=", 1)
            if not re.fullmatch(r"[a-z][a-z0-9_.]*", param):
                raise Fail("ROLCONFIG_PARAM_SHAPE " + role)
            lines.append("ALTER ROLE " + qident(role) + " SET " + param + " = " + sql_lit(value) + ";")
    def grant_line(member, grouped, admin_opt, inherit_opt, set_opt):
        opts = []
        if admin_opt in ("t", "true"):
            opts.append("ADMIN OPTION")
        opts.append("INHERIT " + bool_word(inherit_opt))
        opts.append("SET " + bool_word(set_opt))
        return "GRANT " + qident(grouped) + " TO " + qident(member) + " WITH " + ", ".join(opts) + ";"
    self_current = {}
    for member, grouped, a_opt, i_opt, s_opt, grantor in current_memberships:
        if grantor == member:
            self_current.setdefault(member, set()).add(grouped)
    for member in sorted(self_current.keys()):
        lines.append("SET ROLE " + qident(member) + ";")
        for grouped in sorted(self_current[member]):
            lines.append("REVOKE " + qident(grouped) + " FROM " + qident(member) + ";")
        lines.append("RESET ROLE;")
    external_current = sorted({(m, g) for m, g, a_opt, i_opt, s_opt, grantor in current_memberships if grantor != m})
    for member, grouped in external_current:
        lines.append("REVOKE " + qident(grouped) + " FROM " + qident(member) + ";")
    self_grants = {}
    for member, grouped, admin_opt, inherit_opt, set_opt, grantor in memberships:
        if grantor == member:
            self_grants.setdefault(member, []).append((grouped, admin_opt, inherit_opt, set_opt))
        else:
            lines.append(grant_line(member, grouped, admin_opt, inherit_opt, set_opt))
    for member in sorted(self_grants.keys()):
        lines.append("SET ROLE " + qident(member) + ";")
        for grouped, admin_opt, inherit_opt, set_opt in sorted(self_grants[member]):
            lines.append(grant_line(member, grouped, admin_opt, inherit_opt, set_opt))
        lines.append("RESET ROLE;")
    return "BEGIN;\n" + "\n".join(lines) + "\nCOMMIT;\n"


def apply_roles(container, src, attrs, memberships):
    effective = set(dest_role_names(container)) | set(allowlist_roles())
    missing_members = sorted({m for m, g, a, i, s, gr in memberships} - effective)
    missing_grouped = sorted({g for m, g, a, i, s, gr in memberships} - effective)
    if missing_members or missing_grouped:
        raise Fail("ROLE_MEMBERSHIP_PREFLIGHT_MISSING members=" + ",".join(missing_members) + " grouped=" + ",".join(missing_grouped))
    current = dest_memberships(container)
    sql = build_roles_sql(src, attrs, memberships, current)
    dest_psql_stdin(container, "postgres", sql, timeout=300)


def prepare_databases(container):
    existing = dest_db_list(container)
    for db in EXPECTED_DBS:
        if db in existing:
            dest_psql(container, "postgres", "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = " + sql_lit(db) + " AND pid <> pg_backend_pid();")
            dest_psql(container, "postgres", "DROP DATABASE " + qident(db) + ";")
    for db in EXPECTED_DBS:
        dest_psql(container, "postgres", "CREATE DATABASE " + qident(db) + " TEMPLATE template0 ENCODING 'UTF8' OWNER " + qident(db + "_migration") + ";")
        dest_psql(container, db, "CREATE EXTENSION IF NOT EXISTS plpgsql;")
        acl_sql = (
            "REVOKE ALL ON DATABASE " + qident(db) + " FROM PUBLIC; "
            "GRANT CONNECT ON DATABASE " + qident(db) + " TO "
            + qident(db + "_app") + ", " + qident(db + "_jobs") + ", " + qident(db + "_migration") + ", " + qident("erpx_dev_admin") + ";"
        )
        dest_psql(container, "postgres", acl_sql)


def prepare_restore_pgpass(container, src, run_dir):
    pgpass = run_dir / "restore.pgpass"
    lines = []
    for db in EXPECTED_DBS:
        role = db + "_migration"
        lines.append("127.0.0.1:5432:" + db + ":" + role + ":" + src["passwords"][role] + "\n")
    pgpass.write_text("".join(lines))
    try:
        pgpass.chmod(0o600)
    except OSError:
        pass
    remote = "/tmp/erpx-db39-restore.pgpass"
    docker(["cp", str(pgpass), container + ":" + remote])
    return pgpass, remote


def cleanup_restore_pgpass(container, pgpass, remote):
    docker_ok(["exec", container, "rm", "-f", remote])
    try:
        pgpass.write_bytes(b"\x00" * 4096)
        pgpass.unlink()
    except OSError:
        pass


def restore_one(container, db, dump_path, remote_pgpass):
    remote = "/tmp/erpx-db39-" + db + ".dump"
    docker(["cp", str(dump_path), container + ":" + remote])
    try:
        script = "export PGPASSFILE=\"$1\"; exec pg_restore -h 127.0.0.1 -p 5432 -U \"${0}_migration\" -d \"$0\" --exit-on-error --verbose \"$2\""
        docker(["exec", container, "sh", "-c", script, db, remote_pgpass, remote], timeout=1800)
    finally:
        docker_ok(["exec", container, "rm", "-f", remote])


def snapshot_dumps(src, bins, run_dir, sizes):
    dump_dir = run_dir / "dumps"
    dump_dir.mkdir(parents=True, exist_ok=True)
    try:
        dump_dir.chmod(0o700)
    except OSError:
        pass
    order = sorted(EXPECTED_DBS, key=lambda d: sizes.get(d, 0))
    meta = {}
    for db in order:
        started = time.time()
        role = db + "_migration"
        target = dump_dir / (db + ".dump")
        env = {"PGPASSWORD": src["passwords"][role], "PGCONNECT_TIMEOUT": "15"}
        args = [bins["pg_dump"], "-Fc", "-h", src["host"], "-p", src["port"], "-U", role, "-d", db, "-f", str(target)]
        run_cmd(args, env_extra=env, timeout=3600)
        hasher = hashlib.sha256()
        total = 0
        with target.open("rb") as fh:
            for chunk in iter(lambda: fh.read(1048576), b""):
                total += len(chunk)
                hasher.update(chunk)
        digest = hasher.hexdigest()
        meta[db] = {"bytes": total, "sha256": digest, "dump_seconds": round(time.time() - started, 1)}
        print("dump ok " + db + " bytes=" + str(total) + " sha256=" + digest[:12], flush=True)
    return meta


def source_query_one(src, bins, db, sql):
    return [line for line in source_psql(src, bins, db + "_migration", db, sql).splitlines() if line != ""]


def source_counts(src, bins, db, classes=None):
    if classes is None:
        classes = class_list(lambda d, s: source_query_one(src, bins, d, s), db)
    text = source_psql_stdin(src, bins, db + "_migration", db, count_sql(classes), timeout=3600)
    return parse_counts(text)


def dest_counts(container, db, classes=None):
    if classes is None:
        classes = class_list(lambda d, s: dest_query_lines(container, d, s), db)
    text = dest_psql_stdin(container, db, count_sql(classes), timeout=3600)
    return parse_counts(text)


def auth_tests(container, src, run_dir):
    pairs = []
    for db in EXPECTED_DBS:
        for role in (db + "_app", db + "_jobs", db + "_migration", "erpx_dev_admin"):
            pairs.append((db, role))
    pairs.append(("postgres", "erpx_dev_admin"))
    pairs.append(("postgres", "erpx_test_admin"))
    pgpass = run_dir / "auth.pgpass"
    pairfile = run_dir / "auth.pairs"
    pgpass.write_text("".join("127.0.0.1:5432:" + db + ":" + role + ":" + src["passwords"][role] + "\n" for db, role in pairs))
    pairfile.write_text("".join(db + "|" + role + "\n" for db, role in pairs))
    try:
        pgpass.chmod(0o600)
        pairfile.chmod(0o600)
    except OSError:
        pass
    remote_pass = "/tmp/erpx-db39.pgpass"
    remote_pairs = "/tmp/erpx-db39-pairs.txt"
    docker(["cp", str(pgpass), container + ":" + remote_pass])
    docker(["cp", str(pairfile), container + ":" + remote_pairs])
    script = (
        "export PGPASSFILE=/tmp/erpx-db39.pgpass; ok=0; "
        "while IFS='|' read -r db role; do "
        "out=$(psql -X -q -t -A -h 127.0.0.1 -p 5432 -U \"$role\" -d \"$db\" -c \"SELECT current_user||'|'||current_database();\") || exit 1; "
        "printf '%s\\n' \"$out\"; ok=$((ok+1)); done < /tmp/erpx-db39-pairs.txt; "
        "printf 'AUTH_OK %s\\n' \"$ok\"; rm -f /tmp/erpx-db39.pgpass /tmp/erpx-db39-pairs.txt"
    )
    try:
        proc = docker(["exec", container, "sh", "-c", script], timeout=600)
    finally:
        docker_ok(["exec", container, "rm", "-f", remote_pass, remote_pairs])
        for p in (pgpass, pairfile):
            try:
                p.write_bytes(b"\x00" * 4096)
                p.unlink()
            except OSError:
                pass
    lines = [line for line in proc.stdout.splitlines() if line.strip()]
    ok_lines = [line for line in lines if line.startswith("AUTH_OK ")]
    if not ok_lines:
        raise Fail("AUTH_TEST_NO_RESULT")
    count = int(ok_lines[-1].split()[1])
    if count != len(pairs):
        raise Fail("AUTH_TEST_COUNT mismatch got=" + str(count) + " expected=" + str(len(pairs)))
    return count


def dest_role_attrs(container):
    allow = allowlist_roles()
    in_list = ",".join(sql_lit(r) for r in allow)
    sql = (
        "SELECT rolname||'|'||rolsuper||'|'||rolcreaterole||'|'||rolcreatedb||'|'||rolcanlogin||'|'||"
        "rolreplication||'|'||rolbypassrls||'|'||rolconnlimit||'|'||coalesce(rolvaliduntil::text,'') FROM pg_roles WHERE rolname IN (" + in_list + ") ORDER BY rolname;"
    )
    attrs = {}
    for line in dest_query_lines(container, "postgres", sql):
        r = line.split("|")
        if len(r) == 9:
            attrs[r[0]] = {"rolsuper": r[1], "rolcreaterole": r[2], "rolcreatedb": r[3], "rolcanlogin": r[4], "rolreplication": r[5], "rolbypassrls": r[6], "rolconnlimit": r[7], "rolvaliduntil": r[8], "config": []}
    cfg_sql = (
        "SELECT r.rolname||'|'||encode(convert_to(u.entry,'UTF8'),'base64') FROM pg_roles r, "
        "LATERAL unnest(coalesce(r.rolconfig, ARRAY[]::text[])) AS u(entry) WHERE r.rolname IN (" + in_list + ") ORDER BY 1;"
    )
    for line in dest_query_lines(container, "postgres", cfg_sql):
        r = line.split("|")
        if len(r) == 2 and r[0] in attrs:
            attrs[r[0]]["config"].append(base64.b64decode(r[1]).decode("utf-8", "replace"))
    return attrs


def dest_memberships(container):
    allow = allowlist_roles()
    in_list = ",".join(sql_lit(r) for r in allow)
    sql = (
        "SELECT m.rolname||'|'||g.rolname||'|'||am.admin_option||'|'||am.inherit_option||'|'||am.set_option||'|'||gr.rolname "
        "FROM pg_auth_members am JOIN pg_roles m ON m.oid = am.member JOIN pg_roles g ON g.oid = am.roleid JOIN pg_roles gr ON gr.oid = am.grantor "
        "WHERE m.rolname IN (" + in_list + ") OR g.rolname IN (" + in_list + ") ORDER BY 1;"
    )
    out = []
    for line in dest_query_lines(container, "postgres", sql):
        parts = tuple(line.split("|"))
        if len(parts) == 6:
            out.append(parts)
    return sorted(out)


def dest_db_acl(container):
    in_list = ",".join(sql_lit(d) for d in EXPECTED_DBS)
    sql = "SELECT datname||'|'||coalesce(datacl::text,'NULL') FROM pg_database WHERE datname IN (" + in_list + ") ORDER BY datname;"
    out = {}
    for line in dest_query_lines(container, "postgres", sql):
        parts = line.split("|")
        if len(parts) == 2:
            out[parts[0]] = parts[1]
    return out


def verify_all(container, src, bins, snap, strict):
    summary = {"schema_ok": [], "schema_fail": [], "count_drift": [], "count_fail": [], "compared_tables": 0, "matched_tables": 0}
    attrs_src = snap["attrs"]
    attrs_dest = dest_role_attrs(container)
    if attrs_dest != attrs_src:
        only_src = sorted(set(attrs_src) - set(attrs_dest))
        only_dest = sorted(set(attrs_dest) - set(attrs_src))
        diff_roles = sorted(r for r in set(attrs_src) & set(attrs_dest) if attrs_src[r] != attrs_dest[r])
        raise Fail("VERIFY_ROLES_MISMATCH only_source=" + ",".join(only_src) + " only_dest=" + ",".join(only_dest) + " diff=" + ",".join(diff_roles))
    memb_src = norm_memberships(snap["memberships"])
    memb_dest = norm_memberships(dest_memberships(container))
    if memb_dest != memb_src:
        raise Fail("VERIFY_MEMBERSHIPS_MISMATCH source=" + str(len(memb_src)) + " dest=" + str(len(memb_dest)) + " only_source=" + str(sorted(set(memb_src) - set(memb_dest))[:5]) + " only_dest=" + str(sorted(set(memb_dest) - set(memb_src))[:5]))
    acl_src = snap["db_acl"]
    acl_dest = dest_db_acl(container)
    if acl_dest != acl_src:
        bad = sorted(d for d in EXPECTED_DBS if acl_dest.get(d) != acl_src.get(d))
        raise Fail("VERIFY_DB_ACL_MISMATCH " + ",".join(bad))
    summary["roles_ok"] = len(attrs_dest)
    summary["memberships_ok"] = len(memb_dest)
    summary["db_acl_ok"] = len(acl_dest)
    for db in EXPECTED_DBS:
        dest_fp = fingerprint_with(lambda d, s: dest_query_lines(container, d, s), db)
        src_fp = snap["fingerprints"][db]
        if dest_fp["sha256"] != src_fp["sha256"]:
            detail = []
            for section in sorted(src_fp["sections"].keys()):
                s_lines = set(src_fp["sections"][section]["lines"])
                d_lines = set(dest_fp["sections"][section]["lines"])
                if s_lines != d_lines:
                    detail.append(section + " src_only=" + str(len(s_lines - d_lines)) + " dst_only=" + str(len(d_lines - s_lines)) + " src_ex=" + str(sorted(s_lines - d_lines)[:1]) + " dst_ex=" + str(sorted(d_lines - s_lines)[:1]))
            raise Fail("VERIFY_SCHEMA_MISMATCH " + db + " " + " ; ".join(detail)[:2400])
        summary["schema_ok"].append(db)
        print("schema ok " + db + " sha256=" + dest_fp["sha256"][:12], flush=True)
    for db in EXPECTED_DBS:
        src_counts = snap["counts"][db]
        dst_counts = dest_counts(container, db)
        keys = sorted(set(src_counts.keys()) | set(dst_counts.keys()))
        mismatched = []
        for key in keys:
            summary["compared_tables"] += 1
            if src_counts.get(key) == dst_counts.get(key):
                summary["matched_tables"] += 1
            else:
                mismatched.append(key)
        if mismatched:
            recount = source_counts(src, bins, db, classes=mismatched) if not strict else {}
            for key in mismatched:
                label = db + " " + key[0] + "." + key[1]
                a = src_counts.get(key)
                b = recount.get(key)
                c = dst_counts.get(key)
                if strict:
                    summary["count_fail"].append({"db": db, "table": key[0] + "." + key[1], "snapshot": a, "dest": c})
                elif c is not None and a is not None and b is not None and min(a, b) <= c <= max(a, b):
                    summary["count_drift"].append({"db": db, "table": key[0] + "." + key[1], "snapshot": a, "recount": b, "dest": c})
                    print("count-drift " + label + " snapshot=" + str(a) + " recount=" + str(b) + " dest=" + str(c), flush=True)
                else:
                    summary["count_fail"].append({"db": db, "table": key[0] + "." + key[1], "snapshot": a, "recount": b, "dest": c})
    if summary["count_fail"]:
        first = summary["count_fail"][0]
        raise Fail("VERIFY_COUNTS_MISMATCH count=" + str(len(summary["count_fail"])) + " first=" + json.dumps(first))
    return summary


def is_devdest_ref(value):
    for part in str(value or "").replace("\\", "/").split("/"):
        ref = part.strip().lstrip("/")
        if ref == DEVDEST_PROJECT or ref.startswith(DEVDEST_PROJECT + "-") or ref.startswith(DEVDEST_PROJECT + "_"):
            return True
    return False


def assert_not_devdest_target(info, for_final=False):
    labels = (info.get("Config") or {}).get("Labels") or {}
    if labels.get("com.docker.compose.project") == DEVDEST_PROJECT or is_devdest_ref(info.get("Name")):
        raise Fail("REFUSE_LEASED_DEVDEST_CONTAINER_AS_TARGET " + scrub(info.get("Name") or ""))
    for mount in info.get("Mounts") or []:
        if is_devdest_ref(mount.get("Name")) or is_devdest_ref(mount.get("Source")):
            raise Fail("REFUSE_LEASED_DEVDEST_VOLUME_AS_TARGET " + scrub(mount.get("Name") or mount.get("Source") or ""))
        vol_name = mount.get("Name") or ""
        if mount.get("Type") == "volume" and vol_name:
            vol = inspect_volume(vol_name)
            if vol is not None:
                vlabels = vol.get("Labels") or {}
                if vlabels.get("com.docker.compose.project") == DEVDEST_PROJECT or is_devdest_ref(vol.get("Name")):
                    raise Fail("REFUSE_LEASED_DEVDEST_VOLUME_AS_TARGET " + scrub(vol_name))
                if for_final and vlabels.get("erpx.db39.role") == "rehearsal":
                    raise Fail("REFUSE_REHEARSAL_VOLUME_AS_FINAL_TARGET " + scrub(vol_name))


def validate_final_target(name, start_if_stopped):
    info = inspect_container(name)
    if info is None:
        raise Fail("TARGET_CONTAINER_NOT_FOUND " + scrub(name))
    assert_not_devdest_target(info, for_final=True)
    labels = (info.get("Config") or {}).get("Labels") or {}
    if labels.get("erpx.db39.role") == "rehearsal" or "-rehearsal-postgres-" in str(info.get("Name") or ""):
        raise Fail("REFUSE_REHEARSAL_CONTAINER_AS_FINAL_TARGET")
    digest = IMAGE.split("@", 1)[1] if "@" in IMAGE else ""
    if not digest:
        raise Fail("IMAGE_NOT_PINNED " + scrub(IMAGE))
    image = ((info.get("Config") or {}).get("Image") or "")
    if image != IMAGE:
        raise Fail("TARGET_IMAGE_NOT_PINNED want=" + scrub(IMAGE) + " got=" + scrub(image))
    if (info.get("Image") or "") != digest:
        raise Fail("TARGET_IMAGE_ID_MISMATCH want=" + scrub(digest) + " got=" + scrub(info.get("Image") or ""))
    host = info.get("HostConfig") or {}
    if (host.get("NetworkMode") or "") == "host":
        raise Fail("TARGET_NETWORK_HOST_REFUSED")
    bindings = host.get("PortBindings") or {}
    ports = ((info.get("NetworkSettings") or {}).get("Ports") or {})
    published = sorted(bindings.keys()) + sorted(k for k, v in ports.items() if v)
    if published:
        raise Fail("TARGET_PORTS_PUBLISHED " + scrub(",".join(published)))
    mounts = {}
    for mount in info.get("Mounts") or []:
        mounts[mount.get("Destination")] = mount.get("Name") or mount.get("Source")
    if "/var/lib/postgresql" not in mounts:
        raise Fail("TARGET_DATA_MOUNT_MISSING /var/lib/postgresql")
    if "/run/erpx-secrets" not in mounts:
        raise Fail("TARGET_SECRETS_MOUNT_MISSING /run/erpx-secrets")
    running = bool((info.get("State") or {}).get("Running"))
    if not running:
        if not start_if_stopped:
            raise Fail("TARGET_STOPPED start it first or use final mode")
        docker(["start", name])
    wait_ready(name)
    ok, out, err = docker_ok(["exec", name, "sh", "-c", "test -s /run/erpx-secrets/postgres"])
    if not ok:
        raise Fail("TARGET_POSTGRES_SECRET_FILE_MISSING")
    existing = dest_db_list(name)
    allowlisted_present = [d for d in existing if d in set(EXPECTED_DBS)]
    others = [d for d in existing if d not in set(EXPECTED_DBS) and d not in ("postgres", "template0", "template1")]
    if allowlisted_present or others:
        raise Fail("REFUSE_POPULATED_TARGET allowlisted_present=" + ",".join(allowlisted_present) + " other_databases=" + ",".join(others) + " existing_databases=" + str(len(existing)))
    print("final-target-note existing_databases=" + str(len(existing)) + " allowlisted_present=" + str(len(allowlisted_present)) + " other_databases_preserved=" + str(len(others)), flush=True)
    return {"container": name, "image": image, "data_volume": mounts.get("/var/lib/postgresql"), "existing_dbs": existing, "other_databases_preserved": others}


def make_run_dir(repo, prefix):
    scratch = pathlib.Path(os.environ.get("ERPX_DB39_SCRATCH", "").strip() or (repo / ".scratch/dev/db39-transfer"))
    stamp = datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    run_dir = scratch / (prefix + "-" + stamp)
    run_dir.mkdir(parents=True, exist_ok=False)
    try:
        run_dir.chmod(0o700)
    except OSError:
        pass
    return run_dir


def repo_head(repo):
    try:
        return run_cmd(["git", "-C", str(repo), "rev-parse", "HEAD"], timeout=30).stdout.strip() or "unknown"
    except Exception:
        return "unknown"


def capture_fingerprints(src, bins):
    return {db: fingerprint_with(lambda d, s: source_query_one(src, bins, d, s), db) for db in EXPECTED_DBS}


def capture_counts(src, bins):
    return {db: source_counts(src, bins, db) for db in EXPECTED_DBS}


def strip_fingerprints(fps):
    out = {}
    for db, fp in fps.items():
        out[db] = {"sha256": fp["sha256"], "sections": {name: {"count": sec["count"], "sha256": sec["sha256"]} for name, sec in fp["sections"].items()}}
    return out


VIEW_COLUMNS_SQL = "SELECT c.relkind::text||'|'||n.nspname||'|'||c.relname||'|'||a.attnum||'|'||a.attname FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace JOIN pg_attribute a ON a.attrelid = c.oid WHERE c.relkind IN ('v','m') AND a.attnum > 0 AND NOT a.attisdropped AND n.nspname !~ '^pg_' AND n.nspname <> 'information_schema' ORDER BY n.nspname, c.relname, a.attnum;"


def align_view_columns(container, src, bins):
    for db in EXPECTED_DBS:
        src_groups = {}
        for line in source_query_one(src, bins, db, VIEW_COLUMNS_SQL):
            parts = line.split("|")
            if len(parts) == 5:
                src_groups.setdefault((parts[0], parts[1], parts[2]), []).append(parts[4])
        dst_groups = {}
        for line in dest_query_lines(container, db, VIEW_COLUMNS_SQL):
            parts = line.split("|")
            if len(parts) == 5:
                dst_groups.setdefault((parts[0], parts[1], parts[2]), []).append(parts[4])
        for key in sorted(src_groups.keys()):
            if key not in dst_groups:
                raise Fail("VIEW_MISSING_IN_DEST " + db + " " + key[1] + "." + key[2])
            src_names = src_groups[key]
            dst_names = dst_groups[key]
            if src_names == dst_names:
                continue
            if len(src_names) != len(dst_names):
                raise Fail("VIEW_COLUMN_COUNT_MISMATCH " + db + " " + key[1] + "." + key[2])
            kindword = "VIEW" if key[0] == "v" else "MATERIALIZED VIEW"
            for dst_name, src_name in zip(dst_names, src_names):
                if dst_name == src_name:
                    continue
                dest_psql(container, db, "ALTER " + kindword + " " + qident(key[1]) + "." + qident(key[2]) + " RENAME COLUMN " + qident(dst_name) + " TO " + qident(src_name) + ";")
                print("view column aligned " + db + " " + key[1] + "." + key[2] + " " + dst_name + "->" + src_name, flush=True)


def do_transfer(mode, container, src, bins, repo, run_dir, purge_dumps):
    started = time.time()
    attrs = role_attrs_source(src, bins)
    memberships = memberships_source(src, bins)
    db_acl = db_acl_source(src, bins)
    sizes = sizes_source(src, bins)
    print("phase source-metadata roles=" + str(len(attrs)) + " memberships=" + str(len(memberships)), flush=True)
    fingerprints = capture_fingerprints(src, bins)
    print("phase source-schema-fingerprints dbs=10", flush=True)
    dumps = snapshot_dumps(src, bins, run_dir, sizes)
    counts = capture_counts(src, bins)
    total_tables = sum(len(v) for v in counts.values())
    print("phase source-counts tables=" + str(total_tables), flush=True)
    if mode == "final":
        assert_source_writers_stopped(src, bins)
        validate_final_target(container, start_if_stopped=False)
    apply_roles(container, src, attrs, memberships)
    print("phase dest-roles-applied roles=32", flush=True)
    prepare_databases(container)
    print("phase dest-databases-prepared dbs=10", flush=True)
    pgpass_file, remote_pgpass = prepare_restore_pgpass(container, src, run_dir)
    try:
        for db in sorted(EXPECTED_DBS, key=lambda d: sizes.get(d, 0)):
            t = time.time()
            restore_one(container, db, run_dir / "dumps" / (db + ".dump"), remote_pgpass)
            print("restore ok " + db + " seconds=" + str(round(time.time() - t, 1)), flush=True)
    finally:
        cleanup_restore_pgpass(container, pgpass_file, remote_pgpass)
    align_view_columns(container, src, bins)
    print("phase dest-fidelity-alignment view-columns", flush=True)
    auth_count = auth_tests(container, src, run_dir)
    print("phase dest-auth-tests ok=" + str(auth_count), flush=True)
    snap = {"attrs": attrs, "memberships": memberships, "db_acl": db_acl, "fingerprints": fingerprints, "counts": counts}
    summary = verify_all(container, src, bins, snap, strict=(mode == "final"))
    dumps_purged = False
    if purge_dumps:
        for db in EXPECTED_DBS:
            p = run_dir / "dumps" / (db + ".dump")
            if p.is_file():
                p.unlink()
        dumps_purged = True
    manifest = {
        "mode": mode,
        "container": container,
        "image": IMAGE,
        "pg_client": bins["version"],
        "repo_head": repo_head(repo),
        "started_at": datetime.now(timezone.utc).isoformat(),
        "dbs": {db: {"size_bytes": sizes[db], "dump": dumps[db], "tables": len(counts[db]), "rows_total": sum(counts[db].values()), "schema_sha256": fingerprints[db]["sha256"]} for db in EXPECTED_DBS},
        "fingerprints": strip_fingerprints(fingerprints),
        "verify": summary,
        "auth_ok": auth_count,
        "dumps_purged": dumps_purged,
        "run_dir": str(run_dir),
    }
    (run_dir / "manifest.json").write_text(json.dumps(manifest, indent=2, sort_keys=True) + "\n")
    print(
        "RESULT mode=" + mode + " container=" + container + " dbs=10 schema_ok=10 roles=" + str(summary.get("roles_ok"))
        + " memberships=" + str(summary.get("memberships_ok")) + " db_acl=" + str(summary.get("db_acl_ok"))
        + " tables_compared=" + str(summary["compared_tables"]) + " tables_matched=" + str(summary["matched_tables"])
        + " count_drift=" + str(len(summary["count_drift"])) + " auth=" + str(auth_count)
        + " seconds=" + str(round(time.time() - started, 1)) + " manifest=" + str(run_dir / "manifest.json"),
        flush=True,
    )
    return manifest


def usage():
    lines = [
        "Usage: sh scripts/local/docker-db-transfer.sh contract|inventory|rehearsal|verify|final [options]",
        "  rehearsal [--purge-dumps-after-verify]",
        "  verify [--target-container NAME] [--strict]",
        "  final --target-container NAME --source-writers-stopped  (env ERPX_DB39_FINAL_CONFIRM=YES_RECREATE_TARGET_DEV_DATABASES)",
        "Env: ERPX_DB39_KEY, ERPX_DB39_CONTEXT, ERPX_DB39_SCRATCH, ERPX_PG_BIN (all non-secret)",
    ]
    for line in lines:
        print(line, file=sys.stderr)
    return 2


def parse_opts(args):
    opts = {}
    i = 0
    while i < len(args):
        arg = args[i]
        if arg == "--target-container":
            if i + 1 >= len(args):
                raise Fail("OPT_VALUE_MISSING --target-container")
            opts["target"] = args[i + 1]
            i += 2
        elif arg in ("--purge-dumps-after-verify", "--strict", "--source-writers-stopped"):
            opts[arg[2:]] = True
            i += 1
        else:
            raise Fail("OPT_UNKNOWN " + scrub(arg))
    return opts


def cmd_contract(repo, key):
    names = rehearsal_names(key)
    lines = [
        "mode=local-development-only",
        "source=127.0.0.1:5432 host-postgresql-18 read-only (SELECT + pg_dump as per-db migration owners; counts in REPEATABLE READ READ ONLY)",
        "databases=" + ",".join(EXPECTED_DBS),
        "database_source=.runtime/local-test/config/databases.json (must equal the exact 10-name allowlist; other erpx_dev_* databases are refused by omission)",
        "roles=32 (per-db app/jobs/migration x10 from provisioning.json + erpx_dev_admin + erpx_test_admin from .env.local URLs; passwords in-process only, never argv/logs/Git/images)",
        "memberships=captured from source pg_auth_members for allowlisted roles only, replayed verbatim in destination",
        "destination_image=" + IMAGE,
        "rehearsal_container=" + names["container"],
        "rehearsal_data_volume=" + names["data_volume"] + " (NEW isolated volume)",
        "rehearsal_secrets_volume=" + names["secrets_volume"] + " (NEW; postgres superuser password generated in-volume, mode 600)",
        "rehearsal_network=none published_ports=none (loopback only inside container; no 3000/3001/8080/5432 publishing)",
        "preserved=host databases and writers untouched by rehearsal; devdest postgres volume/container untouched; gateway 3100 and private-api 3197 untouched",
        "final_requires=ERPX_DB39_FINAL_CONFIRM=YES_RECREATE_TARGET_DEV_DATABASES + --target-container + --source-writers-stopped + zero source app/jobs backends rechecked immediately before dest role application; creates only the 10 allowlisted databases in an empty target",
        "final_refuses=leased devdest project " + DEVDEST_PROJECT + " container/volume (compose project label, name or mount, incl. unlabeled *_secrets volume); populated target (any allowlisted or other non-system database present); any published port or host network; any Config.Image/image ID other than pinned " + IMAGE + "; rehearsal container/volume as final target",
        "path_note=granted path scripts/local/dev-container/docker-db-transfer.sh is blocked by the tracked regular file scripts/local/dev-container; this flat sibling path follows scripts/local/docker-web.sh and self-locates the repo root, so a lead move into a future dev-container/ directory keeps working",
        "scratch=" + str(pathlib.Path(os.environ.get("ERPX_DB39_SCRATCH", "").strip() or (repo / ".scratch/dev/db39-transfer"))) + " (private, mode 0700 dirs / 0600 files, git-ignored)",
    ]
    for line in lines:
        print(line)
    return 0


def cmd_inventory(repo, key):
    src = load_source(repo)
    bins = pg_paths()
    print("pg_client=" + bins["version"])
    print("source=127.0.0.1:5432")
    attrs = role_attrs_source(src, bins)
    memberships = memberships_source(src, bins)
    db_acl = db_acl_source(src, bins)
    print("roles=32 memberships=" + str(len(memberships)))
    for role in ("erpx_dev_admin", "erpx_test_admin"):
        a = attrs[role]
        print("role " + role + " super=" + a["rolsuper"] + " createdb=" + a["rolcreatedb"] + " createrole=" + a["rolcreaterole"] + " login=" + a["rolcanlogin"] + " replication=" + a["rolreplication"] + " bypassrls=" + a["rolbypassrls"] + " connlimit=" + a["rolconnlimit"] + " config=" + str(len(a["config"])))
    sizes = sizes_source(src, bins)
    for db in EXPECTED_DBS:
        kinds = source_query_one(src, bins, db, "SELECT relkind::text||'|'||count(*)::text FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname !~ '^pg_' AND n.nspname <> 'information_schema' GROUP BY c.relkind ORDER BY 1;")
        exts = source_query_one(src, bins, db, "SELECT extname||'@'||extversion||' owner='||pg_get_userbyid(extowner) FROM pg_extension ORDER BY 1;")
        print("db " + db + " owner=" + (db + "_migration") + " size_bytes=" + str(sizes[db]) + " classes=" + ";".join(kinds) + " extensions=" + ";".join(exts))
        print("datacl " + db + " " + db_acl[db])
    rows, total = writers_active(src, bins)
    print("source_app_jobs_backends=" + str(total))
    for r in rows:
        print("writers " + "|".join(r))
    names = rehearsal_names(key)
    print("rehearsal_container=" + names["container"] + " present=" + str(inspect_container(names["container"]) is not None).lower())
    print("rehearsal_data_volume=" + names["data_volume"] + " present=" + str(inspect_volume(names["data_volume"]) is not None).lower())
    print("rehearsal_secrets_volume=" + names["secrets_volume"] + " present=" + str(inspect_volume(names["secrets_volume"]) is not None).lower())
    print("devdest_postgres_present=" + str(inspect_container("erpx-devdest-erpx-3595247530-arm64-dest-postgres-1") is not None).lower())
    print("foundation_workspace_present=" + str(inspect_container("erpx-foundation-erpx-3595247530-arm64-workspace-1") is not None).lower())
    print("hostname_note=source is macOS loopback; this script runs on the host and drives destination containers via docker --context " + docker_ctx())
    return 0


def main(argv):
    if len(argv) < 1:
        return usage()
    cmd = argv[0]
    if cmd not in ("contract", "inventory", "rehearsal", "verify", "final"):
        return usage()
    repo = find_repo()
    key = validate_key(os.environ.get("ERPX_DB39_KEY", "").strip() or "erpx-3595247530-arm64-db39")
    opts = parse_opts(argv[1:])
    if cmd == "contract":
        if opts:
            raise Fail("CONTRACT_TAKES_NO_OPTIONS")
        return cmd_contract(repo, key)
    src = load_source(repo)
    bins = pg_paths()
    if cmd == "inventory":
        if opts:
            raise Fail("INVENTORY_TAKES_NO_OPTIONS")
        return cmd_inventory(repo, key)
    if cmd == "rehearsal":
        allowed = {"purge-dumps-after-verify"}
        if set(opts.keys()) - allowed:
            raise Fail("REHEARSAL_OPT_UNKNOWN")
        names = ensure_rehearsal_container(key)
        run_dir = make_run_dir(repo, "rehearsal")
        print("run_dir=" + str(run_dir), flush=True)
        do_transfer("rehearsal", names["container"], src, bins, repo, run_dir, purge_dumps=bool(opts.get("purge-dumps-after-verify")))
        return 0
    if cmd == "verify":
        strict = bool(opts.get("strict"))
        target = opts.get("target", "")
        if target:
            info = inspect_container(target)
            if info is None:
                raise Fail("TARGET_CONTAINER_NOT_FOUND " + scrub(target))
            assert_not_devdest_target(info)
            if not (info.get("State") or {}).get("Running"):
                raise Fail("TARGET_STOPPED start it first")
        else:
            names = rehearsal_names(key)
            target = names["container"]
            info = inspect_container(target)
            if info is None:
                raise Fail("RUN_REHEARSAL_FIRST " + target)
            labels = (info.get("Config") or {}).get("Labels") or {}
            if labels.get("erpx.db39.role") != "rehearsal" or labels.get("erpx.db39.key") != key:
                raise Fail("REHEARSAL_CONTAINER_LABEL_MISMATCH")
            if (info.get("HostConfig") or {}).get("NetworkMode") != "none" or (info.get("HostConfig") or {}).get("PortBindings"):
                raise Fail("REHEARSAL_CONTAINER_NETWORK_OR_PORTS_INVALID")
            wait_ready(target)
        run_dir = make_run_dir(repo, "verify")
        print("run_dir=" + str(run_dir), flush=True)
        attrs = role_attrs_source(src, bins)
        memberships = memberships_source(src, bins)
        db_acl = db_acl_source(src, bins)
        fingerprints = capture_fingerprints(src, bins)
        counts = capture_counts(src, bins)
        auth_count = auth_tests(target, src, run_dir)
        snap = {"attrs": attrs, "memberships": memberships, "db_acl": db_acl, "fingerprints": fingerprints, "counts": counts}
        summary = verify_all(target, src, bins, snap, strict=strict)
        print("RESULT mode=verify container=" + target + " schema_ok=10 roles=" + str(summary.get("roles_ok")) + " tables_compared=" + str(summary["compared_tables"]) + " tables_matched=" + str(summary["matched_tables"]) + " count_drift=" + str(len(summary["count_drift"])) + " auth=" + str(auth_count), flush=True)
        return 0
    if cmd == "final":
        target = opts.get("target", "")
        if not target:
            raise Fail("FINAL_TARGET_REQUIRED --target-container NAME")
        if not opts.get("source-writers-stopped"):
            raise Fail("FINAL_ATTESTATION_REQUIRED --source-writers-stopped")
        if os.environ.get("ERPX_DB39_FINAL_CONFIRM", "").strip() != "YES_RECREATE_TARGET_DEV_DATABASES":
            raise Fail("FINAL_CONFIRM_REQUIRED env ERPX_DB39_FINAL_CONFIRM=YES_RECREATE_TARGET_DEV_DATABASES")
        assert_source_writers_stopped(src, bins)
        if set(opts.keys()) - {"target", "source-writers-stopped"}:
            raise Fail("FINAL_OPT_UNKNOWN")
        validate_final_target(target, start_if_stopped=True)
        run_dir = make_run_dir(repo, "final")
        print("run_dir=" + str(run_dir), flush=True)
        do_transfer("final", target, src, bins, repo, run_dir, purge_dumps=False)
        print("NEXT after final: point container consumers at 127.0.0.1:5432 in the target network namespace with the unchanged host manifests; cut gateway/private-api/jobs per lead sequence; keep host stack as rollback until verified", flush=True)
        return 0
    return usage()


if __name__ == "__main__":
    try:
        sys.exit(main(sys.argv[1:]))
    except Fail as exc:
        print("FAIL " + scrub(str(exc)), file=sys.stderr)
        sys.exit(1)
    except subprocess.TimeoutExpired as exc:
        print("FAIL TIMEOUT " + scrub(str(exc)), file=sys.stderr)
        sys.exit(1)
    except BrokenPipeError:
        sys.exit(1)
    except Exception as exc:
        print("FAIL UNEXPECTED " + type(exc).__name__ + " " + scrub(str(exc))[:500], file=sys.stderr)
        sys.exit(1)
ERPX_DB39_PY
