#!/usr/bin/env python3
import argparse
import hashlib
import ipaddress
import json
import os
import re
import shutil
import socket
import stat
import subprocess
import sys
from pathlib import Path

CKEYS = {"kind", "source", "target", "name"}
IKEYS = {"source", "symbol", "table", "access", "boundary", "migration"}
KINDS = ("table", "fk", "view")
MODES = ("read", "write")
BNDS = ("files", "external", "unresolved")
NAME_RE = re.compile(r"^[a-z_][a-z0-9_]*\Z")
IDENT_RE = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*\Z")
SYM_RE = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*(?:::[A-Za-z_][A-Za-z0-9_]*)?\Z")
INC_RE = re.compile(r'include_str!\s*\(\s*"((?:\\.|[^"\\])*)"\s*\)')
RAW_RE = re.compile(r'b?r(#+)"|b?r"')
CHR_RE = re.compile(r"'(?:\\.|[^'\\\n])'")


def hook(pairs):
    d = {}
    for k, v in pairs:
        if k in d:
            raise ValueError("duplicate key " + k)
        d[k] = v
    return d


def rel_ok(rel, suf):
    if not isinstance(rel, str) or not rel or rel != rel.strip() or "\\" in rel or "\x00" in rel:
        return False
    p = Path(rel)
    return not (p.is_absolute() or p.suffix != suf or ".." in p.parts)


def owner(src):
    p = src.split("/")
    if len(p) >= 3 and p[0] == "modules" and p[1]:
        return p[1]
    return None


def view_deps(edges, tables):
    out = {}
    errs = []
    for v in sorted(edges):
        bases = set()
        seen = set()
        path = []
        cyc = []

        def go(x):
            if x in path:
                if not cyc:
                    cyc.append(path[path.index(x):] + [x])
                return
            if x in seen:
                return
            seen.add(x)
            path.append(x)
            for t in edges.get(x, ()):
                if t in tables:
                    bases.add(t)
                elif t in edges:
                    go(t)
            path.pop()

        go(v)
        if cyc:
            errs.append("view " + v + ": dependency cycle " + " -> ".join(cyc[0]))
        out[v] = bases
    return out, errs


def _reg(p):
    try:
        return stat.S_ISREG(os.stat(p).st_mode)
    except OSError:
        return False


def _sha(b):
    return hashlib.sha256(b).hexdigest() if b is not None else None


def _chks():
    base = Path(__file__).resolve().parent
    out = {}
    for nm in ("catalog.py", "validate.py", "sql_access.py", "catalog.sql"):
        v = None
        rp = (base / nm).resolve()
        if rp.parent == base and _reg(rp):
            try:
                v = hashlib.sha256(rp.read_bytes()).hexdigest()
            except OSError:
                v = None
        out["chk:" + nm] = v
    return out


def _unesc(s):
    if "\\" not in s:
        return s
    try:
        return bytes(s, "utf-8").decode("unicode_escape")
    except (UnicodeDecodeError, ValueError):
        return None


def _sib(a):
    if not a or "\\" in a or "\x00" in a:
        return None
    p = Path(a)
    if p.is_absolute() or len(p.parts) != 1 or p.suffix not in (".json", ".sql"):
        return None
    return p.name


def _skip(t, i):
    if t[i] == "'" and not (i > 0 and (t[i - 1].isalnum() or t[i - 1] in "_'")):
        m = CHR_RE.match(t, i)
        return m.end() if m else i + 1
    if i > 0 and (t[i - 1].isalnum() or t[i - 1] == "_"):
        return i + 1
    m = RAW_RE.match(t, i)
    if m:
        h = m.group(1) or ""
        c = t.find('"' + h, m.end())
        return len(t) if c < 0 else c + 1 + len(h)
    j = i + 1 if t[i] == "b" and i + 1 < len(t) and t[i + 1] == '"' else i
    if j < len(t) and t[j] == '"':
        k = j + 1
        while k < len(t):
            if t[k] == "\\":
                k += 2
            elif t[k] == '"':
                return k + 1
            else:
                k += 1
        return len(t)
    return i + 1


def _scopes(t, sym):
    out = []
    e = re.escape(sym)
    for m in re.finditer(r"\bfn\s+" + e + r"\b", t):
        j = m.end()
        pd = 0
        pos = None
        while j < len(t):
            nxt = _skip(t, j)
            if nxt > j + 1:
                j = nxt
                continue
            ch = t[j]
            if ch in "([":
                pd += 1
            elif ch in ")]":
                pd -= 1
            elif pd == 0 and ch == "{":
                pos = j
                break
            elif pd == 0 and ch == ";":
                break
            j += 1
        if pos is not None:
            d = 0
            j = pos
            closed = False
            while j < len(t):
                nxt = _skip(t, j)
                if nxt > j + 1:
                    j = nxt
                    continue
                if t[j] == "{":
                    d += 1
                elif t[j] == "}":
                    d -= 1
                    if d == 0:
                        out.append(t[pos + 1:j])
                        closed = True
                        break
                j += 1
            if not closed:
                out.append(t[pos + 1:])
    for m in re.finditer(r"\b(?:const|static)\s+" + e + r"\b", t):
        j = m.end()
        d = 0
        while j < len(t):
            nxt = _skip(t, j)
            if nxt > j + 1:
                j = nxt
                continue
            ch = t[j]
            if ch in "([{":
                d += 1
            elif ch in ")]}":
                d -= 1
            elif ch == ";" and d == 0:
                out.append(t[m.start():j])
                break
            j += 1
    return out


def _direct(t, sym):
    out = []
    for sc in _scopes(t, sym):
        for m in INC_RE.finditer(sc):
            a = _unesc(m.group(1))
            if a:
                out.append(a)
    return out


def _inc_fn():
    import importlib.util
    vp = Path(__file__).resolve().parent / "validate.py"
    if not vp.is_file():
        return None
    try:
        spec = importlib.util.spec_from_file_location("product_schema_validate_inc", vp)
        if spec is None or spec.loader is None:
            return None
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
    except Exception:
        return None
    fn = getattr(mod, "included_sql_path", None)
    return fn if callable(fn) else None


def _helper_incs(root, rows, errs):
    pairs = sorted({(r[1], r[2]) for r in rows})
    fn = _inc_fn()
    if fn is None:
        for src, sym in pairs:
            if not rel_ok(src, ".rs"):
                continue
            p = (root / src).resolve()
            if not p.is_relative_to(root) or not _reg(p):
                continue
            try:
                txt = p.read_text(encoding="utf-8")
            except (OSError, UnicodeDecodeError):
                continue
            for a in _direct(txt, sym):
                if Path(a).suffix == ".sql":
                    errs.append("included file helper unavailable for " + src + " " + sym + ": " + a)
                    break
        return set()
    out = set()
    for src, sym in pairs:
        if not rel_ok(src, ".rs"):
            continue
        sp = root / src
        try:
            got = fn(sp, sym)
        except Exception:
            try:
                got = fn(str(sp), sym)
            except Exception as x:
                errs.append("included sql helper failed for " + src + " " + sym + ": " + str(x))
                continue
        if got is None:
            continue
        if not isinstance(got, (str, Path)):
            errs.append("included sql helper returned invalid result for " + src + " " + sym + ": " + repr(got))
            continue
        gp = Path(got)
        cand = gp if gp.is_absolute() else root / gp
        try:
            rel = cand.relative_to(root).as_posix()
        except ValueError:
            rp = cand.resolve()
            if not rp.is_relative_to(root):
                errs.append("included file escapes root: " + src + " " + sym + ": " + str(got))
                continue
            rel = rp.relative_to(root).as_posix()
        if Path(rel).suffix not in (".json", ".sql"):
            errs.append("included file invalid path: " + src + " " + sym + ": " + str(got))
            continue
        out.add(rel)
    return out


def snap(root, cp, srcs, migs=(), incs=(), chash=None):
    root = Path(root).resolve()
    inv = (root / "scripts/testing/product_schema/files").resolve()
    out = {}
    out["catalog"] = chash
    if cp is not None and _reg(cp):
        try:
            out["catalog"] = hashlib.sha256(Path(cp).read_bytes()).hexdigest()
        except OSError:
            pass
    out.update(_chks())
    if not inv.is_relative_to(root) or not inv.is_dir():
        out["inv"] = None
    else:
        try:
            ps = sorted(inv.iterdir())
        except OSError:
            ps = []
            out["inv"] = None
        for p in ps:
            if not p.name.endswith(".json"):
                continue
            rp = p.resolve()
            k = "inv:" + p.name
            if not rp.is_relative_to(root) or not _reg(rp):
                out[k] = None
                continue
            try:
                out[k] = hashlib.sha256(rp.read_bytes()).hexdigest()
            except OSError:
                out[k] = None
    irels = {str(s) for s in incs}
    for s in sorted(srcs):
        v = None
        if rel_ok(s, ".rs"):
            p = (root / s).resolve()
            if p.is_relative_to(root) and _reg(p):
                try:
                    data = p.read_bytes()
                except OSError:
                    data = None
                else:
                    v = hashlib.sha256(data).hexdigest()
                if data is not None:
                    try:
                        txt = data.decode("utf-8")
                    except UnicodeDecodeError:
                        txt = None
                    if txt is not None:
                        for m in INC_RE.finditer(txt):
                            a = _unesc(m.group(1))
                            nm = _sib(a) if a is not None else None
                            if nm:
                                try:
                                    irels.add((p.parent / nm).relative_to(root).as_posix())
                                except ValueError:
                                    pass
        out["src:" + str(s)] = v
    for s in sorted(migs):
        v = None
        if rel_ok(s, ".sql"):
            p = (root / s).resolve()
            if p.is_relative_to(root) and _reg(p):
                try:
                    v = hashlib.sha256(p.read_bytes()).hexdigest()
                except OSError:
                    v = None
        out["mig:" + str(s)] = v
    for s in sorted(irels):
        v = None
        if rel_ok(s, ".sql") or rel_ok(s, ".json"):
            q = root / s
            if not q.is_symlink() and q.resolve() == q and _reg(q):
                try:
                    v = hashlib.sha256(q.read_bytes()).hexdigest()
                except OSError:
                    v = None
        out["inc:" + str(s)] = v
    return out


def run_val(root, errs, vout):
    vp = Path(__file__).resolve().parent / "validate.py"
    if not vp.is_file():
        errs.append("validator missing: " + str(vp))
        return False
    try:
        p = subprocess.run(
            [sys.executable, str(vp), "--root", str(root), "--cutover"],
            capture_output=True, text=True, timeout=120,
        )
    except (OSError, subprocess.SubprocessError) as x:
        errs.append("validator unavailable: " + str(x))
        return False
    lines = (p.stdout or "").splitlines()
    for ln in lines:
        if ln.startswith("error: ") or ln.startswith("blocker: "):
            vout.append(ln)
    sums = [ln for ln in lines if ln.startswith("summary: ")]
    m = None
    if len(sums) == 1:
        m = re.fullmatch(
            r"summary: files=[0-9]+ rows=[0-9]+ errors=([0-9]+) blockers=([0-9]+) mode=cutover",
            sums[0],
        )
    if m is None:
        errs.append("validate.py failed in cutover mode: malformed summary")
        return False
    serr = int(m.group(1))
    sblk = int(m.group(2))
    if serr != sum(1 for ln in lines if ln.startswith("error: ")) or sblk != sum(
        1 for ln in lines if ln.startswith("blocker: ")
    ):
        errs.append("validate.py failed in cutover mode: malformed summary")
        return False
    if serr:
        errs.append("validate.py failed in cutover mode: exit " + str(p.returncode))
        return False
    if p.returncode != (1 if sblk else 0):
        errs.append("validate.py failed in cutover mode: exit " + str(p.returncode))
        return False
    return True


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


def _live():
    base = Path(__file__).resolve().parent
    rp = (base / "catalog.sql").resolve()
    if rp.parent != base or not _reg(rp):
        return None, None, "live catalog generator missing: catalog.sql", None, None
    e = os.environ
    for k in (
        "PGSERVICE", "PGSERVICEFILE", "PGOPTIONS", "PGHOSTADDR", "PGLOADBALANCEHOSTS",
        "PGPASSFILE", "PGSSLMODE", "PGSSLROOTCERT", "PGSSLCERT", "PGSSLKEY", "PGSSLCRL",
        "PGSSLGSSENCRYPTION", "PGGSSENCRYPTION", "PGREQUIREAUTH", "PGREQUIRESSL",
        "PGCHANNELBINDING", "PGTARGETSESSIONATTRS", "PGMINPROTOCOLVERSION",
        "PGMAXPROTOCOLVERSION",
    ):
        if k in e:
            return None, None, "live catalog environment invalid: inherited " + k + " redirect", None, None
    host = e.get("PGHOST", "")
    port = e.get("PGPORT", "")
    db = e.get("PGDATABASE", "")
    usr = e.get("PGUSER", "")
    if host not in ("127.0.0.1", "localhost", "::1"):
        return None, None, "live catalog environment invalid: PGHOST must be explicit loopback", None, None
    if not re.fullmatch(r"(0|[1-9][0-9]*)", port or "") or not 1 <= int(port) <= 65535:
        return None, None, "live catalog environment invalid: PGPORT must be numeric", None, None
    if not re.fullmatch(r"erpx_dev_[a-z_][a-z0-9_]*", db or ""):
        return None, None, "live catalog environment invalid: PGDATABASE must be erpx_dev_*", None, None
    if not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", usr or ""):
        return None, None, "live catalog environment invalid: PGUSER must be explicit", None, None
    if not _loopback(host, int(port)):
        return None, None, "live catalog environment invalid: PGHOST must be explicit loopback", None, None
    psql = shutil.which("psql")
    if psql is None:
        return None, None, "live catalog unavailable: psql not found", None, None
    env = {k: e[k] for k in ("PATH", "LANG", "LC_ALL", "TZ") if k in e}
    if "PGPASSWORD" in e:
        env["PGPASSWORD"] = e["PGPASSWORD"]
    env.update({
        "PGHOST": host,
        "PGHOSTADDR": "::1" if host == "::1" else "127.0.0.1",
        "PGPORT": port,
        "PGDATABASE": db,
        "PGUSER": usr,
        "PGOPTIONS": "-c default_transaction_read_only=on",
    })
    try:
        p = subprocess.run(
            [psql, "-XqAt", "-w", "-v", "ON_ERROR_STOP=1", "-f", str(rp)],
            capture_output=True, stdin=subprocess.DEVNULL, timeout=60, env=env,
        )
    except (OSError, subprocess.SubprocessError):
        return None, None, "live catalog query failed", None, None
    if p.returncode != 0:
        return None, None, "live catalog query failed: psql exit " + str(p.returncode), None, None
    raw = p.stdout or b""
    if len(raw) > 16 * 1024 * 1024:
        return None, None, "live catalog output oversized", None, None
    try:
        text = raw.decode("utf-8")
    except UnicodeDecodeError:
        return None, None, "live catalog output malformed", None, None
    if not text.strip():
        return None, None, "live catalog output empty", None, None
    h = _sha(raw)
    info = (
        "live: database=" + db + " host=" + host + " port=" + port
        + " catalog_sha256=" + str(h)
    )
    return text, h, None, info, (host, port, db, usr)


def main(argv=None):
    ap = argparse.ArgumentParser(prog="catalog.py")
    ap.add_argument("--root", default=None)
    grp = ap.add_mutually_exclusive_group()
    grp.add_argument("--catalog")
    grp.add_argument("--live", action="store_true")
    ap.add_argument("--cutover", action="store_true")
    a = ap.parse_args(sys.argv[1:] if argv is None else argv)
    if a.cutover and not a.live:
        ap.error("--cutover requires --live")
    if a.live and not a.cutover:
        ap.error("--live requires --cutover")
    if not a.catalog and not a.live:
        ap.error("--catalog is required in pilot mode")
    root = Path(a.root).resolve() if a.root else Path(__file__).resolve().parents[3]
    errs = []
    blocks = []
    detail = []
    tables = set()
    fks = []
    edges = {}
    ncat = 0
    cp = Path(a.catalog) if a.catalog else None
    chk0 = _chks()
    cat_hash = None
    text = None
    live_ident = None
    if a.live:
        text, cat_hash, lerr, linfo, lident = _live()
        if lerr:
            errs.append(lerr)
        elif linfo:
            live_ident = lident
            detail.append(linfo)
    elif not cp.is_file():
        errs.append("catalog missing: " + str(cp))
    else:
        try:
            raw = cp.read_bytes()
            cat_hash = _sha(raw)
            text = raw.decode("utf-8")
        except (OSError, UnicodeDecodeError) as x:
            errs.append("catalog unreadable: " + str(x))
            text = None
    if text is not None:
        seen_cat = {}
        for ln, line in enumerate(text.splitlines(), 1):
            tag = "catalog line " + str(ln)
            if not line:
                errs.append(tag + ": empty line")
                continue
            try:
                row = json.loads(line, object_pairs_hook=hook)
            except ValueError as x:
                errs.append(tag + ": invalid JSON: " + str(x))
                continue
            if not isinstance(row, dict):
                errs.append(tag + ": row must be an object")
                continue
            if set(row) != CKEYS:
                errs.append(tag + ": keys must be exactly kind,source,target,name")
                continue
            kind = row["kind"]
            src = row["source"]
            dst = row["target"]
            nm = row["name"]
            bad = False
            for f, v in (("kind", kind), ("source", src), ("target", dst), ("name", nm)):
                if not isinstance(v, str) or not v:
                    errs.append(tag + ": " + f + " must be a non-empty string")
                    bad = True
            if bad:
                continue
            if kind not in KINDS:
                errs.append(tag + ": kind must be table, fk or view")
                continue
            if not NAME_RE.match(src) or not NAME_RE.match(dst):
                errs.append(tag + ": source and target must be bare lower-case")
                continue
            if kind == "table" and not (src == dst == nm):
                errs.append(tag + ": table row requires source=target=name")
                continue
            if kind == "view" and nm != src:
                errs.append(tag + ": view row requires name=source")
                continue
            if kind == "fk" and not IDENT_RE.match(nm):
                errs.append(tag + ": fk name must be a bare identifier")
                continue
            key = (kind, src, dst, nm)
            if key in seen_cat:
                errs.append(tag + ": duplicate catalog row, first seen at line " + str(seen_cat[key]))
                continue
            seen_cat[key] = ln
            ncat += 1
            if kind == "table":
                tables.add(src)
            elif kind == "fk":
                fks.append((src, dst, nm))
            else:
                edges.setdefault(src, []).append(dst)
    cat_clean = not errs
    deps = {}
    if cat_clean:
        for s, d, nm in fks:
            for rel in (s, d):
                if rel not in tables:
                    errs.append("fk " + nm + ": unknown relation " + rel)
        for v in sorted(edges):
            if v in tables:
                errs.append("view " + v + ": source is a declared table")
            for t in edges[v]:
                if t not in tables and t not in edges:
                    errs.append("view " + v + ": unknown relation " + t)
        if not errs:
            deps, derrs = view_deps(edges, tables)
            errs.extend(derrs)
            for v in sorted(deps):
                bases = ",".join(sorted(deps[v])) or "-"
                detail.append("view: " + v + " -> " + bases)
            for s, d, nm in sorted(fks):
                detail.append("fk-out: " + s + " -> " + d + " [" + nm + "]")
            for s, d, nm in sorted(fks, key=lambda r: (r[1], r[0], r[2])):
                detail.append("fk-in: " + d + " <- " + s + " [" + nm + "]")
    inv = root / "scripts/testing/product_schema/files"
    irows = []
    migs = set()
    nfiles = 0
    nrows = 0
    seen_inv = {}
    inv_hashes = {}
    if not root.is_dir():
        errs.append("root not a directory: " + str(root))
    elif not inv.is_dir():
        errs.append("inventory directory missing: " + str(inv))
    elif not inv.resolve().is_relative_to(root):
        errs.append("inventory directory escapes root: " + str(inv))
    else:
        names = sorted(p.name for p in inv.iterdir() if p.name.endswith(".json") and p.is_file())
        if not names:
            errs.append("no pilot inventory files in " + str(inv))
        for name in names:
            nfiles += 1
            fp = (inv / name).resolve()
            if not fp.is_relative_to(root):
                errs.append(name + ": inventory escapes root")
                continue
            try:
                raw = fp.read_bytes()
            except OSError as x:
                errs.append(name + ": unreadable inventory: " + str(x))
                continue
            inv_hashes[name] = _sha(raw)
            try:
                data = json.loads(raw.decode("utf-8"), object_pairs_hook=hook)
            except (UnicodeDecodeError, ValueError) as x:
                errs.append(name + ": unreadable inventory: " + str(x))
                continue
            if not isinstance(data, list):
                errs.append(name + ": top level must be a JSON array")
                continue
            if not data:
                errs.append(name + ": inventory array must not be empty")
                continue
            for idx, row in enumerate(data):
                nrows += 1
                tag = name + "[" + str(idx) + "]"
                if not isinstance(row, dict):
                    errs.append(tag + ": row must be an object")
                    continue
                if set(row) != IKEYS:
                    errs.append(tag + ": keys must be exactly source,symbol,table,access,boundary,migration")
                    continue
                src = row["source"]
                sym = row["symbol"]
                tbl = row["table"]
                acc = row["access"]
                bnd = row["boundary"]
                mg = row["migration"]
                bad = False
                for f, v in (("source", src), ("symbol", sym), ("table", tbl), ("access", acc), ("boundary", bnd)):
                    if not isinstance(v, str) or not v:
                        errs.append(tag + ": " + f + " must be a non-empty string")
                        bad = True
                if bad:
                    continue
                if acc not in MODES:
                    errs.append(tag + ": access must be read or write")
                    continue
                if bnd not in BNDS:
                    errs.append(tag + ": boundary must be files, external or unresolved")
                    continue
                if mg is not None and not isinstance(mg, str):
                    errs.append(tag + ": migration must be a string or null")
                    continue
                if not SYM_RE.match(sym):
                    errs.append(tag + ": symbol must be a bare identifier or Type::method")
                    continue
                if not NAME_RE.match(tbl):
                    errs.append(tag + ": table must be bare lower-case")
                    continue
                if not rel_ok(src, ".rs"):
                    errs.append(tag + ": unsafe or invalid source path: " + src)
                    continue
                if bnd == "files" and mg is None:
                    errs.append(tag + ": files boundary requires a migration path")
                    continue
                if bnd == "unresolved" and mg is not None:
                    errs.append(tag + ": unresolved boundary requires null migration")
                    continue
                if mg is not None and not rel_ok(mg, ".sql"):
                    errs.append(tag + ": unsafe or invalid migration path: " + mg)
                    continue
                key = (src, sym, tbl, acc)
                if key in seen_inv:
                    errs.append(tag + ": duplicate row key, first seen at " + seen_inv[key])
                    continue
                seen_inv[key] = tag
                irows.append((tag, src, sym, tbl, acc, bnd))
                if mg is not None:
                    migs.add(mg)
        if names and nrows == 0 and not errs:
            errs.append("inventory has no rows in " + str(inv))
    if cat_clean and not errs and nrows:
        known = {r[3] for r in irows}
        for t in sorted(known - tables):
            errs.append("inventory table " + t + ": unknown relation")
    if not errs:
        owners_of = {}
        readers_of = {}
        known_owners = set()
        for tag, src, sym, tbl, acc, bnd in irows:
            o = owner(src)
            if o is not None:
                known_owners.add(o)
                readers_of.setdefault(tbl, set()).add(o)
                if bnd == "files":
                    owners_of.setdefault(tbl, set()).add(o)
            if bnd in ("external", "unresolved"):
                blocks.append(tag + ": " + src + " " + sym + " " + tbl + " " + acc + " " + bnd)
        for t in sorted(tables):
            ow = owners_of.get(t, set())
            if len(ow) > 1:
                blocks.append("table " + t + ": ownership conflict owners " + ",".join(sorted(ow)))
            elif not ow:
                if t not in readers_of and all(r[3] != t for r in irows):
                    blocks.append("table " + t + ": missing inventory evidence")
                else:
                    blocks.append("table " + t + ": unknown owner")
            if any(owner(r[1]) is None for r in irows if r[3] == t):
                blocks.append("table " + t + ": unknown owner")
        for s, d, nm in sorted(fks):
            so = owners_of.get(s, set())
            do = owners_of.get(d, set())
            if len(so) == 1 and len(do) == 1 and so != do:
                blocks.append(
                    "fk " + s + " -> " + d + " [" + nm + "]: "
                    + next(iter(so)) + " -> " + next(iter(do)) + " external"
                )
            elif not so or not do:
                blocks.append("fk " + s + " -> " + d + " [" + nm + "]: unknown owner")
        for v in sorted(deps):
            spans = set()
            for t in deps[v]:
                spans.update(owners_of.get(t, set()))
                if not owners_of.get(t):
                    blocks.append("view " + v + ": depends on " + t + " with unknown owner")
            if len(spans) > 1:
                blocks.append("view " + v + ": spans owners " + ",".join(sorted(spans)))
        for t in sorted(owners_of):
            ow = owners_of[t]
            rd = readers_of.get(t, set()) - ow
            vw = sorted(v for v in deps if t in deps[v])
            detail.append(
                "shared: " + t + " owner=" + ",".join(sorted(ow))
                + " readers=" + (",".join(sorted(rd)) or "-")
                + " views=" + (",".join(vw) or "-")
            )
        nowners = len(known_owners)
    else:
        nowners = len({o for r in irows if (o := owner(r[1])) is not None})
    vout = []
    if a.cutover:
        srcs = {r[1] for r in irows}
        hincs = _helper_incs(root, irows, errs)
        bef = snap(root, cp, srcs, migs, hincs, cat_hash)
        exp_inv = {"inv:" + n: h for n, h in inv_hashes.items()}
        if bef.get("catalog") != cat_hash:
            errs.append("catalog changed during validation")
        if {k: v for k, v in bef.items() if k.startswith("inv:")} != exp_inv:
            errs.append("inventory changed during validation")
        if {k: bef.get(k) for k in chk0} != chk0:
            errs.append("checker changed during validation")
        run_val(root, errs, vout)
        if a.live and cat_hash is not None:
            text2, hash2, lerr2, linfo2, lident2 = _live()
            if lerr2 or hash2 != cat_hash or text2 != text or lident2 != live_ident:
                errs.append("catalog changed during validation")
        aft = snap(root, cp, srcs, migs, hincs, cat_hash)
        if bef != aft:
            ch = {k for k in bef.keys() | aft.keys() if bef.get(k) != aft.get(k)}
            if any(k.startswith("src:") for k in ch):
                errs.append("source changed during validation")
            if any(k.startswith("mig:") for k in ch):
                errs.append("migration changed during validation")
            if any(k.startswith("inc:") for k in ch):
                errs.append("included file changed during validation")
            if any(k == "catalog" for k in ch):
                errs.append("catalog changed during validation")
            if any(k.startswith("inv") for k in ch):
                errs.append("inventory changed during validation")
            if any(k.startswith("chk:") for k in ch):
                errs.append("checker changed during validation")
        bad = {k for sd in (bef, aft) for k, v in sd.items() if v is None}
        seen = "\n".join(errs + vout)
        for k in sorted(bad):
            if k.startswith("src:"):
                rel = k[4:]
                msg = "source file missing, unreadable or escapes root: " + rel
            elif k.startswith("mig:"):
                rel = k[4:]
                msg = "migration file missing, unreadable or escapes root: " + rel
            elif k.startswith("inc:"):
                rel = k[4:]
                msg = "included file missing, unreadable or escapes root: " + rel
            elif k == "catalog":
                rel = str(cp) if cp is not None else "live catalog"
                msg = "catalog file missing or unreadable: " + rel
            elif k == "inv":
                rel = str(inv)
                msg = "inventory directory missing, unreadable or escapes root: " + rel
            elif k.startswith("chk:"):
                rel = k[4:]
                msg = "checker file missing, unreadable or escapes root: " + rel
            else:
                rel = k[4:]
                msg = "inventory file missing, unreadable or escapes root: " + rel
            if rel not in seen:
                errs.append(msg)
    for ln in vout:
        if ln.startswith("blocker: "):
            blocks.append(ln[len("blocker: "):])
    vout = [ln for ln in vout if not ln.startswith("blocker: ")]
    nerr = len(errs) + sum(1 for ln in vout if ln.startswith("error: "))
    blocks = sorted(set(blocks))
    for d in detail:
        print(d)
    for ln in vout:
        print(ln)
    for e in errs:
        print("error: " + e)
    for b in blocks:
        print("blocker: " + b)
    print("scope: catalog + pilot files/*.json inventory evidence only; validate.py remains the source/migration checker")
    print(
        "summary: catalog=" + str(ncat) + " tables=" + str(len(tables))
        + " views=" + str(len(edges)) + " fks=" + str(len(fks))
        + " inventories=" + str(nfiles) + " rows=" + str(nrows)
        + " owners=" + str(nowners)
        + " errors=" + str(nerr) + " blockers=" + str(len(blocks))
        + " mode=" + ("cutover" if a.cutover else "pilot")
    )
    return 1 if errs or (a.cutover and blocks) else 0


if __name__ == "__main__":
    raise SystemExit(main())
