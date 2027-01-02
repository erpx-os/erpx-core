import re

_ID = re.compile(r"[A-Za-z_][A-Za-z0-9_]*")
_NUM = re.compile(r"[0-9][0-9_]*(?:\.[0-9_]+)?(?:[eE][+-]?[0-9]+)?")
_CH = re.compile(r"'(?:\\.|[^'\\\n])'")
_RAWQ = re.compile(r"(?:b?r)(#+)\"")
_DYN = "\x01"
_MAC = ("format", "format_args", "concat")
_Q = {"query", "query_scalar", "query_as", "query_unchecked", "query_unchecked_scalar", "execute", "fetch_one", "fetch_all", "fetch_optional", "prepare", "statement", "sql"}
_TERM = {"where", "group", "having", "order", "limit", "offset", "window", "returning", "set", "values", "fetch", "for", "union", "except", "intersect"}


def _dec(s):
    out = []
    i = 0
    n = len(s)
    mp = {"n": "\n", "t": "\t", "r": "\r", "0": "\0", "\\": "\\", '"': '"', "'": "'"}
    while i < n:
        c = s[i]
        if c != "\\" or i + 1 >= n:
            out.append(c)
            i += 1
            continue
        d = s[i + 1]
        if d == "\n":
            i += 2
            while i < n and s[i] in " \t":
                i += 1
            continue
        if d == "\r":
            i += 2
            if i < n and s[i] == "\n":
                i += 1
            while i < n and s[i] in " \t":
                i += 1
            continue
        if d in mp:
            out.append(mp[d])
            i += 2
            continue
        if d == "x":
            h = s[i + 2:i + 4]
            try:
                out.append(chr(int(h, 16)))
                i += 2 + len(h)
            except Exception:
                out.append("x")
                i += 2
            continue
        if d == "u" and i + 2 < n and s[i + 2] == "{":
            e = s.find("}", i + 3)
            if e >= 0:
                try:
                    out.append(chr(int(s[i + 3:e], 16)))
                except Exception:
                    out.append(" ")
                i = e + 1
                continue
        out.append(d)
        i += 2
    return "".join(out)


def _lit2(t, i):
    n = len(t)
    if i >= n:
        return None
    if t[i] == "'" and not (i > 0 and (t[i - 1].isalnum() or t[i - 1] == "_")):
        m = _CH.match(t, i)
        return (m.end(), None) if m else None
    if i > 0 and (t[i - 1].isalnum() or t[i - 1] == "_"):
        return None
    m = _RAWQ.match(t, i)
    if m:
        h = m.group(1)
        c = t.find('"' + h, m.end())
        if c < 0:
            return (n, t[m.end():])
        return (c + 1 + len(h), t[m.end():c])
    if t.startswith('br"', i) or t.startswith('r"', i):
        st = i + (2 if t[i] == "b" else 1) + 1
        c = t.find('"', st)
        if c < 0:
            return (n, t[st:])
        return (c + 1, t[st:c])
    j = i + 1 if t[i] == "b" and i + 1 < n and t[i + 1] == '"' else i
    if j < n and t[j] == '"':
        k = j + 1
        raw = []
        while k < n:
            if t[k] == "\\":
                raw.append(t[k:k + 2])
                k += 2
                continue
            if t[k] == '"':
                return (k + 1, _dec("".join(raw)))
            raw.append(t[k])
            k += 1
        return (n, _dec("".join(raw)))
    return None


def _lit(t, i):
    r = _lit2(t, i)
    if r is None:
        return None
    return (r[0], r[1])


def _clean(t):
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
        r = _lit2(t, i)
        i = r[0] if r else i + 1
    return "".join(out)


try:
    from .validate import clean as _vc, lit as _vl
except Exception:
    _vc = None
    _vl = None
    try:
        import importlib.util
        from pathlib import Path
        _p = Path(__file__).resolve().parent / "validate.py"
        _sp = importlib.util.spec_from_file_location("_ps_validate", _p)
        _md = importlib.util.module_from_spec(_sp)
        _sp.loader.exec_module(_md)
        _vc = _md.clean
        _vl = _md.lit
    except Exception:
        pass
if _vc is not None:
    _clean = _vc
if _vl is not None:
    _lit = _vl


def _mbrace(t, i):
    d = 0
    j = i
    n = len(t)
    while j < n:
        r = _lit(t, j)
        if r:
            j = r[0]
            continue
        if t[j] == "{":
            d += 1
        elif t[j] == "}":
            d -= 1
            if d == 0:
                return j
        j += 1
    return n


def _lits(t):
    out = []
    i = 0
    while i < len(t):
        r = _lit(t, i)
        if r:
            out.append((i, r[0]))
            i = r[0]
            continue
        i += 1
    return out


def _fn_spans(t, sym=None):
    out = []
    lits = _lits(t)
    pat = r"\bfn\s+" + (re.escape(sym) if sym else r"[A-Za-z_][A-Za-z0-9_]*") + r"\b"
    for m in re.finditer(pat, t):
        if any(a <= m.start() < b for a, b in lits):
            continue
        j = m.end()
        pd = 0
        pos = None
        while j < len(t):
            r = _lit(t, j)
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
            e = _mbrace(t, pos)
            out.append((m.start(), pos + 1, e, e + 1 if e < len(t) else e))
    return out


def _symbol_scopes(t, sym):
    out = []
    lits = _lits(t)
    for fs, bs, be, fe in _fn_spans(t, sym):
        out.append({"kind": "fn", "start": fs, "end": fe, "bstart": bs, "bend": be, "text": t[bs:be]})
    e = re.escape(sym)
    for m in re.finditer(r"\b(?:const|static)\s+" + e + r"\s*:", t):
        if any(a <= m.start() < b for a, b in lits):
            continue
        j = m.end()
        d = 0
        semi = None
        while j < len(t):
            r = _lit(t, j)
            if r:
                j = r[0]
                continue
            ch = t[j]
            if ch in "([{":
                d += 1
            elif ch in ")]}":
                d -= 1
            elif ch == ";" and d == 0:
                semi = j
                break
            j += 1
        if semi is not None:
            out.append({"kind": "const", "start": m.start(), "end": semi + 1, "bstart": m.start(), "bend": semi, "text": t[m.start():semi]})
    return out


def _impls(t):
    out = []
    lits = _lits(t)
    for m in re.finditer(r"\bimpl\b", t):
        if any(a <= m.start() < b for a, b in lits):
            continue
        j = m.end()
        ad = 0
        pd = 0
        op = None
        while j < len(t):
            r = _lit(t, j)
            if r:
                j = r[0]
                continue
            ch = t[j]
            if ch in "([":
                pd += 1
            elif ch in ")]":
                pd = pd - 1 if pd else 0
            elif pd == 0 and ch == "<":
                ad += 1
            elif pd == 0 and ch == ">" and ad and t[j - 1] not in "-=":
                ad -= 1
            elif ch == "{":
                if ad == 0 and pd == 0:
                    op = j
                    break
                e = _mbrace(t, j)
                j = e + 1 if e < len(t) else len(t)
                continue
            elif ch == ";" and ad == 0 and pd == 0:
                break
            j += 1
        if op is None:
            continue
        hdr = t[m.end():op]
        typ = None
        trait = False
        hd = 0
        i = 0
        while i < len(hdr):
            r = _lit(hdr, i)
            if r:
                i = r[0]
                continue
            mm = _ID.match(hdr, i)
            if mm:
                w = mm.group(0)
                if hd == 0:
                    if w == "for":
                        trait = True
                        break
                    if w == "where":
                        break
                    typ = w
                i = mm.end()
                continue
            if hdr[i] == "<":
                hd += 1
            elif hdr[i] == ">" and hd and hdr[i - 1] not in "-=":
                hd -= 1
            i += 1
        if not trait and typ is not None:
            out.append((typ, op, _mbrace(t, op)))
    return out


def _qscopes(t, typ, meth):
    blks = [(op, cl) for (ty, op, cl) in _impls(t) if ty == typ]
    if not blks:
        return []
    out = []
    for fs, bs, be, fe in _fn_spans(t, meth):
        for op, cl in blks:
            if not (op <= fs < cl):
                continue
            d = 0
            j = op
            while j < fs:
                r = _lit(t, j)
                if r:
                    j = r[0]
                    continue
                if t[j] == "{":
                    d += 1
                elif t[j] == "}":
                    d -= 1
                j += 1
            if d == 1:
                out.append({"kind": "fn", "start": fs, "end": fe, "bstart": bs, "bend": be, "text": t[bs:be]})
                break
    return out


def _const_defs(t, spans):
    defs = []
    lits = _lits(t)
    blocks = []
    bstk = []
    bi = 0
    while bi < len(t):
        r = _lit(t, bi)
        if r:
            bi = r[0]
            continue
        if t[bi] == "{":
            bstk.append(bi)
        elif t[bi] == "}" and bstk:
            blocks.append((bstk.pop(), bi))
        bi += 1

    def blk(pos):
        cand = [b for b in blocks if b[0] < pos < b[1]]
        return min(cand, key=lambda b: b[1] - b[0]) if cand else None

    for m in re.finditer(r"\b(?:const|static)\s+([A-Za-z_][A-Za-z0-9_]*)\s*:", t):
        if any(a <= m.start() < b for a, b in lits):
            continue
        name = m.group(1)
        j = m.end()
        d = 0
        eq = None
        while j < len(t):
            r = _lit(t, j)
            if r:
                j = r[0]
                continue
            ch = t[j]
            if ch in "([{":
                d += 1
            elif ch in ")]}":
                d -= 1
            elif d == 0 and ch == "=":
                eq = j
                break
            elif d == 0 and ch == ";":
                break
            j += 1
        inside = any(bs <= m.start() < be for (_, bs, be, _) in spans)
        if eq is None:
            defs.append({"name": name, "init": None, "istart": None, "start": m.start(), "inside": inside, "block": blk(m.start())})
            continue
        k = eq + 1
        d = 0
        semi = None
        while k < len(t):
            r = _lit(t, k)
            if r:
                k = r[0]
                continue
            ch = t[k]
            if ch in "([{":
                d += 1
            elif ch in ")]}":
                if d == 0:
                    break
                d -= 1
            elif ch == ";" and d == 0:
                semi = k
                break
            k += 1
        defs.append({"name": name, "init": t[eq + 1:semi if semi is not None else len(t)], "istart": eq + 1, "start": m.start(), "inside": inside, "block": blk(m.start())})
    return defs


def _imports(t):
    out = {}
    glob = []
    lits = _lits(t)
    blocks = []
    bstk = []
    bi = 0
    while bi < len(t):
        r = _lit(t, bi)
        if r:
            bi = r[0]
            continue
        if t[bi] == "{":
            bstk.append(bi)
        elif t[bi] == "}" and bstk:
            blocks.append((bstk.pop(), bi))
        bi += 1

    def blk(pos):
        cand = [b for b in blocks if b[0] < pos < b[1]]
        return min(cand, key=lambda b: b[1] - b[0]) if cand else None

    def bind(seg, at):
        seg = seg.strip()
        if not seg:
            return
        e = (at, blk(at))
        if seg == "*":
            glob.append(e)
            return
        mm = re.match(r"^(.*?)\s+as\s+([A-Za-z_][A-Za-z0-9_]*)$", seg, re.S)
        if mm:
            out.setdefault(mm.group(2), []).append(e)
            return
        parts = [p.strip() for p in seg.split("::") if p.strip()]
        if not parts:
            return
        last = parts[-1]
        if last == "*":
            glob.append(e)
        elif last == "self":
            if len(parts) > 1:
                out.setdefault(parts[-2], []).append(e)
        else:
            out.setdefault(last, []).append(e)

    for m in re.finditer(r"\buse\s+([^;]+);", t):
        if any(a <= m.start() < b for a, b in lits):
            continue
        for it in _split_top(m.group(1)):
            it = it.strip()
            if not it:
                continue
            if "{" in it:
                pre, rest = it.split("{", 1)
                for sub in _split_top(rest.rsplit("}", 1)[0]):
                    bind(pre + sub, m.start())
            else:
                bind(it, m.start())
    return out, glob


def _rtoks(t):
    out = []
    i = 0
    n = len(t)
    while i < n:
        c = t[i]
        if c.isspace():
            i += 1
            continue
        r = _lit2(t, i)
        if r:
            if r[1] is not None:
                out.append(("str", r[1], i, r[0]))
            i = r[0]
            continue
        if c == "_" or c.isalpha():
            m = _ID.match(t, i)
            if m:
                out.append(("ident", m.group(0), i, m.end()))
                i = m.end()
                continue
        if c.isdigit():
            m = _NUM.match(t, i)
            out.append(("num", m.group(0), i, m.end()))
            i = m.end()
            continue
        out.append(("punct", c, i, i + 1))
        i += 1
    return out


def _mtok(toks, i):
    d = 0
    j = i
    while j < len(toks):
        v = toks[j][1]
        if v == "(":
            d += 1
        elif v == ")":
            d -= 1
            if d == 0:
                return j
        j += 1
    return len(toks)


def _mparen(t, i):
    d = 0
    j = i
    while j < len(t):
        r = _lit2(t, j)
        if r:
            j = r[0]
            continue
        if t[j] == "(":
            d += 1
        elif t[j] == ")":
            d -= 1
            if d == 0:
                return j
        j += 1
    return len(t)


def _split_top(text):
    args = []
    start = 0
    d = 0
    i = 0
    while i < len(text):
        r = _lit2(text, i)
        if r:
            i = r[0]
            continue
        ch = text[i]
        if ch in "([{":
            d += 1
        elif ch in ")]}":
            d -= 1
        elif ch == "," and d == 0:
            args.append(text[start:i])
            start = i + 1
        i += 1
    args.append(text[start:])
    return args


def _join(segs):
    out = ""
    for s in segs:
        if not s:
            continue
        if out and (out[-1].isalnum() or out[-1] == "_") and (s[0].isalnum() or s[0] == "_"):
            out += " "
        out += s
    return out


def _pick(ctx, name, span, use=None):
    cand = None
    isloc = False
    starts = (ctx.get("imp") or {}).get(name) or ()
    gstarts = ctx.get("gimp") or ()

    def imported(u):
        if not name[:1].isupper():
            return None
        if u is None:
            if starts:
                return "exact"
            return "glob" if gstarts else None

        def live(es):
            for s, b in es:
                if b is None or b[0] < u < b[1]:
                    return True
            return False

        if live(starts):
            return "exact"
        return "glob" if live(gstarts) else None

    def shadowed(u):
        k = imported(u)
        return k == "exact" or (k == "glob" and not ctx["glob"].get(name))

    if span is not None:
        loc = [d for d in ctx["by"].get(name, ()) if span[0] <= d["start"] < span[1]]
        if use is not None:
            enc = [d for d in loc if d.get("block") and d["block"][0] < use < d["block"][1]]
            if enc:
                ms = min(d["block"][1] - d["block"][0] for d in enc)
                cand = [d for d in enc if d["block"][1] - d["block"][0] == ms]
                isloc = True
            elif shadowed(use):
                return ("amb", True)
        elif loc:
            glob = ctx["glob"].get(name) or []
            if (glob or imported(None)) and {d["init"] for d in loc} != {d["init"] for d in glob}:
                direct = (span[0] - 1, span[1])
                if any(d.get("block") != direct for d in loc):
                    return ("amb", True)
            cand = loc
            isloc = True
        elif shadowed(None):
            return ("amb", True)
    elif shadowed(use):
        return ("amb", True)
    if cand is None:
        cand = ctx["glob"].get(name) or []
    if not cand:
        return (None, False)
    if len(set(d["init"] for d in cand)) > 1:
        return ("amb", isloc)
    return (cand[0], isloc)


def _resolve(ctx, name, seen, span, use=None):
    if name in seen:
        return ("", False, True)
    d, isloc = _pick(ctx, name, span, use)
    if d is None or d == "amb":
        return ("", False, True)
    if d["init"] is None:
        return ("", False, True)
    return _expand(ctx, d["init"], seen | {name}, span if isloc else None, False, frozenset(), d.get("istart"))


def _expand(ctx, text, seen, span, value, bound=frozenset(), base=None):
    segs = []
    ok = True
    hard = False
    i = 0
    n = len(text)
    while i < n:
        r = _lit2(text, i)
        if r:
            if r[1] is not None:
                segs.append(r[1])
            i = r[0]
            continue
        c = text[i]
        if c == "_" or c.isalpha():
            m = _ID.match(text, i)
            if not m:
                i += 1
                continue
            word = m.group(0)
            j = m.end()
            k = j
            while k < n and text[k].isspace():
                k += 1
            if word in _MAC and k < n and text[k] == "!":
                kk = k + 1
                while kk < n and text[kk].isspace():
                    kk += 1
                if kk < n and text[kk] == "(":
                    e = _mparen(text, kk)
                    txt, ok2, hd2 = _macro(ctx, word, text[kk + 1:e], seen, span, bound, base + kk + 1 if base is not None else None)
                    segs.append(txt)
                    ok = ok and ok2
                    hard = hard or hd2
                    i = e + 1 if e < n else n
                    continue
            parts = [word]
            kk = j
            while True:
                p = kk
                while p < n and text[p].isspace():
                    p += 1
                if text.startswith("::", p):
                    q = p + 2
                    while q < n and text[q].isspace():
                        q += 1
                    mm = _ID.match(text, q)
                    if mm:
                        parts.append(mm.group(0))
                        kk = mm.end()
                        continue
                break
            p = i - 1
            while p >= 0 and text[p].isspace():
                p -= 1
            pch = text[p] if p >= 0 else ""
            q = kk
            while q < n and text[q].isspace():
                q += 1
            nch = text[q] if q < n else ""
            if len(parts) > 1 or pch in ".:" or nch == ".":
                segs.append(_DYN)
                ok = False
                hard = True
            elif word in bound:
                segs.append(_DYN)
                ok = False
                if word in ctx["by"] and word[0].isupper():
                    hard = True
            else:
                last = parts[-1]
                d, _loc = _pick(ctx, last, span, base + i if base is not None else None)
                if isinstance(d, dict):
                    txt, ok2, hd2 = _resolve(ctx, last, seen, span, base + i if base is not None else None)
                    segs.append(txt)
                    ok = ok and ok2
                    hard = hard or hd2
                elif d == "amb":
                    segs.append(_DYN)
                    ok = False
                    hard = True
                elif value:
                    segs.append(_DYN)
                    ok = False
                    if last in ctx["by"] and last[0].isupper():
                        hard = True
            i = kk
            continue
        i += 1
    return (_join(segs), ok, hard)


def _value(ctx, expr, seen, span, bound=frozenset(), base=None):
    s = expr.strip()
    lead = len(expr) - len(expr.lstrip()) if base is not None else 0
    if not s:
        return (_DYN, False, False)
    lit = _lit2(s, 0)
    if lit and lit[1] is not None and s[lit[0]:].strip() == "":
        return (lit[1], True, False)
    if re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", s):
        if s in bound:
            return (_DYN, False, bool(s in ctx["by"] and s[0].isupper()))
        d, _loc = _pick(ctx, s, span, base + lead if base is not None else None)
        if isinstance(d, dict):
            return _resolve(ctx, s, seen, span, base + lead if base is not None else None)
        if d == "amb":
            return (_DYN, False, True)
        return (_DYN, False, bool(s in ctx["by"] and s[0].isupper()))
    if re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*(?:::[A-Za-z_][A-Za-z0-9_]*)+", s):
        return (_DYN, False, True)
    txt, ok, hard = _expand(ctx, s, seen, span, True, bound, base + lead if base is not None else None)
    if not txt.strip():
        return (_DYN, False, hard)
    return (txt, ok, hard)


def _macro(ctx, name, inner, seen, span, bound=frozenset(), base=None):
    if not inner.strip():
        return ("", True, False)
    args = _split_top(inner)
    abs_ = []
    pos = 0
    for a in args:
        abs_.append(base + pos + len(a) - len(a.lstrip()) if base is not None else None)
        pos += len(a) + 1
    if name == "concat":
        segs = []
        ok = True
        hard = False
        for a, ab in zip(args, abs_):
            if not a.strip():
                continue
            txt, ok2, hd2 = _value(ctx, a, seen, span, bound, ab)
            segs.append(txt)
            ok = ok and ok2
            hard = hard or hd2
        return (_join(segs), ok, hard)
    ok = True
    hard = False
    traw = args[0].strip()
    lit = _lit2(traw, 0) if traw else None
    if lit and lit[1] is not None and traw[lit[0]:].strip() == "":
        tmpl = lit[1]
    else:
        tmpl, ok, hard = _value(ctx, traw, seen, span, bound, abs_[0])
    named = {}
    posv = []
    for a, ab in zip(args[1:], abs_[1:]):
        s = a.strip()
        mm = re.match(r"([A-Za-z_][A-Za-z0-9_]*)\s*=(?!=)\s*(.*)\Z", s, re.S)
        if mm:
            named[mm.group(1)] = (mm.group(2), ab + mm.start(2) if ab is not None else None)
        else:
            posv.append((a, ab))
    out = []
    i = 0
    auto = 0
    while i < len(tmpl):
        if tmpl.startswith("{{", i):
            out.append("{")
            i += 2
            continue
        if tmpl.startswith("}}", i):
            out.append("}")
            i += 2
            continue
        if tmpl[i] == "{":
            e = tmpl.find("}", i + 1)
            if e < 0:
                out.append(tmpl[i:])
                break
            ph = tmpl[i + 1:e].split(":", 1)[0].strip()
            eb = None
            if ph == "":
                expr, eb = posv[auto] if auto < len(posv) else (None, None)
                auto += 1
            elif ph.rstrip("?").isdigit():
                idx = int(ph.rstrip("?"))
                expr, eb = posv[idx] if idx < len(posv) else (None, None)
                auto = idx + 1
            else:
                mm = _ID.match(ph)
                bn = mm.group(0) if mm else ph
                expr, eb = named[bn] if bn in named else (bn, None)
            if expr is None:
                out.append(_DYN)
                ok = False
            else:
                txt, ok2, hd2 = _value(ctx, expr, seen, span, bound, eb)
                out.append(txt)
                ok = ok and ok2
                hard = hard or hd2
            i = e + 1
            continue
        out.append(tmpl[i])
        i += 1
    return ("".join(out), ok, hard)


def _subst(s, bind):
    if not bind:
        return s
    out = []
    i = 0
    while i < len(s):
        r = _lit2(s, i)
        if r:
            out.append(s[i:r[0]])
            i = r[0]
            continue
        if s[i] == "_" or s[i].isalpha():
            m = _ID.match(s, i)
            if m:
                w = m.group(0)
                j = i - 1
                while j >= 0 and s[j].isspace():
                    j -= 1
                prev = s[j] if j >= 0 else ""
                k = m.end()
                while k < len(s) and s[k].isspace():
                    k += 1
                nxt = s[k] if k < len(s) else ""
                bad = prev == "." or (prev == ":" and j > 0 and s[j - 1] == ":") or nxt == ":" or (nxt == "=" and s[k:k + 2] not in ("==", "=>"))
                if w in bind and bind[w][0] is not None and not bad:
                    out.append(bind[w][1])
                else:
                    out.append(w)
                i = m.end()
                continue
        out.append(s[i])
        i += 1
    return "".join(out)


def _tsemi(s):
    d = 0
    for kd, val, _st, _en in _rtoks(s):
        if kd != "punct":
            continue
        if val in "([{":
            d += 1
        elif val in ")]}":
            d -= 1
        elif val == ";" and d == 0:
            return True
    return False


def _scrut(ctx, s, bind, span):
    s = s.strip()
    if _ID.fullmatch(s) and s in bind:
        val, raw = bind[s]
        if val is not None:
            return (val, raw)
        lit = _lit2(raw, 0)
        if lit and raw[lit[0]:].strip() == "":
            return (None, raw)
        if raw in ("true", "false") or re.fullmatch(r"[0-9][0-9_]*(?:\.[0-9_]+)?", raw):
            return (None, raw)
        return (None, None)
    lit = _lit2(s, 0)
    if lit and s[lit[0]:].strip() == "":
        return (lit[1], s) if lit[1] is not None else (None, s)
    if s in ("true", "false") or re.fullmatch(r"[0-9][0-9_]*(?:\.[0-9_]+)?", s):
        return (None, s)
    txt, ok, hd = _value(ctx, _subst(s, bind), set(), span)
    if ok and not hd and _DYN not in txt:
        return (txt, txt)
    return (None, None)


def _palt(ctx, pat, sval, sraw, span):
    pat = pat.strip()
    if pat == "_":
        return True
    lit = _lit2(pat, 0)
    if lit and pat[lit[0]:].strip() == "":
        if lit[1] is not None:
            return lit[1] == sval if sval is not None else pat == sraw
        return pat == sraw
    if pat in ("true", "false") or re.fullmatch(r"[0-9][0-9_]*(?:\.[0-9_]+)?", pat):
        return pat == sraw
    if _ID.fullmatch(pat):
        txt, ok, hd = _value(ctx, pat, set(), span)
        if ok and not hd and _DYN not in txt:
            return sval is not None and txt == sval
    return None


def _pmatch(ctx, pat, sval, sraw, span):
    toks = _rtoks(pat)
    d = 0
    cuts = []
    for kd, val, st, en in toks:
        if kd != "punct":
            continue
        if val in "([{":
            d += 1
        elif val in ")]}":
            d -= 1
        elif val == "|" and d == 0:
            if cuts and cuts[-1][1] == st:
                return None
            cuts.append((st, en))
    if not cuts:
        return _palt(ctx, pat, sval, sraw, span)
    alts = []
    prev = 0
    for st, en in cuts:
        alts.append(pat[prev:st])
        prev = en
    alts.append(pat[prev:])
    seen = False
    for a in alts:
        v = _palt(ctx, a, sval, sraw, span)
        if v is None:
            return None
        seen = seen or v
    return seen


def _match(ctx, s, bind, span, seen):
    toks = _rtoks(s)
    if not toks or toks[0][0] != "ident" or toks[0][1] != "match":
        return ([], True)
    d = 0
    op = None
    for kd, val, st, _en in toks[1:]:
        if kd != "punct":
            continue
        if val in "([":
            d += 1
        elif val in ")]":
            d -= 1
        elif val == "{" and d == 0:
            op = st
            break
        elif val == ";" and d == 0:
            return ([], True)
    if op is None:
        return ([], True)
    cl = _mbrace(s, op)
    if cl >= len(s) or s[cl + 1:].strip():
        return ([], True)
    sval, sraw = _scrut(ctx, s[toks[0][3]:op], bind, span)
    if sval is None and sraw is None:
        return ([], True)
    for part in _split_top(s[op + 1:cl]):
        if not part.strip():
            continue
        ptoks = _rtoks(part)
        d = 0
        ai = None
        for idx, (kd, val, st, en) in enumerate(ptoks):
            if kd == "punct" and val in "([{":
                d += 1
                continue
            if kd == "punct" and val in ")]}":
                d -= 1
                continue
            if d == 0 and kd == "ident" and val == "if":
                return ([], True)
            if d == 0 and kd == "punct" and val == "=" and idx + 1 < len(ptoks) and ptoks[idx + 1][1] == ">" and ptoks[idx + 1][2] == en:
                ai = idx
                break
        if ai is None:
            return ([], True)
        v = _pmatch(ctx, part[:ptoks[ai][2]], sval, sraw, span)
        if v is None:
            return ([], True)
        if v:
            return _eval(ctx, part[ptoks[ai + 1][3]:], bind, span, seen)
    return ([], True)


def _eval(ctx, e, bind, span, seen):
    s = e.strip()
    if not s:
        return ([], True)
    if s[0] == "{":
        cl = _mbrace(s, 0)
        if cl == len(s) - 1:
            return _eval(ctx, s[1:cl], bind, span, seen)
        return ([], True)
    if re.match(r"return\b", s):
        rest = s[6:].strip()
        if rest.endswith(";"):
            rest = rest[:-1]
        return _eval(ctx, rest, bind, span, seen)
    if re.match(r"match\b", s):
        return _match(ctx, s, bind, span, seen)
    if _tsemi(s):
        return ([], True)
    txt, ok, hd = _value(ctx, _subst(s, bind), set(), span)
    if hd or not ok or _DYN in txt:
        return ([], True)
    return ([txt], False)


def _params(sig):
    o = sig.find("(")
    if o < 0:
        return None
    c = _mparen(sig, o)
    if c >= len(sig):
        return None
    inner = sig[o + 1:c]
    if not inner.strip():
        return []
    out = []
    for p in _split_top(inner):
        p = p.strip()
        while p.startswith("#["):
            e = p.find("]")
            if e < 0:
                return None
            p = p[e + 1:].strip()
        if not p:
            continue
        head = p
        d = 0
        for kd, val, st, en in _rtoks(p):
            if kd == "punct" and val in "([{":
                d += 1
            elif kd == "punct" and val in ")]}":
                d -= 1
            elif kd == "punct" and val == ":" and d == 0:
                if en < len(p) and p[en] == ":":
                    continue
                if st > 0 and p[st - 1] == ":":
                    continue
                head = p[:st]
                break
        head = re.sub(r"^&+\s*(?:mut\s+)?", "", head.strip()).strip()
        head = re.sub(r"^mut\s+", "", head).strip()
        if head == "self":
            out.append("")
        elif _ID.fullmatch(head):
            out.append(head)
        else:
            out.append(None)
    return out


def _hvals(ctx, name, inner, span, seen):
    free = []
    for fs, bs, be, fe in ctx.get("fn", {}).get(name, []):
        ps = _params(ctx["src"][fs:bs])
        if ps is None or "" in ps:
            continue
        free.append(((fs, bs, be, fe), ps))
    if not free:
        return ([], False)
    if len(free) != 1:
        return ([], True)
    (fs, bs, be, fe), params = free[0]
    if (bs, be) in seen:
        return ([], True)
    args = _split_top(inner) if inner.strip() else []
    if args and not args[-1].strip():
        args.pop()
    if len(args) != len(params):
        return ([], True)
    bind = {}
    for pn, a in zip(params, args):
        if pn is None:
            continue
        txt, ok, hd = _value(ctx, a, set(), span)
        bind[pn] = (txt if ok and not hd and _DYN not in txt else None, a.strip())
    return _eval(ctx, ctx["src"][bs:be], bind, (bs, be), seen | {(bs, be)})


def _path(toks, k):
    last = toks[k][1]
    j = k + 1
    while j + 2 < len(toks) and toks[j][1] == ":" and toks[j + 1][1] == ":" and toks[j + 2][0] == "ident":
        last = toks[j + 2][1]
        j += 3
    return last, j


def _operand(toks, i):
    j = i
    while j < len(toks) and toks[j][0] == "punct" and toks[j][1] in ("&", "*", "-"):
        j += 1
    if j >= len(toks):
        return None
    if toks[j][0] == "str":
        j += 1
    elif toks[j][0] == "ident":
        if j + 2 < len(toks) and toks[j + 1][1] == "!" and toks[j + 2][1] == "(":
            close = _mtok(toks, j + 2)
            j = close + 1 if close < len(toks) else len(toks)
        else:
            j += 1
            while j + 2 < len(toks) and toks[j][1] == ":" and toks[j + 1][1] == ":" and toks[j + 2][0] == "ident":
                j += 3
            if j < len(toks) and toks[j][1] == "(":
                close = _mtok(toks, j)
                j = close + 1 if close < len(toks) else len(toks)
            while j + 1 < len(toks) and toks[j][1] == "." and toks[j + 1][0] == "ident":
                j += 2
                if j < len(toks) and toks[j][1] == "(":
                    close = _mtok(toks, j)
                    j = close + 1 if close < len(toks) else len(toks)
    elif toks[j][1] == "(":
        close = _mtok(toks, j)
        j = close + 1 if close < len(toks) else len(toks)
    else:
        return None
    if j <= i:
        return None
    return (j, toks[i][2], toks[j - 1][3])


def _candidates(ctx, text, span):
    cand = []
    seen = set()
    hard = False

    def add(x):
        if x and x not in seen:
            seen.add(x)
            cand.append(x)

    toks = _rtoks(text)
    bound = set()
    for idx, tk in enumerate(toks):
        if tk[0] == "ident" and tk[1] == "let":
            j = idx + 1
            if j < len(toks) and toks[j][0] == "ident" and toks[j][1] == "mut":
                j += 1
            if j < len(toks) and toks[j][0] == "ident":
                bound.add(toks[j][1])
            elif j < len(toks) and toks[j][1] == "(":
                d = 0
                while j < len(toks):
                    if toks[j][1] == "(":
                        d += 1
                    elif toks[j][1] == ")":
                        d -= 1
                        j += 1
                        if d == 0:
                            break
                        continue
                    elif toks[j][0] == "ident" and not (j + 1 < len(toks) and toks[j + 1][1] == ":" and not (j + 2 < len(toks) and toks[j + 2][1] == ":")):
                        bound.add(toks[j][1])
                    j += 1
    if span is not None:
        done = False
        for spans in ctx.get("fn", {}).values():
            if done:
                break
            for fs, bs, be, fe in spans:
                if bs == span[0] and be == span[1]:
                    ps = _params(ctx["src"][fs:bs])
                    if ps:
                        bound.update(p for p in ps if p)
                    done = True
                    break
    ranges = []
    i = 0
    while i < len(toks):
        if toks[i][0] == "ident" and toks[i][1] in _MAC and i + 2 < len(toks) and toks[i + 1][1] == "!" and toks[i + 2][1] == "(":
            close = _mtok(toks, i + 2)
            end = close + 1 if close < len(toks) else len(toks)
            ranges.append((i, end))
            inner = text[toks[i + 2][3]:toks[close][2] if close < len(toks) else len(text)]
            txt, _ok, hd = _macro(ctx, toks[i][1], inner, set(), span, bound, span[0] + toks[i + 2][3] if span is not None else None)
            add(txt)
            if hd:
                hard = True
            i = end
            continue
        i += 1

    def inmac(k):
        return any(a <= k < b for a, b in ranges)

    def inmac_in(k):
        return any(a < k < b for a, b in ranges)

    chain_str = set()
    done = set()
    for idx, tk in enumerate(toks):
        if tk[0] != "ident":
            continue
        name = tk[1]
        if name in bound or name in done:
            continue
        prev = toks[idx - 1][1] if idx > 0 else ""
        nxt = toks[idx + 1][1] if idx + 1 < len(toks) else ""
        if prev in (".", ":") or nxt in (".", ":"):
            continue
        done.add(name)
        d, _loc = _pick(ctx, name, span, span[0] + tk[2] if span is not None else None)
        if isinstance(d, dict):
            txt, _ok, hd = _resolve(ctx, name, set(), span, span[0] + tk[2] if span is not None else None)
            add(txt)
            if hd:
                hard = hard or hd
        elif d == "amb":
            hard = True
    i = 0
    while i < len(toks):
        if inmac_in(i):
            i += 1
            continue
        op = _operand(toks, i)
        if op is None:
            i += 1
            continue
        ops = [op]
        j = op[0]
        while j + 1 < len(toks) and toks[j][0] == "punct" and toks[j][1] == "+" and not (toks[j + 1][0] == "punct" and toks[j + 1][1] == "="):
            op2 = _operand(toks, j + 1)
            if op2 is None:
                break
            ops.append(op2)
            j = op2[0]
        if len(ops) > 1 and any(toks[k][0] == "str" for k in range(i, j)):
            for k in range(i, j):
                if toks[k][0] == "str":
                    chain_str.add(k)
            segs = []
            for (_e, st, en) in ops:
                txt, _ok, hd = _value(ctx, text[st:en], set(), span, bound, span[0] + st if span is not None else None)
                segs.append(txt)
                if hd:
                    hard = True
            add(_join(segs))
            i = j
            continue
        i += 1
    for idx, tk in enumerate(toks):
        if tk[0] == "str" and not inmac(idx) and idx not in chain_str:
            add(tk[1])
    qnames = set()
    for idx, tk in enumerate(toks):
        if tk[0] != "ident" or tk[1] not in _Q:
            continue
        j = idx + 1
        if j < len(toks) and toks[j][1] == "!":
            j += 1
        while j + 1 < len(toks) and toks[j][1] == ":" and toks[j + 1][1] == ":":
            j += 2
            if j < len(toks) and toks[j][1] == "<":
                d = 0
                while j < len(toks):
                    if toks[j][1] == "<":
                        d += 1
                    elif toks[j][1] == ">":
                        d -= 1
                        j += 1
                        if d == 0:
                            break
                        continue
                    j += 1
            break
        if j >= len(toks) or toks[j][1] != "(":
            continue
        k = j + 1
        while k < len(toks) and toks[k][1] in ("&", "*"):
            k += 1
        while k < len(toks) and toks[k][0] == "ident":
            last, after = _path(toks, k)
            if last == "AssertSqlSafe" and after < len(toks) and toks[after][1] == "(":
                k = after + 1
                while k < len(toks) and toks[k][1] in ("&", "*"):
                    k += 1
                continue
            if after == k + 1 and after < len(toks) and toks[after][1] == "(" and last in ctx.get("fn", {}):
                close = _mtok(toks, after)
                if close >= len(toks):
                    hard = True
                else:
                    vals, hd = _hvals(ctx, last, text[toks[after][3]:toks[close][2]], span, {span} if span else set())
                    for v in vals:
                        add(v)
                    if hd:
                        hard = True
            qnames.add(last)
            break
    for name in qnames:
        if re.fullmatch(r"[A-Z][A-Z0-9_]*", name) and name not in bound:
            d, _loc = _pick(ctx, name, span, span[0] + min((toks[x][2] for x in range(len(toks)) if toks[x][0] == "ident" and toks[x][1] == name), default=0) if span is not None else None)
            if not isinstance(d, dict):
                hard = True
    return cand, hard


def _blank(s):
    out = list(s)
    n = len(s)
    i = 0

    def blk(a, b):
        for k in range(a, b):
            if out[k] != "\n":
                out[k] = " "

    while i < n:
        if s.startswith("--", i):
            e = s.find("\n", i)
            e = n if e < 0 else e
            blk(i, e)
            i = e
            continue
        if s.startswith("/*", i):
            d = 1
            j = i + 2
            while j < n and d:
                if s.startswith("/*", j):
                    d += 1
                    j += 2
                elif s.startswith("*/", j):
                    d -= 1
                    j += 2
                else:
                    j += 1
            blk(i, j)
            i = j
            continue
        if s[i] == "$":
            m = re.match(r"\$[A-Za-z_][A-Za-z0-9_]*\$|\$\$", s[i:])
            if m:
                tag = m.group(0)
                e = s.find(tag, i + len(tag))
                j = n if e < 0 else e + len(tag)
                i = j
                continue
        if s[i] == "'":
            esc = i > 0 and s[i - 1] in "Ee" and (i < 2 or not (s[i - 2].isalnum() or s[i - 2] == "_"))
            j = i + 1
            while j < n:
                if esc and s[j] == "\\" and j + 1 < n:
                    j += 2
                    continue
                if s[j] == "'":
                    if j + 1 < n and s[j + 1] == "'":
                        j += 2
                        continue
                    j += 1
                    break
                j += 1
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
            i = j
            continue
        i += 1
    return "".join(out)


def _sstr(s, i):
    n = len(s)
    if s[i] == "$":
        m = re.match(r"\$[A-Za-z_][A-Za-z0-9_]*\$|\$\$", s[i:])
        if not m:
            return None
        tag = m.group(0)
        e = s.find(tag, i + len(tag))
        if e < 0:
            return (n, s[i + len(tag):])
        return (e + len(tag), s[i + len(tag):e])
    esc = False
    j = i
    if s[i] in "Ee":
        if i + 1 >= n or s[i + 1] != "'":
            return None
        if i > 0 and (s[i - 1].isalnum() or s[i - 1] in "_$"):
            return None
        esc = True
        j = i + 1
    elif s[i] != "'":
        return None
    j += 1
    buf = []
    mp = {"n": "\n", "t": "\t", "r": "\r", "b": "\b", "f": "\f"}
    while j < n:
        c = s[j]
        if esc and c == "\\" and j + 1 < n:
            d = s[j + 1]
            if d == "x":
                h = ""
                k = j + 2
                while k < n and len(h) < 2 and s[k] in "0123456789abcdefABCDEF":
                    h += s[k]
                    k += 1
                if h:
                    buf.append(chr(int(h, 16)))
                    j = k
                    continue
            elif d in "uU":
                w = 4 if d == "u" else 8
                if j + 2 < n and s[j + 2] == "{":
                    e = s.find("}", j + 3)
                    if e >= 0:
                        try:
                            buf.append(chr(int(s[j + 3:e], 16)))
                        except Exception:
                            buf.append(" ")
                        j = e + 1
                        continue
                h = s[j + 2:j + 2 + w]
                if len(h) == w and all(ch in "0123456789abcdefABCDEF" for ch in h):
                    try:
                        buf.append(chr(int(h, 16)))
                    except Exception:
                        buf.append(" ")
                    j += 2 + w
                    continue
            elif d in "01234567":
                h = ""
                k = j + 1
                while k < n and len(h) < 3 and s[k] in "01234567":
                    h += s[k]
                    k += 1
                buf.append(chr(int(h, 8)))
                j = k
                continue
            buf.append(mp.get(d, d))
            j += 2
            continue
        if c == "'":
            if j + 1 < n and s[j + 1] == "'":
                buf.append("'")
                j += 2
                continue
            return (j + 1, "".join(buf))
        buf.append(c)
        j += 1
    return (n, "".join(buf))


def _stoks(s):
    toks = []
    i = 0
    n = len(s)
    while i < n:
        c = s[i]
        if c.isspace():
            i += 1
            continue
        if c == _DYN:
            toks.append(("dyn", c))
            i += 1
            continue
        if c == '"':
            j = i + 1
            buf = []
            closed = False
            while j < n:
                if s[j] == '"':
                    if j + 1 < n and s[j + 1] == '"':
                        buf.append('"')
                        j += 2
                        continue
                    j += 1
                    closed = True
                    break
                buf.append(s[j])
                j += 1
            toks.append(("qident", "".join(buf)) if closed else ("dyn", _DYN))
            i = j
            continue
        if c == "$":
            r = _sstr(s, i)
            if r:
                toks.append(("str", r[1]))
                i = r[0]
                continue
            if i + 1 < n and s[i + 1].isdigit():
                j = i + 1
                while j < n and s[j].isdigit():
                    j += 1
                toks.append(("param", s[i:j]))
                i = j
                continue
        if c == "'" or (c in "Ee" and i + 1 < n and s[i + 1] == "'"):
            r = _sstr(s, i)
            if r:
                toks.append(("str", r[1]))
                i = r[0]
                continue
        if c.isdigit():
            m = re.match(r"[0-9]+(?:\.[0-9]+)?", s[i:])
            toks.append(("num", m.group(0)))
            i += len(m.group(0))
            continue
        if c == "_" or c.isalpha():
            m = re.match(r"[^\W\d][\w$]*", s[i:], re.UNICODE)
            if m:
                toks.append(("ident", m.group(0)))
                i += len(m.group(0))
                continue
        toks.append(("punct", c))
        i += 1
    return toks


def _mkf(ctes, push, for_cte=None):
    return {"ctes": set(ctes), "base": set(ctes), "kind": None, "expect": True, "clause": None, "from_role": "read", "expect_table": False, "role": "read", "with_on": False, "phase": None, "cte_name": None, "recursive": False, "push": push, "for_cte": for_cte, "del_done": False, "ins_pend": False, "merge_pend": False, "copy_pend": False, "copy_done": False, "ddl": None, "saw": False, "temp_pend": False}


def _sql_modes(sql, target):
    toks = _stoks(_blank(sql))
    res = set()
    tev = []
    dev = []
    stack = [_mkf((), "top")]
    temps = set()
    spath_dyn = False
    sp_breaks = []
    for m in re.finditer(r"set_config\s*\(\s*(['\"])search_path\1\s*,\s*(?:(['\"])(.*?)\2|([^\s,()]+))", sql, re.I | re.S):
        if m.group(3) is not None and m.group(3).strip().lower() == "public":
            continue
        sp_breaks.append(len(_stoks(_blank(sql[:m.start()]))))
    sp_breaks.sort()
    stmt_expl = False
    stmt_anz = False
    stmt_anz_done = False
    stmt_prep = False
    expl_next = False
    opt_depth = 0

    def _supp():
        return stmt_prep or (stmt_expl and not stmt_anz)

    def rec(idx, parts, role, fr):
        if _supp():
            return
        if not parts or any(k not in ("ident", "qident") or _DYN in v for k, v in parts):
            return

        def fold(p):
            return p[1] if p[0] == "qident" else p[1].lower()

        if len(parts) == 1:
            name = fold(parts[0])
            if name in fr["ctes"] or name != target:
                return
            if name in temps or spath_dyn:
                dev.append((idx, role))
                return
        elif len(parts) == 2:
            if fold(parts[0]) == "pg_temp":
                temps.add(fold(parts[1]))
                return
            if fold(parts[0]) != "public" or fold(parts[1]) != target:
                return
        elif len(parts) == 3:
            if fold(parts[1]) == "pg_temp":
                temps.add(fold(parts[2]))
            return
        else:
            return
        if role == "lock":
            res.add("read")
            res.add("write")
        else:
            res.add(role)
        tev.append((idx, role))
        fr["saw"] = True

    i = 0
    while i < len(toks):
        f = stack[-1]
        kind, text = toks[i]
        low = text.lower() if kind == "ident" else ""
        while sp_breaks and i >= sp_breaks[0]:
            spath_dyn = True
            sp_breaks.pop(0)
        if expl_next and not (kind == "punct" and text == "("):
            if low in ("analyze", "analyse"):
                stmt_anz = True
                stmt_anz_done = True
                expl_next = False
                i += 1
                continue
            expl_next = False
        if opt_depth > 0 and low in ("analyze", "analyse"):
            j = i + 1
            if j < len(toks) and toks[j] == ("punct", "="):
                j += 1
            val = True
            if j < len(toks):
                k2, t2 = toks[j]
                if k2 == "punct" and t2 in (",", ")"):
                    val = True
                elif k2 == "dyn":
                    val = False
                elif k2 == "str":
                    val = t2.strip().lower() in ("true", "on", "yes", "1")
                elif t2.lower() in ("true", "on", "yes", "1"):
                    val = True
                else:
                    val = False
            if stmt_anz_done:
                stmt_anz = False
            else:
                stmt_anz = val
                stmt_anz_done = True
            i += 1
            continue
        if kind == "str":
            i += 1
            continue
        if kind == "dyn":
            if f["expect_table"]:
                if not _supp():
                    dev.append((i, "write" if f["role"] == "tempcreate" else f["role"]))
            elif f["expect"] and f["push"] != "expr":
                if not _supp():
                    dev.append((i, None))
            if f["expect_table"]:
                f["expect_table"] = False
            i += 1
            continue
        if f["with_on"]:
            ph = f["phase"]
            if ph == "name":
                if low == "recursive":
                    f["recursive"] = True
                    i += 1
                    continue
                if kind in ("ident", "qident"):
                    f["cte_name"] = text if kind == "qident" else low
                    f["phase"] = "post"
                    i += 1
                    continue
                f["with_on"] = False
            elif ph == "post":
                if kind == "punct" and text == "(":
                    stack.append(_mkf(f["ctes"], "cols"))
                    i += 1
                    continue
                if low == "as":
                    f["phase"] = "postas"
                    i += 1
                    continue
                f["with_on"] = False
            elif ph == "postas":
                if low in ("materialized", "not"):
                    i += 1
                    continue
                if kind == "punct" and text == "(":
                    extra = {f["cte_name"]} if f["recursive"] else set()
                    stack.append(_mkf(set(f["ctes"]) | extra, "cte", f["cte_name"]))
                    i += 1
                    continue
                f["with_on"] = False
            elif ph == "after":
                if kind == "punct" and text == ",":
                    f["phase"] = "name"
                    f["cte_name"] = None
                    f["recursive"] = False
                    i += 1
                    continue
                f["with_on"] = False
        if kind == "punct" and text == "(":
            if expl_next:
                opt_depth = 1
                expl_next = False
            elif opt_depth > 0:
                opt_depth += 1
            if f["expect_table"]:
                if f["role"] in ("read", "write"):
                    comps = []
                    jj = i + 1
                    okp = True
                    while jj < len(toks) and toks[jj][0] in ("ident", "qident"):
                        if not comps and toks[jj][0] == "ident" and toks[jj][1].lower() in ("select", "with", "values", "table"):
                            okp = False
                            break
                        comps.append(toks[jj])
                        jj += 1
                        if jj + 1 < len(toks) and toks[jj] == ("punct", ".") and toks[jj + 1][0] in ("ident", "qident"):
                            jj += 1
                            continue
                        break
                    if okp and comps and jj < len(toks) and toks[jj] == ("punct", ")"):
                        rec(i + 1, comps, f["role"], f)
                        f["expect_table"] = False
                        i = jj + 1
                        continue
                f["expect_table"] = False
                pk = "sub"
            elif f["copy_pend"]:
                f["copy_pend"] = False
                pk = "sub"
            elif i > 0 and toks[i - 1][0] == "ident" and toks[i - 1][1].lower() == "exists":
                pk = "sub"
            else:
                pk = "expr"
            stack.append(_mkf(f["ctes"], pk))
            i += 1
            continue
        if kind == "punct" and text == ")":
            if opt_depth > 0:
                opt_depth -= 1
            if len(stack) > 1:
                child = stack.pop()
                par = stack[-1]
                if child["saw"]:
                    par["saw"] = True
                if child["push"] == "cte":
                    par["ctes"].add(child["for_cte"])
                    par["phase"] = "after"
                    par["with_on"] = True
            i += 1
            continue
        if kind == "punct" and text == ",":
            if f["clause"] == "from" and not f["expect_table"]:
                f["expect_table"] = True
                f["role"] = f["from_role"]
            i += 1
            continue
        if kind == "punct" and text == ";":
            stmt_expl = False
            stmt_anz = False
            stmt_anz_done = False
            stmt_prep = False
            expl_next = False
            opt_depth = 0
            f["ctes"] = set(f["base"])
            f["kind"] = None
            f["expect"] = True
            f["clause"] = None
            f["expect_table"] = False
            f["with_on"] = False
            f["phase"] = None
            f["del_done"] = False
            f["ins_pend"] = False
            f["merge_pend"] = False
            f["copy_pend"] = False
            f["copy_done"] = False
            f["ddl"] = None
            f["temp_pend"] = False
            i += 1
            continue
        if f["expect"]:
            if low == "with":
                f["with_on"] = True
                f["phase"] = "name"
                f["recursive"] = False
                i += 1
                continue
            if low == "explain" and len(stack) == 1:
                stmt_expl = True
                stmt_anz = False
                stmt_anz_done = False
                expl_next = True
                opt_depth = 0
                i += 1
                continue
            if low == "prepare" and len(stack) == 1:
                stmt_prep = True
                i += 1
                continue
            if low in ("analyze", "analyse", "union", "except", "intersect"):
                i += 1
                continue
            if low == "select" or low == "values":
                f["kind"] = low
                f["expect"] = False
                i += 1
                continue
            if low == "table":
                f["kind"] = "select"
                f["expect"] = False
                f["expect_table"] = True
                f["role"] = "read"
                f["clause"] = "from"
                f["from_role"] = "read"
                i += 1
                continue
            if low == "insert" or low == "replace":
                f["kind"] = "insert"
                f["expect"] = False
                f["ins_pend"] = True
                i += 1
                continue
            if low == "merge":
                f["kind"] = "merge"
                f["expect"] = False
                f["merge_pend"] = True
                i += 1
                continue
            if low == "update":
                f["kind"] = "update"
                f["expect"] = False
                f["expect_table"] = True
                f["role"] = "write"
                i += 1
                continue
            if low == "delete":
                f["kind"] = "delete"
                f["expect"] = False
                f["del_done"] = False
                i += 1
                continue
            if low == "create":
                f["kind"] = "create"
                f["expect"] = False
                f["ddl"] = "create"
                f["temp_pend"] = False
                i += 1
                continue
            if low == "drop" or low == "alter":
                f["kind"] = low
                f["expect"] = False
                f["ddl"] = low
                i += 1
                continue
            if low == "truncate":
                f["kind"] = "truncate"
                f["expect"] = False
                f["ddl"] = "truncate"
                f["ins_pend"] = True
                i += 1
                continue
            if low == "copy":
                f["kind"] = "copy"
                f["expect"] = False
                f["copy_pend"] = True
                i += 1
                continue
            if low == "lock" and i + 1 < len(toks) and toks[i + 1][0] == "ident" and toks[i + 1][1].lower() == "table":
                f["kind"] = "lock"
                f["expect"] = False
                f["ddl"] = "lock"
                i += 1
                continue
            if low == "set" and len(stack) == 1:
                j = i + 1
                while j < len(toks) and toks[j][0] == "ident" and toks[j][1].lower() in ("local", "session"):
                    j += 1
                if j < len(toks) and ((toks[j][0] == "ident" and toks[j][1].lower() == "search_path") or (toks[j][0] == "qident" and toks[j][1] == "search_path")):
                    k = j + 1
                    if k < len(toks) and toks[k][0] == "ident" and toks[k][1].lower() == "to":
                        k += 1
                    elif k < len(toks) and toks[k] == ("punct", "="):
                        k += 1
                    vals = []
                    dynv = False
                    while k < len(toks) and toks[k] != ("punct", ";"):
                        if toks[k][0] == "qident":
                            vals.append(toks[k][1])
                        elif toks[k][0] == "ident":
                            vals.append(toks[k][1].lower())
                        elif toks[k][0] == "dyn":
                            dynv = True
                        k += 1
                    if dynv or vals != ["public"]:
                        spath_dyn = True
            f["expect"] = False
        if f["copy_pend"] and kind in ("ident", "qident"):
            f["expect_table"] = True
            f["role"] = "copy"
            f["copy_pend"] = False
        elif (f["ins_pend"] or f["merge_pend"]) and kind in ("ident", "qident"):
            if low == "into":
                pass
            elif f["kind"] == "truncate" and low == "table":
                f["expect_table"] = True
                f["role"] = "write"
                f["ins_pend"] = False
                f["clause"] = "from"
                f["from_role"] = "write"
                i += 1
                continue
            else:
                f["expect_table"] = True
                f["role"] = "write"
                f["ins_pend"] = False
                f["merge_pend"] = False
                if f["kind"] == "truncate":
                    f["clause"] = "from"
                    f["from_role"] = "write"
        if f["expect_table"]:
            if low in ("lateral", "only", "if", "not", "exists"):
                i += 1
                continue
            if kind in ("ident", "qident"):
                if low == "values":
                    f["expect_table"] = False
                    i += 1
                    continue
                comps = []
                j = i
                while j < len(toks):
                    k2, t2 = toks[j]
                    if k2 == "dyn":
                        if not _supp():
                            dev.append((j, "write" if f["role"] == "tempcreate" else f["role"]))
                        comps.append((k2, t2))
                        j += 1
                    elif k2 in ("ident", "qident"):
                        if _DYN in t2 and not _supp():
                            dev.append((j, "write" if f["role"] == "tempcreate" else f["role"]))
                        comps.append((k2, t2))
                        j += 1
                    else:
                        break
                    while j < len(toks) and toks[j][0] == "dyn":
                        if not _supp():
                            dev.append((j, "write" if f["role"] == "tempcreate" else f["role"]))
                        comps.append(toks[j])
                        j += 1
                    if j + 1 < len(toks) and toks[j] == ("punct", ".") and toks[j + 1][0] in ("ident", "qident", "dyn"):
                        j += 1
                        continue
                    break
                role = f["role"]
                isfunc = j < len(toks) and toks[j] == ("punct", "(") and role == "read"
                f["expect_table"] = False
                if role == "tempcreate":
                    if not _supp() and comps and len(comps) <= 2 and all(kk in ("ident", "qident") and _DYN not in vv for kk, vv in comps):
                        last = comps[-1]
                        temps.add(last[1] if last[0] == "qident" else last[1].lower())
                    i = j
                    continue
                if role == "copy":
                    f["copy_done"] = True
                    k = j
                    if k < len(toks) and toks[k] == ("punct", "("):
                        d = 0
                        while k < len(toks):
                            if toks[k] == ("punct", "("):
                                d += 1
                            elif toks[k] == ("punct", ")"):
                                d -= 1
                                k += 1
                                if d == 0:
                                    break
                                continue
                            k += 1
                    nxt = toks[k][1].lower() if k < len(toks) and toks[k][0] == "ident" else ""
                    rr = "write" if nxt == "from" else ("read" if nxt == "to" else None)
                    if rr and comps:
                        rec(i, comps, rr, f)
                    i = j
                    continue
                if not isfunc and comps:
                    rec(i, comps, role, f)
                i = j
                continue
            f["expect_table"] = False
        if kind == "ident":
            if low in ("temp", "temporary") and f["kind"] == "create":
                f["temp_pend"] = True
                i += 1
                continue
            if low == "from" and not f["copy_done"]:
                if f["kind"] == "delete" and not f["del_done"]:
                    f["expect_table"] = True
                    f["role"] = "write"
                    f["from_role"] = "write"
                    f["del_done"] = True
                else:
                    f["expect_table"] = True
                    f["role"] = "read"
                    f["from_role"] = "read"
                f["clause"] = "from"
                i += 1
                continue
            if low == "join":
                f["expect_table"] = True
                f["role"] = "read"
                f["clause"] = "from"
                f["from_role"] = "read"
                i += 1
                continue
            if low == "into":
                if f["kind"] in ("insert", "merge", "select", "create") or f["ins_pend"] or f["merge_pend"]:
                    k2 = i + 1
                    tmp = False
                    while k2 < len(toks) and toks[k2][0] == "ident" and toks[k2][1].lower() in ("temp", "temporary", "unlogged", "global", "local"):
                        if toks[k2][1].lower() in ("temp", "temporary"):
                            tmp = True
                        k2 += 1
                    if tmp and f["kind"] == "select":
                        if k2 < len(toks) and toks[k2][0] == "ident" and toks[k2][1].lower() == "table":
                            k2 += 1
                        f["expect_table"] = True
                        f["role"] = "tempcreate"
                        f["ins_pend"] = False
                        f["merge_pend"] = False
                        f["clause"] = "target"
                        i = k2
                        continue
                    f["expect_table"] = True
                    f["role"] = "write"
                    f["ins_pend"] = False
                    f["merge_pend"] = False
                    f["clause"] = "target"
                i += 1
                continue
            if low == "using":
                if f["kind"] in ("delete", "merge"):
                    f["expect_table"] = True
                    f["role"] = "read"
                    f["clause"] = "from"
                    f["from_role"] = "read"
                elif f["clause"] == "from":
                    pass
                i += 1
                continue
            if f["ddl"] is not None:
                if low == "table":
                    kd = f["kind"]
                    f["expect_table"] = True
                    f["role"] = "tempcreate" if f["temp_pend"] else ("lock" if kd == "lock" else "write")
                    f["temp_pend"] = False
                    f["ddl"] = None
                    if kd in ("drop", "truncate"):
                        f["clause"] = "from"
                        f["from_role"] = "write"
                    elif kd == "lock":
                        f["clause"] = "from"
                        f["from_role"] = "lock"
                    else:
                        f["clause"] = "target"
                    i += 1
                    continue
                if low == "index":
                    f["ddl"] = None
                    i += 1
                    continue
            if low in _TERM:
                f["clause"] = None
            i += 1
            continue
        i += 1
    amb = any(t > d and (dr is None or dr == tr or dr == "lock" or tr == "lock") for (d, dr) in dev for (t, tr) in tev)
    return res, amb


def _multi_modes(ctx, scopes, tn):
    out = set()
    for sc in scopes:
        if sc["kind"] != "fn":
            return set()
        span = (sc["bstart"], sc["bend"])
        vals, hard = _eval(ctx, sc["text"], {}, span, {span})
        if hard:
            return {"dynamic"}
        for v in vals:
            modes, amb = _sql_modes(v, tn)
            if amb:
                return {"dynamic"}
            out |= modes
    return out


def access_modes(source, symbol, table):
    if not isinstance(source, str) or not isinstance(symbol, str) or not isinstance(table, str):
        return set()
    typ = None
    meth = symbol
    if "::" in symbol:
        parts = symbol.split("::")
        if parts and parts[0] == "":
            parts = parts[1:]
        if len(parts) < 2 or any(_ID.fullmatch(p) is None for p in parts):
            return set()
        typ = parts[-2]
        meth = parts[-1]
    elif _ID.fullmatch(symbol) is None:
        return set()
    tn = table.strip().split(".")[-1].strip().strip('"').lower()
    if not tn or re.fullmatch(r"[^\W\d][\w$]*", tn, re.UNICODE) is None:
        return set()
    t = _clean(source)
    scopes = _qscopes(t, typ, meth) if typ is not None else _symbol_scopes(t, symbol)
    if not scopes:
        return set()
    allfn = _fn_spans(t)
    defs = _const_defs(t, allfn)
    imp, gimp = _imports(t)
    ctx = {"by": {}, "glob": {}, "src": t, "fn": {}, "imp": imp, "gimp": gimp}
    for d in defs:
        ctx["by"].setdefault(d["name"], []).append(d)
        if not d["inside"]:
            ctx["glob"].setdefault(d["name"], []).append(d)
    for fs, bs, be, fe in allfn:
        m = re.search(r"\bfn\s+([A-Za-z_][A-Za-z0-9_]*)", t[fs:bs])
        if m:
            ctx["fn"].setdefault(m.group(1), []).append((fs, bs, be, fe))
    if len(scopes) > 1:
        return _multi_modes(ctx, scopes, tn)
    sc = scopes[0]
    if sc["kind"] == "fn":
        span = (sc["bstart"], sc["bend"])
    else:
        span = None
        cand = [(be - bs, bs, be) for (_, bs, be, _) in allfn if bs <= sc["start"] < be]
        if cand:
            _sz, bs, be = min(cand)
            span = (bs, be)
    cand, _hard = _candidates(ctx, sc["text"], span)
    out = set()
    for c in cand:
        modes, amb = _sql_modes(c, tn)
        if amb:
            continue
        out |= modes
    return out
