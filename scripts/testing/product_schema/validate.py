#!/usr/bin/env python3
import argparse
import json
import re
import sys
from pathlib import Path

_HERE = str(Path(__file__).resolve().parent)
if _HERE not in sys.path:
    sys.path.insert(0, _HERE)
try:
    from sql_access import access_modes
except Exception:
    access_modes = None
if not callable(access_modes):
    access_modes = None

KEYS = {"source", "symbol", "table", "access", "boundary", "migration"}
MODES = ("read", "write")
BNDS = ("files", "external", "unresolved")
TABLE_RE = re.compile(r"^[a-z_][a-z0-9_]*\Z")
SYM_RE = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*\Z")
QSYM_RE = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*::[A-Za-z_][A-Za-z0-9_]*\Z")
RAW_RE = re.compile(r'(b?r)(#+)"|(b?r)"')
CHAR_RE = re.compile(r"'(?:\\.|[^'\\\n])'")


def lit(t, i):
    n = len(t)
    if i >= n:
        return None
    prev = i > 0 and (t[i - 1].isalnum() or t[i - 1] == "_")
    if t[i] == "'" and not prev:
        m = CHAR_RE.match(t, i)
        return (m.end(), None) if m else None
    if prev:
        return None
    m = RAW_RE.match(t, i)
    if m:
        h = m.group(2) or ""
        c = t.find('"' + h, m.end())
        if c < 0:
            return (n, t[m.end():])
        return (c + 1 + len(h), t[m.end():c])
    j = i + 1 if t[i] == "b" and i + 1 < n and t[i + 1] == '"' else i
    if j < n and t[j] == '"':
        k = j + 1
        while k < n:
            if t[k] == "\\":
                k += 2
            elif t[k] == '"':
                return (k + 1, t[j + 1:k])
            else:
                k += 1
        return (n, t[j + 1:])
    return None


def clean(t):
    out = list(t)
    i = 0
    n = len(t)
    while i < n:
        two = t[i:i + 2]
        if two == "//":
            e = t.find("\n", i)
            e = n if e < 0 else e
            for k in range(i, e):
                out[k] = " "
            i = e
            continue
        if two == "/*":
            d = 1
            j = i + 2
            while j < n and d:
                if t[j:j + 2] == "/*":
                    d += 1
                    j += 2
                elif t[j:j + 2] == "*/":
                    d -= 1
                    j += 2
                else:
                    j += 1
            for k in range(i, j):
                if out[k] != "\n":
                    out[k] = " "
            i = j
            continue
        r = lit(t, i)
        i = r[0] if r else i + 1
    return "".join(out)


def _lits(t):
    out = []
    i = 0
    while i < len(t):
        r = lit(t, i)
        if r:
            out.append((i, r[0]))
            i = r[0]
            continue
        i += 1
    return out


def _scrub(t, sym):
    m = sym.rsplit("::", 1)[-1] if isinstance(sym, str) else ""
    t = clean(t)
    if not m:
        return t
    pat = re.compile(r"\bfn\s+" + re.escape(m) + r"\b|\b(?:const|static)\s+" + re.escape(m) + r"\b")
    out = list(t)
    for a, b in _lits(t):
        if pat.search(t[a:b]):
            for k in range(a, b):
                if out[k] != "\n":
                    out[k] = " "
    return "".join(out)


def body(t, i):
    d = 0
    j = i
    while j < len(t):
        r = lit(t, j)
        if r:
            j = r[0]
            continue
        if t[j] == "{":
            d += 1
        elif t[j] == "}":
            d -= 1
            if d == 0:
                return t[i + 1:j]
        j += 1
    return t[i + 1:]


def scopes(t, sym):
    out = []
    e = re.escape(sym)
    ls = _lits(t)
    for m in re.finditer(r"\bfn\s+" + e + r"\b", t):
        if any(a <= m.start() < b for a, b in ls):
            continue
        j = m.end()
        pd = 0
        pos = None
        while j < len(t):
            r = lit(t, j)
            if r:
                j = r[0]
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
            out.append(body(t, pos))
    for m in re.finditer(r"\b(?:const|static)\s+" + e + r"\b", t):
        if any(a <= m.start() < b for a, b in ls):
            continue
        j = m.end()
        d = 0
        while j < len(t):
            r = lit(t, j)
            if r:
                j = r[0]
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


def strip_sql(s):
    out = list(s)
    i = 0
    n = len(s)
    while i < n:
        if s[i:i + 2] == "--":
            e = s.find("\n", i)
            e = n if e < 0 else e
            for k in range(i, e):
                out[k] = " "
            i = e
            continue
        if s[i:i + 2] == "/*":
            d = 1
            j = i + 2
            while j < n and d:
                if s[j:j + 2] == "/*":
                    d += 1
                    j += 2
                elif s[j:j + 2] == "*/":
                    d -= 1
                    j += 2
                else:
                    j += 1
            for k in range(i, j):
                if out[k] != "\n":
                    out[k] = " "
            i = j
            continue
        if s[i] == "'":
            j = i + 1
            esc = i > 0 and s[i - 1] in "Ee" and (i < 2 or not (s[i - 2].isalnum() or s[i - 2] in "_$"))
            while j < n:
                if esc and s[j] == "\\":
                    j += 2
                    continue
                if s[j] == "'":
                    if j + 1 < n and s[j + 1] == "'":
                        j += 2
                        continue
                    j += 1
                    break
                j += 1
            for k in range(i, min(j, n)):
                if out[k] != "\n":
                    out[k] = " "
            i = j
            continue
        if s[i] == '"':
            j = i + 1
            while j < n:
                if s[j] == '"':
                    if j + 1 < n and s[j + 1] == '"':
                        j += 2
                        continue
                    j += 1
                    break
                j += 1
            if any(c.isspace() for c in s[i:j]):
                for k in range(i, min(j, n)):
                    if out[k] != "\n":
                        out[k] = " "
            i = j
            continue
        if s[i] == "$":
            m = re.match(r"\$[A-Za-z_][A-Za-z0-9_]*\$|\$\$", s[i:])
            if m:
                tag = m.group(0)
                e = s.find(tag, i + len(tag))
                j = n if e < 0 else e + len(tag)
                for k in range(i, j):
                    if out[k] != "\n":
                        out[k] = " "
                i = j
                continue
        i += 1
    return "".join(out)


def creates(s, table):
    s = strip_sql(s)
    pat = re.compile(
        r"\bCREATE\s+TABLE\s+"
        r"(?:IF\s+NOT\s+EXISTS\s+)?"
        r'((?:"[^"]+"|[A-Za-z_][A-Za-z0-9_$]*)(?:\s*\.\s*(?:"[^"]+"|[A-Za-z_][A-Za-z0-9_$]*))?)'
        r"\s*(?:\(|AS\b)",
        re.I,
    )
    for m in pat.finditer(s):
        vals = [
            t[1:-1] if t.startswith('"') else t.lower()
            for t in re.findall(r'"[^"]+"|[A-Za-z_][A-Za-z0-9_$]*', m.group(1))
        ]
        if len(vals) == 2 and vals[0] != "public":
            continue
        if vals and vals[-1] == table:
            return True
    return False


def _linked(p):
    p = Path(p)
    if p.is_absolute():
        cur = Path(p.anchor)
        parts = p.parts[1:]
    else:
        cur = Path()
        parts = p.parts
    for part in parts:
        cur = cur / part
        if cur.is_symlink():
            return True
    return False


def _below(root, rel):
    p = Path(root)
    for part in Path(rel).parts:
        p = p / part
        if p.is_symlink():
            return True
    return False


def rpath(root, rel, suf):
    if not isinstance(rel, str) or not rel or rel != rel.strip() or "\\" in rel or "\x00" in rel:
        return None
    p = Path(rel)
    if p.is_absolute() or p.suffix != suf or ".." in p.parts:
        return None
    if _below(root, p):
        return None
    f = (root / p).resolve()
    return f if f.is_relative_to(root) else None


def hook(pairs):
    d = {}
    for k, v in pairs:
        if k in d:
            raise ValueError("duplicate key " + k)
        d[k] = v
    return d


def _inc(t, sym):
    spans = []
    dep = [0] * (len(t) + 1)
    cur = 0
    i = 0
    while i < len(t):
        r = lit(t, i)
        if r:
            for k in range(i, r[0]):
                dep[k] = cur
            spans.append((i, r[0]))
            i = r[0]
            continue
        dep[i] = cur
        if t[i] == "{":
            cur += 1
        elif t[i] == "}" and cur:
            cur -= 1
        i += 1
    pat = re.compile(r"\bconst\s+" + re.escape(sym) + r"\s*:\s*[^=;]+?=\s*include_str!\s*\(")
    hits = []
    for m in pat.finditer(t):
        s = m.start()
        if dep[s] != 0 or any(a <= s < b for a, b in spans):
            continue
        hits.append(m)
    if not hits:
        return (False, None)
    if len(hits) > 1:
        return (True, None)
    j = hits[0].end()
    while j < len(t) and t[j].isspace():
        j += 1
    r = lit(t, j)
    if r is None or r[1] is None:
        return (True, None)
    k = r[0]
    while k < len(t) and t[k].isspace():
        k += 1
    if k >= len(t) or t[k] != ")":
        return (True, None)
    k += 1
    while k < len(t) and t[k].isspace():
        k += 1
    if k >= len(t) or t[k] != ";":
        return (True, None)
    return (True, r[1])


def _sib(sp, name):
    if (
        not isinstance(name, str)
        or not name
        or name != name.strip()
        or "\\" in name
        or "\x00" in name
        or any(ord(c) < 32 for c in name)
    ):
        return None
    p = Path(name)
    if p.is_absolute() or p.suffix != ".json" or len(p.parts) != 1:
        return None
    if _linked(sp):
        return None
    d = Path(sp).parent
    c = d / p.name
    if _linked(c) or not c.is_file():
        return None
    r = c.resolve()
    return r if r.parent == d.resolve() else None


def included_sql_path(source_path, symbol):
    if not isinstance(symbol, str) or not SYM_RE.match(symbol):
        return None
    try:
        sp = Path(source_path)
    except (TypeError, ValueError):
        return None
    if _linked(sp) or not sp.is_file():
        return None
    try:
        t = clean(sp.read_text(encoding="utf-8"))
    except (OSError, UnicodeDecodeError):
        return None
    found, name = _inc(t, symbol)
    if not found or name is None:
        return None
    return _sib(sp, name)


def _imap(sp, sym, t):
    found, name = _inc(t, sym)
    if not found:
        return (False, None, None)
    p = _sib(sp, name) if name is not None else None
    if p is None:
        return (True, None, "included SQL path invalid, missing or symlinked for symbol " + sym)
    try:
        data = json.loads(p.read_text(encoding="utf-8"), object_pairs_hook=hook)
    except (OSError, UnicodeDecodeError, ValueError) as x:
        return (True, None, "included SQL unreadable: " + str(x))
    if not isinstance(data, dict) or not data or any(not isinstance(v, str) for v in data.values()):
        return (True, None, "included SQL map must be a non-empty object of strings")
    return (True, data, None)


def _imodes(am, mp, tbl):
    out = set()
    for sql in mp.values():
        n = 1
        while '"' + "#" * n in sql:
            n += 1
        h = "#" * n
        src = 'fn __included_sql() { r' + h + '"' + sql + '"' + h + " }"
        got = am(_scrub(src, "__included_sql"), "__included_sql", tbl)
        if not isinstance(got, (set, frozenset, list, tuple)) or not all(
            isinstance(m, str) for m in got
        ):
            raise ValueError("invalid result " + repr(got))
        out |= {m.lower() for m in got}
    return out


def main(argv=None):
    ap = argparse.ArgumentParser(prog="validate.py")
    ap.add_argument("--root", default=None)
    ap.add_argument("--cutover", action="store_true")
    a = ap.parse_args(sys.argv[1:] if argv is None else argv)
    root = Path(a.root).resolve() if a.root else Path(__file__).resolve().parents[3]
    inv = root / "scripts/testing/product_schema/files"
    errs = []
    blocks = []
    seen = {}
    txt = {}
    raw = {}
    amod = {}
    mig = {}
    sco = {}
    crt = {}
    incm = {}
    nfiles = 0
    nrows = 0
    if not root.is_dir():
        errs.append("root not a directory: " + str(root))
    elif not inv.is_dir():
        errs.append("inventory directory missing: " + str(inv))
    elif _below(root, inv.relative_to(root)):
        errs.append("inventory directory contains a symlink component: " + str(inv))
    elif not inv.resolve().is_relative_to(root):
        errs.append("inventory directory escapes root: " + str(inv))
    else:
        names = sorted(p.name for p in inv.iterdir() if p.name.endswith(".json"))
        if not names:
            errs.append("no pilot inventory files in " + str(inv))
        invd = inv.resolve()
        for name in names:
            ep = inv / name
            if ep.is_symlink() or not ep.is_file() or ep.resolve().parent != invd:
                errs.append(name + ": inventory entry must be a regular non-symlink file in the inventory directory")
                continue
            nfiles += 1
            fp = ep.resolve()
            if not fp.is_relative_to(root):
                errs.append(name + ": inventory escapes root")
                continue
            try:
                data = json.loads(fp.read_text(encoding="utf-8"), object_pairs_hook=hook)
            except (OSError, UnicodeDecodeError, ValueError) as x:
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
                ks = set(row)
                if ks != KEYS:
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
                if not SYM_RE.match(sym) and not QSYM_RE.match(sym):
                    errs.append(tag + ": symbol must be a bare identifier or Type::method")
                    continue
                if not TABLE_RE.match(tbl):
                    errs.append(tag + ": table must be bare lower-case")
                    continue
                key = (src, sym, tbl, acc)
                if key in seen:
                    errs.append(tag + ": duplicate row key, first seen at " + seen[key])
                else:
                    seen[key] = tag
                scps = None
                sp = rpath(root, src, ".rs")
                if sp is None:
                    errs.append(tag + ": unsafe or invalid source path: " + src)
                elif not sp.is_file():
                    errs.append(tag + ": source file missing: " + src)
                else:
                    if sp not in txt:
                        try:
                            raw[sp] = sp.read_text(encoding="utf-8")
                            txt[sp] = clean(raw[sp])
                        except (OSError, UnicodeDecodeError) as x:
                            raw[sp] = None
                            txt[sp] = None
                            errs.append(tag + ": source unreadable: " + str(x))
                    if txt[sp] is not None:
                        sk = (sp, sym)
                        if sk not in sco:
                            sco[sk] = scopes(txt[sp], sym.split("::", 1)[1] if "::" in sym else sym)
                        scps = sco[sk]
                        if not scps:
                            errs.append(tag + ": symbol not defined in source: " + sym)
                            scps = None
                        elif access_modes is None:
                            errs.append(tag + ": sql access parser unavailable; failing closed")
                        else:
                            ak = (sp, sym, tbl)
                            if ak not in amod:
                                ik = (sp, sym)
                                if ik not in incm:
                                    incm[ik] = (False, None, None) if "::" in sym else _imap(sp, sym, txt[sp])
                                found, im, ierr = incm[ik]
                                try:
                                    if found and ierr is None:
                                        amod[ak] = (_imodes(access_modes, im, tbl), None)
                                    elif found:
                                        amod[ak] = (None, ierr)
                                    else:
                                        got = access_modes(_scrub(raw[sp], sym), sym, tbl)
                                        if isinstance(got, (set, frozenset, list, tuple)) and all(
                                            isinstance(m, str) for m in got
                                        ):
                                            amod[ak] = ({m.lower() for m in got}, None)
                                        else:
                                            amod[ak] = (None, "invalid result " + repr(got))
                                except Exception as x:
                                    amod[ak] = (None, type(x).__name__ + ": " + str(x))
                            modes, perr = amod[ak]
                            if perr is not None:
                                errs.append(tag + ": sql access evidence unavailable: " + perr)
                            elif modes & {"unverified", "unknown", "ambiguous", "dynamic"}:
                                blocks.append(
                                    tag + ": " + src + " " + sym + " " + tbl + " " + acc + " unverified"
                                )
                            elif modes - {"read", "write"}:
                                errs.append(
                                    tag + ": sql access parser returned unknown mode for table " + tbl + " in symbol " + sym
                                )
                            elif acc not in modes:
                                errs.append(
                                    tag + ": no " + acc + " evidence for table " + tbl + " in symbol " + sym + ": " + src
                                )
                if bnd == "files" and mg is None:
                    errs.append(tag + ": files boundary requires a migration path")
                elif bnd == "unresolved" and mg is not None:
                    errs.append(tag + ": unresolved boundary requires null migration")
                elif mg is not None:
                    mp = rpath(root, mg, ".sql")
                    if mp is None:
                        errs.append(tag + ": unsafe or invalid migration path: " + mg)
                    elif not mp.is_file():
                        errs.append(tag + ": migration file missing: " + mg)
                    else:
                        if mp not in mig:
                            try:
                                mig[mp] = mp.read_text(encoding="utf-8")
                            except (OSError, UnicodeDecodeError) as x:
                                mig[mp] = None
                                errs.append(tag + ": migration unreadable: " + str(x))
                        if mig[mp] is not None:
                            ck = (mp, tbl)
                            if ck not in crt:
                                crt[ck] = creates(mig[mp], tbl)
                            if not crt[ck]:
                                errs.append(tag + ": migration does not create table " + tbl + ": " + mg)
                if bnd in ("external", "unresolved"):
                    blocks.append(tag + ": " + src + " " + sym + " " + tbl + " " + acc + " " + bnd)
    for e in errs:
        print("error: " + e)
    for b in blocks:
        print("blocker: " + b)
    print("scope: pilot files/*.json inventory only; full coverage not claimed")
    print(
        "summary: files=" + str(nfiles) + " rows=" + str(nrows)
        + " errors=" + str(len(errs)) + " blockers=" + str(len(blocks))
        + " mode=" + ("cutover" if a.cutover else "pilot")
    )
    return 1 if errs or (a.cutover and blocks) else 0


if __name__ == "__main__":
    raise SystemExit(main())
