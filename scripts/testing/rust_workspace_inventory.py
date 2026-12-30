import argparse
import importlib.util
import json
import os
import re
import sys
import tomllib
from pathlib import Path

SCHEMA = "rust-workspace-inventory/v1"
DEP_KINDS = ("dependencies", "dev-dependencies", "build-dependencies")
PUB_MOD_RE = re.compile(r"\bpub\s+mod\s+([A-Za-z_]\w*)")
PUB_USE_RE = re.compile(r"\bpub\s+use\s+([^;]+);")
PUB_ITEM_RE = re.compile(r"\bpub\s+(?:(?:async|unsafe|const)\s+)*(trait|struct|enum|union|type|const|static|fn)\s+([A-Za-z_]\w*)")
RAW_STR_RE = re.compile(r"(?:br|r)(#*)\"")
BACKEND_LAYERS = (
    "domain",
    "application/commands",
    "application/queries",
    "application/ports",
    "adapters/http",
    "adapters/postgres",
    "adapters/jobs",
    "public",
)
PRODUCT_UI_LAYERS = ("pages", "ports", "port", "routes", "screens", "screen", "views", "components")
COMPOSITION_LAYERS = ("products", "owners", "services")
LAUNCHER_LAYERS = ("products",)
BACKEND_PARENTS = ("domain", "application", "adapters", "public", "testing", "tests")
BUSINESS_KINDS = ("backend", "product-backend", "product-ui", "module-ui")
INFRASTRUCTURE_NAMES = {
    *BACKEND_PARENTS, *PRODUCT_UI_LAYERS, "bin", "lib", "main", "mod", "shared", "common",
    "helpers", "utils", "contracts", "generated", "registry", "navigation", "commands", "queries",
    "model", "rules", "http", "postgres", "jobs", "state", "client", "test", "fixtures",
}
FUNCTION_BODY = re.compile(r"\bfn\s+(\w+)\b[^;{}]*\{\s*([^\s}])")
PLACEHOLDER = re.compile(r"(?:todo|unimplemented|panic|unreachable)\s*!")

SERIALIZED = (
    ("Cargo.toml", "root_cargo_manifest"),
    ("Cargo.lock", "lockfile"),
    ("Cargo.toml", "module_registration"),
    ("Cargo.toml", "shared_dependency_versions"),
    ("rust-toolchain.toml", "root_toolchain"),
    ("platform/contracts", "shared_contracts"),
    ("platform/composition", "composition_entrypoints"),
    ("apps/launcher/src/main.rs", "routing_entrypoints"),
    ("migrations/postgres", "migration_sequence"),
    (None, "git_mutations"),
    (None, "github_mutations"),
)
DISK_PATTERNS = (
    "apps/*/Cargo.toml",
    "modules/*/server/Cargo.toml",
    "modules/*/ui/Cargo.toml",
    "products/*/ui/Cargo.toml",
    "products/*/ui-dioxus/Cargo.toml",
    "platform/*/Cargo.toml",
    "platform/*/server/Cargo.toml",
    "platform/*/ui/Cargo.toml",
    "platform/*/client/Cargo.toml",
    "modules/*/Cargo.toml",
    "products/*/Cargo.toml",
    "products/*/server/Cargo.toml",
    "apps/*/server/Cargo.toml",
    "apps/*/ui/Cargo.toml",
)


def owner_of(rel):
    parts = Path(rel).parts
    if len(parts) == 3 and parts[0] == "modules":
        return parts[1], "module", "backend" if parts[2] == "server" else "module-ui"
    if len(parts) == 2 and parts[0] == "products":
        return parts[1], "product", "product-ui"
    if len(parts) == 3 and parts[0] == "products":
        if parts[2] in ("ui", "ui-dioxus"):
            return parts[1], "product", "product-ui"
        if parts[2] == "server":
            return parts[1], "product", "product-backend"
        return parts[1], "product", "product-other"
    if len(parts) == 2 and parts[0] == "platform":
        return f"platform/{parts[1]}", "platform", "platform"
    if len(parts) == 3 and parts[0] == "platform":
        kind = "platform" if parts[2] == "server" else "platform-ui" if parts[2] == "ui" else "platform"
        return f"platform/{parts[1]}", "platform", kind
    if len(parts) == 2 and parts[0] == "apps":
        return f"apps/{parts[1]}", "app", "launcher" if parts[1] == "launcher" else "app"
    if len(parts) == 3 and parts[0] == "apps":
        kind = "launcher" if parts[1] == "launcher" else "app"
        return f"apps/{parts[1]}", "app", kind
    return None, None, None


def owner_key_of(owner, owner_kind):
    return f"{owner_kind}:{owner}" if owner and owner_kind else None


def layers_of(rel, kind):
    if kind in ("backend", "product-backend"):
        return BACKEND_LAYERS
    if kind == "product-ui":
        return PRODUCT_UI_LAYERS
    if rel == "platform/composition":
        return COMPOSITION_LAYERS
    if kind == "launcher":
        return LAUNCHER_LAYERS
    return ()


def norm_member(entry):
    text = str(entry).strip().rstrip("/")
    if not text:
        return ""
    return Path(os.path.normpath(text)).as_posix()


def posix_rel(path, root):
    return Path(os.path.relpath(path, root)).as_posix()


def inside_root(rel):
    return rel != ".." and not rel.startswith("../")


def expand_members(root, ws):
    exclude = {norm_member(x) for x in ws.get("exclude") or []}
    found = {}
    gaps = []

    def add(rel, entry):
        rel = norm_member(rel)
        if not rel or rel == ".." or rel.startswith("../") or Path(rel).is_absolute():
            gaps.append({"kind": "member_path_invalid", "path": str(entry), "severity": "gap"})
            return
        if rel in exclude:
            return
        if rel in found:
            gaps.append({"kind": "duplicate_member_entry", "path": rel, "severity": "gap"})
            return
        found[rel] = entry

    for raw in ws.get("members") or []:
        entry = str(raw)
        if any(c in entry for c in "*?["):
            hits = sorted(p.parent for p in root.glob(f"{entry.rstrip('/')}/Cargo.toml"))
            if not hits:
                gaps.append({"kind": "member_glob_no_match", "path": entry, "severity": "gap"})
            for hit in hits:
                add(posix_rel(hit, root), entry)
        else:
            add(norm_member(entry), entry)
    return found, gaps


def dep_entries(manifest, member_dir):
    out = []

    def add(table, kind, target):
        if not isinstance(table, dict):
            return
        for key in sorted(table):
            val = table[key]
            out.append(
                {
                    "name": key,
                    "kind": kind,
                    "target": target,
                    "raw": val,
                    "member_dir": member_dir,
                }
            )

    for kind in DEP_KINDS:
        add(manifest.get(kind), kind, None)
    for target in sorted(manifest.get("target") or {}):
        sub = (manifest.get("target") or {}).get(target) or {}
        for kind in DEP_KINDS:
            add(sub.get(kind), kind, target)
    out.sort(key=lambda d: (d["name"], d["kind"], d["target"] or ""))
    return out


def resolve_dep(dep, root, ws_deps, by_dir, by_package, gaps, owner_path, patch=None, pkg_counts=None):
    raw = dep["raw"]
    patch = patch or {}
    pkg_counts = pkg_counts or {}
    entry = {
        "name": dep["name"],
        "package": dep["name"],
        "kind": dep["kind"],
        "target": dep["target"],
        "workspace": False,
        "optional": False,
        "features": [],
        "patched": False,
        "name_matches_member": False,
        "path": None,
        "resolved_path": None,
        "resolved_package": None,
        "external": True,
        "unresolved": False,
    }
    spec = {}
    if isinstance(raw, dict):
        spec = raw
        entry["package"] = str(spec.get("package") or dep["name"])
        entry["workspace"] = bool(spec.get("workspace"))
        entry["optional"] = bool(spec.get("optional"))
        entry["features"] = sorted(str(f) for f in (spec.get("features") or []))
        if spec.get("path") is not None:
            entry["path"] = str(spec["path"])
    elif isinstance(raw, str):
        entry["name_matches_member"] = pkg_counts.get(entry["package"], 0) > 0
        return entry
    entry["name_matches_member"] = pkg_counts.get(entry["package"], 0) > 0
    if entry["path"] is not None:
        target = Path(os.path.normpath(dep["member_dir"] / entry["path"]))
        rel = posix_rel(target, root)
        if not inside_root(rel):
            entry["unresolved"] = True
            gaps.append(
                {"kind": "dependency_path_outside_workspace", "member": owner_path, "dependency": entry["package"], "path": entry["path"]}
            )
            return entry
        entry["resolved_path"] = rel
        hit = by_dir.get(rel)
        if hit is not None:
            entry["resolved_package"] = hit
            entry["external"] = False
        elif not (root / rel).is_dir():
            entry["unresolved"] = True
            gaps.append(
                {"kind": "dependency_path_missing", "member": owner_path, "dependency": entry["package"], "path": entry["path"]}
            )
        else:
            entry["unresolved"] = True
            gaps.append(
                {"kind": "dependency_path_not_workspace_member", "member": owner_path, "dependency": entry["package"], "path": rel}
            )
        return entry
    if entry["workspace"]:
        ws_entry = ws_deps.get(entry["package"]) or ws_deps.get(dep["name"])
        if ws_entry is None:
            entry["unresolved"] = True
            gaps.append(
                {"kind": "workspace_dependency_missing", "member": owner_path, "dependency": entry["package"]}
            )
            return entry
        if isinstance(ws_entry, dict):
            entry["features"] = sorted(set(entry["features"]) | {str(f) for f in (ws_entry.get("features") or [])})
            if not spec.get("optional") and ws_entry.get("optional"):
                entry["optional"] = True
        if isinstance(ws_entry, dict) and ws_entry.get("path") is not None:
            entry["path"] = str(ws_entry["path"])
            target = Path(os.path.normpath(root / str(ws_entry["path"])))
            rel = posix_rel(target, root)
            entry["resolved_path"] = rel
            hit = by_dir.get(rel)
            if hit is not None:
                entry["resolved_package"] = hit
                entry["external"] = False
            else:
                entry["unresolved"] = True
                gaps.append(
                    {"kind": "workspace_dependency_path_not_member", "member": owner_path, "dependency": entry["package"], "path": rel}
                )
            return entry
        return entry
    patched = patch.get(dep["name"]) or patch.get(entry["package"])
    if isinstance(patched, dict) and patched.get("path") is not None:
        entry["patched"] = True
        entry["path"] = str(patched["path"])
        target = Path(os.path.normpath(root / entry["path"]))
        rel = posix_rel(target, root)
        entry["resolved_path"] = rel
        hit = by_dir.get(rel)
        if hit is not None:
            entry["resolved_package"] = hit
            entry["external"] = False
        else:
            entry["unresolved"] = True
            gaps.append(
                {"kind": "patch_path_not_member", "member": owner_path, "dependency": entry["package"], "path": rel, "severity": "gap"}
            )
        return entry
    if patched is not None:
        entry["patched"] = True
    return entry


def norm_under_root(root, rel, subpath):
    target = Path(os.path.normpath(Path(root) / rel / str(subpath)))
    out = posix_rel(target, root)
    if not inside_root(out):
        return None
    if out != rel and not out.startswith(f"{rel}/"):
        return None
    return out


def crate_roots(manifest, root, rel, gaps=None):
    gaps = gaps if gaps is not None else []
    roots = []

    def add(subpath, raw, explicit=False):
        cand = norm_under_root(root, rel, subpath)
        if cand is None:
            gaps.append({"kind": "crate_root_outside_workspace", "member": rel, "path": str(raw), "severity": "gap"})
            return False
        if (root / cand).is_file():
            if cand not in roots:
                roots.append(cand)
            return True
        if explicit:
            gaps.append({"kind": "crate_root_explicit_missing", "member": rel, "path": cand, "severity": "gap"})
        return False

    lib = manifest.get("lib") if isinstance(manifest.get("lib"), dict) else {}
    if lib.get("path"):
        add(lib["path"], lib["path"], explicit=True)
    else:
        add("src/lib.rs", "src/lib.rs")
    pkg = manifest.get("package") if isinstance(manifest.get("package"), dict) else {}
    for b in manifest.get("bin") if isinstance(manifest.get("bin"), list) else []:
        if not isinstance(b, dict):
            continue
        if b.get("path"):
            add(b["path"], b["path"], explicit=True)
        elif b.get("name"):
            if not add(f"src/bin/{b['name']}.rs", f"src/bin/{b['name']}.rs"):
                add(f"src/bin/{b['name']}/main.rs", f"src/bin/{b['name']}/main.rs", explicit=True)
    autobins = pkg.get("autobins")
    if autobins is None:
        autobins = manifest.get("autobins")
    if autobins is None:
        autobins = str(pkg.get("edition") or "2015") != "2015"
    if autobins is not False:
        add("src/main.rs", "src/main.rs")
        bindir = root / rel / "src" / "bin"
        if bindir.is_dir():
            for p in sorted(bindir.glob("*.rs")):
                add(f"src/bin/{p.name}", f"src/bin/{p.name}")
            for p in sorted(bindir.glob("*/main.rs")):
                add(f"src/bin/{p.parent.name}/main.rs", f"src/bin/{p.parent.name}/main.rs")
    return sorted(roots)


MOD_DECL_RE = re.compile(r"^\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+([A-Za-z_]\w*)\s*(?:;|\{)")
PATH_ATTR_RE = re.compile(r"#\[\s*path\s*=\s*\"([^\"]+)\"")


def clean_rs(text):
    out = []
    i = 0
    n = len(text)
    block = 0
    while i < n:
        if block:
            if text.startswith("/*", i):
                block += 1
                out.append("  ")
                i += 2
            elif text.startswith("*/", i):
                block -= 1
                out.append("  ")
                i += 2
            else:
                out.append("\n" if text[i] == "\n" else " ")
                i += 1
            continue
        if text.startswith("//", i):
            while i < n and text[i] != "\n":
                out.append(" ")
                i += 1
            continue
        if text.startswith("/*", i):
            block = 1
            out.append("  ")
            i += 2
            continue
        boundary = i == 0 or not (text[i - 1].isalnum() or text[i - 1] == "_")
        raw_m = RAW_STR_RE.match(text, i) if boundary and text[i] in "rb" else None
        if raw_m:
            close = '"' + raw_m.group(1)
            j = text.find(close, raw_m.end())
            end = n if j < 0 else j + len(close)
            out.extend("\n" if c == "\n" else " " for c in text[i:end])
            i = end
            continue
        if text[i] == '"' or (text[i] == "b" and boundary and i + 1 < n and text[i + 1] == '"'):
            start = i + 1 if text[i] == "b" else i
            j = start + 1
            while j < n:
                if text[j] == "\\" and j + 1 < n:
                    j += 2
                    continue
                j += 1
                if text[j - 1] == '"':
                    break
            out.extend("\n" if c == "\n" else " " for c in text[i:j])
            i = j
            continue
        if text[i] == "'" or (text[i] == "b" and boundary and i + 1 < n and text[i + 1] == "'"):
            q = i + 1 if text[i] == "b" else i
            j = q + 1
            end = None
            if j < n and text[j] != "\n" and text[j] != "'":
                if text[j] == "\\":
                    j += 1
                    if j < n and text[j] == "u" and j + 1 < n and text[j + 1] == "{":
                        k = text.find("}", j + 2)
                        j = n if k < 0 else k + 1
                    elif j < n and text[j] == "x":
                        j += 1
                        for _ in range(2):
                            if j < n and text[j] in "0123456789abcdefABCDEF":
                                j += 1
                    elif j < n:
                        j += 1
                else:
                    j += 1
                if j < n and text[j] == "'":
                    end = j + 1
            if end is not None:
                out.extend(" " for _ in text[i:end])
                i = end
                continue
        out.append(text[i])
        i += 1
    return "".join(out)


CFG_ATTR_RE = re.compile(r"#\[\s*cfg\s*\(")


def strip_cfg_test_blocks(text):
    chars = list(text)
    n = len(text)
    for m in CFG_ATTR_RE.finditer(text):
        if chars[m.start()] != "#":
            continue
        depth = 0
        j = m.end() - 1
        while j < n:
            if text[j] == "(":
                depth += 1
            elif text[j] == ")":
                depth -= 1
                if depth == 0:
                    break
            j += 1
        if j >= n:
            continue
        inside = text[m.end():j]
        if not re.search(r"\btest\b", inside) or re.search(r"\bnot\b", inside):
            continue
        k = j + 1
        while k < n and text[k].isspace():
            k += 1
        if k >= n or text[k] != "]":
            continue
        pos = k + 1
        while True:
            while pos < n and text[pos].isspace():
                pos += 1
            if text.startswith("#[", pos):
                close = text.find("]", pos + 2)
                if close < 0:
                    pos = n
                    break
                pos = close + 1
                continue
            break
        pdepth = 0
        end = None
        i = pos
        while i < n:
            ch = text[i]
            if ch in "([":
                pdepth += 1
            elif ch in ")]":
                if pdepth == 0:
                    end = i - 1
                    break
                pdepth -= 1
            elif pdepth == 0 and ch == "{":
                d = 0
                x = i
                while x < n:
                    if text[x] == "{":
                        d += 1
                    elif text[x] == "}":
                        d -= 1
                        if d == 0:
                            break
                    x += 1
                end = x
                break
            elif pdepth == 0 and ch in ";,":
                end = i
                break
            elif pdepth == 0 and ch == "}":
                end = i - 1
                break
            i += 1
        if end is None:
            end = n - 1
        for x in range(m.start(), end + 1):
            if chars[x] != "\n":
                chars[x] = " "
    return "".join(chars)


def reachable_files(root, roots):
    seen = []
    visited = set()
    queue = list(roots)
    while queue:
        cand = queue.pop(0)
        if cand in visited or not (root / cand).is_file():
            continue
        visited.add(cand)
        seen.append(cand)
        raw_text = (root / cand).read_text(encoding="utf-8", errors="replace")
        text = strip_cfg_test_blocks(clean_rs(raw_text))
        pending_cfg_test = False
        pending_path = None
        cur = Path(cand)
        for line, raw_line in zip(text.splitlines(), raw_text.splitlines()):
            stripped = line.strip()
            if stripped.startswith("#["):
                if "cfg(test)" in stripped.replace(" ", ""):
                    pending_cfg_test = True
                m = PATH_ATTR_RE.search(raw_line)
                if m:
                    pending_path = m.group(1)
                continue
            m = MOD_DECL_RE.match(line)
            if not m:
                if stripped:
                    pending_cfg_test = False
                    pending_path = None
                continue
            if pending_cfg_test:
                pending_cfg_test = False
                pending_path = None
                continue
            name = m.group(1)
            semi = line.rstrip().endswith(";")
            pending_cfg_test = False
            path_attr, pending_path = pending_path, None
            if not semi:
                continue
            if path_attr:
                cand2 = posix_rel(Path(os.path.normpath(cur.parent / path_attr)), ".")
                cand2 = Path(os.path.normpath(cur.parent / path_attr)).as_posix()
                if inside_root(cand2) and cand2 not in visited:
                    queue.append(cand2)
                continue
            if cur.name in ("lib.rs", "main.rs", "mod.rs"):
                base = cur.parent
            else:
                base = Path(cand).with_suffix("")
            for target in (Path(base) / f"{name}.rs", Path(base) / name / "mod.rs"):
                rel2 = target.as_posix()
                if (root / rel2).is_file() and rel2 not in visited and rel2 not in queue:
                    queue.append(rel2)
                    break
    return sorted(seen)


def expand_use(body):
    body = body.strip().strip(";").strip()
    if "{" in body:
        head, _, tail = body.partition("{")
        base = head.strip().rstrip(":").strip()
        inner = tail.strip()
        if inner.endswith("}"):
            inner = inner[:-1]
        parts = []
        depth = 0
        cur_piece = ""
        for ch in inner:
            if ch == "{":
                depth += 1
            elif ch == "}":
                depth -= 1
            if ch == "," and depth == 0:
                parts.append(cur_piece)
                cur_piece = ""
            else:
                cur_piece += ch
        if cur_piece.strip():
            parts.append(cur_piece)
        names = []
        for piece in parts:
            piece = piece.strip()
            if not piece:
                continue
            if piece == "self":
                if base:
                    names.append(base)
                continue
            names.extend(expand_use(f"{base}::{piece}" if base else piece))
        return names
    if " as " in body:
        return [body.split(" as ")[-1].strip()]
    return [body] if body else []


def root_exports(root, rel, roots):
    out = []
    seen = set()
    for cand in roots:
        text = strip_cfg_test_blocks(clean_rs((root / cand).read_text(encoding="utf-8", errors="replace")))
        depths = [0] * (len(text) + 1)
        d = 0
        for idx, ch in enumerate(text):
            depths[idx] = d
            if ch == "{":
                d += 1
            elif ch == "}" and d > 0:
                d -= 1
        depths[len(text)] = d

        def add(kind, name, pos):
            key = (kind, name, cand)
            if key in seen:
                return
            seen.add(key)
            out.append({"name": name, "kind": kind, "file": cand, "line": text[:pos].count("\n") + 1})

        for m in PUB_MOD_RE.finditer(text):
            if depths[m.start()] == 0:
                add("mod", m.group(1), m.start())
        for m in PUB_USE_RE.finditer(text):
            if depths[m.start()] != 0:
                continue
            for name in expand_use(m.group(1)):
                name = name.strip()
                if name:
                    add("use", name, m.start())
        for m in PUB_ITEM_RE.finditer(text):
            if depths[m.start()] == 0:
                add(m.group(1), m.group(2), m.start())
    out.sort(key=lambda e: (e["kind"], e["name"], e["file"], e["line"]))
    return out


def feature_candidates(root, rel, reachable):
    src = Path(rel) / "src"
    features = {}
    for filename in reachable:
        path = Path(filename)
        if not path.is_relative_to(src) or path.suffix != ".rs":
            continue
        parts = path.relative_to(src).with_suffix("").parts
        name = parts[0]
        if name in INFRASTRUCTURE_NAMES or any(
            part in ("tests", "testing", "fixtures") or part.endswith(("_test", "_tests"))
            for part in parts
        ):
            continue
        group = features.setdefault(name, {"files": [], "operations": set()})
        group["files"].append(filename)
        cleaned = clean_rs((root / filename).read_text(encoding="utf-8"))
        cleaned = re.sub(r"#\[\s*(?:\w+::)?test\s*\]", "#[cfg(test)]", cleaned)
        text = strip_cfg_test_blocks(cleaned)
        for match in FUNCTION_BODY.finditer(text):
            if not PLACEHOLDER.match(text, match.start(2)):
                group["operations"].add(match.group(1))
    for name, group in sorted(features.items()):
        if not group["operations"]:
            continue
        files = sorted(group["files"])
        standalone = (src / f"{name}.rs").as_posix()
        yield {
            "layer": "feature",
            "workflow": name,
            "path": standalone if files == [standalone] else (src / name).as_posix(),
            "rs_files": len(files),
            "files": files,
            "operations": sorted(group["operations"]),
        }


def boundaries(root, rel, kind, rs_files, reachable, gaps=None, notices=None):
    gaps = gaps if gaps is not None else []
    notices = notices if notices is not None else []
    found = []
    flat = []

    def scan_layer(layer):
        base = root / rel / "src" / layer
        if not base.is_dir():
            return
        subs = sorted(p for p in base.iterdir() if p.is_dir())
        sub_names = {p.name for p in subs}
        direct = sorted(
            posix_rel(p, root) for p in base.glob("*.rs") if p.is_file() and p.stem not in sub_names
        )
        if not subs:
            if direct:
                flat.append(f"{rel}/src/{layer}")
            return
        for sub in subs:
            prefix = f"{rel}/src/{layer}/{sub.name}/"
            found.append(
                {
                    "layer": layer,
                    "workflow": sub.name,
                    "path": prefix.rstrip("/"),
                    "rs_files": sum(1 for f in rs_files if f.startswith(prefix)),
                }
            )
        if direct:
            gaps.append(
                {
                    "kind": "layer_flat_files_beside_workflows",
                    "member": rel,
                    "path": f"{rel}/src/{layer}",
                    "files": direct,
                    "severity": "gap",
                }
            )

    if kind in ("backend", "product-backend"):
        for parent in BACKEND_PARENTS:
            base = root / rel / "src" / parent
            if not base.is_dir():
                continue
            if parent in ("application", "adapters"):
                subs = sorted(p for p in base.iterdir() if p.is_dir())
                sub_names = {p.name for p in subs}
                direct = sorted(
                    posix_rel(p, root) for p in base.glob("*.rs") if p.is_file() and p.stem not in sub_names
                )
                if direct and subs:
                    gaps.append(
                        {
                            "kind": "layer_flat_files_beside_workflows",
                            "member": rel,
                            "path": f"{rel}/src/{parent}",
                            "files": direct,
                            "severity": "gap",
                        }
                    )
                elif direct:
                    flat.append(f"{rel}/src/{parent}")
                for sub in subs:
                    sub_subs = [p for p in sub.iterdir() if p.is_dir()]
                    if sub_subs:
                        scan_layer(f"{parent}/{sub.name}")
                    else:
                        prefix = f"{rel}/src/{parent}/{sub.name}/"
                        count = sum(1 for f in rs_files if f.startswith(prefix))
                        if count:
                            found.append(
                                {
                                    "layer": parent,
                                    "workflow": sub.name,
                                    "path": prefix.rstrip("/"),
                                    "rs_files": count,
                                }
                            )
                        else:
                            flat.append(f"{rel}/src/{parent}/{sub.name}")
            else:
                scan_layer(parent)
        src = root / rel / "src"
        if src.is_dir():
            sub_names = {p.name for p in src.iterdir() if p.is_dir()}
            for p in sorted(src.glob("*.rs")):
                if p.name in ("lib.rs", "main.rs", "mod.rs") or p.stem in sub_names:
                    continue
                flat.append(posix_rel(p, root))
    elif kind in ("product-ui", "module-ui"):
        for layer in PRODUCT_UI_LAYERS:
            scan_layer(layer)
        src = root / rel / "src"
        if src.is_dir():
            sub_names = {p.name for p in src.iterdir() if p.is_dir()}
            for p in sorted(src.glob("*.rs")):
                if p.name in ("lib.rs", "main.rs", "mod.rs") or p.stem in sub_names:
                    continue
                flat.append(posix_rel(p, root))
    elif rel == "platform/composition" or kind == "launcher":
        for layer in layers_of(rel, kind):
            scan_layer(layer)
        src = root / rel / "src"
        if src.is_dir():
            sub_names = {p.name for p in src.iterdir() if p.is_dir()}
            for p in sorted(src.glob("*.rs")):
                if p.name in ("lib.rs", "main.rs", "mod.rs") or p.stem in sub_names:
                    continue
                flat.append(posix_rel(p, root))
            for p in sorted(src.iterdir()):
                if p.is_dir() and p.name not in set(layers_of(rel, kind)) and p.name != "bin":
                    scan_layer(p.name)
    else:
        src = root / rel / "src"
        if src.is_dir():
            sub_names = {p.name for p in src.iterdir() if p.is_dir()}
            for p in sorted(src.iterdir()):
                if p.is_dir() and p.name != "bin":
                    scan_layer(p.name)
            for p in sorted(src.glob("*.rs")):
                if p.name in ("lib.rs", "main.rs", "mod.rs") or p.stem in sub_names:
                    continue
                flat.append(posix_rel(p, root))
    if kind in BUSINESS_KINDS:
        for feature in feature_candidates(root, rel, reachable):
            found.append(feature)
            if feature["path"] in flat:
                flat.remove(feature["path"])
    found.sort(key=lambda b: (b["layer"], b["workflow"], b["path"]))
    if (root / rel / "src").is_dir() and not found and kind in (*BUSINESS_KINDS, "platform", "platform-ui") and rel != "platform/composition":
        gaps.append({"kind": "no_workflow_boundaries", "member": rel, "path": f"{rel}/src", "severity": "gap"})
    elif (root / rel / "src").is_dir() and not found and not flat:
        notices.append({"kind": "no_workflow_boundaries", "member": rel, "path": f"{rel}/src", "severity": "notice"})
    return found, sorted(flat)


def load_sibling_parser():
    here = Path(__file__).resolve().parent
    target = here / "rust_product_boundaries.py"
    spec = importlib.util.spec_from_file_location("rust_product_boundaries", target)
    if spec is None or spec.loader is None:
        return None
    module = importlib.util.module_from_spec(spec)
    try:
        spec.loader.exec_module(module)
    except Exception:
        return None
    return module


def metadata_gaps(root, metadata_path, member_dirs, gaps):
    parser = load_sibling_parser()
    if parser is None:
        gaps.append({"kind": "metadata_parser_unavailable", "path": str(metadata_path), "severity": "gap"})
        return
    try:
        meta = json.loads(Path(metadata_path).read_text(encoding="utf-8"))
        parser.check(meta)
    except Exception as error:
        gaps.append({"kind": "metadata_invalid", "path": str(metadata_path), "error": type(error).__name__, "severity": "gap"})
        return
    if not meta.get("workspace_members"):
        gaps.append({"kind": "metadata_workspace_members_missing", "path": str(metadata_path), "severity": "gap"})
        return
    root_real = Path(root).resolve()

    def real_rel(p):
        try:
            return Path(os.path.realpath(p)).relative_to(root_real).as_posix()
        except ValueError:
            return None

    static_dirs = {real_rel(Path(root) / d) for d in member_dirs}
    static_dirs.discard(None)
    meta_dirs = set()
    for pkg in parser.members(meta):
        rel = real_rel(pkg["manifest_path"])
        if rel is not None:
            meta_dirs.add(str(Path(rel).parent.as_posix()))
    for extra in sorted(meta_dirs - static_dirs):
        gaps.append({"kind": "metadata_member_not_in_static_workspace", "path": extra, "severity": "gap"})
    for extra in sorted(static_dirs - meta_dirs):
        gaps.append({"kind": "static_member_not_in_metadata", "path": extra, "severity": "gap"})


def inventory(root, metadata_path=None):
    root = Path(root)
    manifest_path = root / "Cargo.toml"
    ws_doc = tomllib.loads(manifest_path.read_text(encoding="utf-8"))
    ws = ws_doc.get("workspace") or {}
    ws_deps = ws.get("dependencies") or {}
    patch = {}
    for section in (ws_doc.get("patch") or {}).values():
        if isinstance(section, dict):
            for key, val in section.items():
                patch.setdefault(str(key), val)
    member_map, gaps = expand_members(root, ws)
    notices = []
    if ws.get("default-members"):
        notices.append(
            {"kind": "default_members_present", "members": [norm_member(x) for x in ws["default-members"]], "severity": "notice"}
        )
    parsed = {}
    for rel in sorted(member_map):
        mpath = root / rel / "Cargo.toml"
        if not mpath.is_file():
            gaps.append({"kind": "member_manifest_missing", "member": rel})
            continue
        doc = tomllib.loads(mpath.read_text(encoding="utf-8"))
        if isinstance(doc.get("workspace"), dict):
            gaps.append({"kind": "nested_workspace_member", "member": rel, "severity": "gap"})
        name = ((doc.get("package") or {}).get("name"))
        if not isinstance(name, str) or not name:
            gaps.append({"kind": "package_name_missing", "member": rel})
            continue
        parsed[rel] = {"doc": doc, "name": name}
    seen_names = {}
    for rel in sorted(parsed):
        name = parsed[rel]["name"]
        if name in seen_names:
            gaps.append({"kind": "duplicate_package_name", "member": rel, "package": name, "other": seen_names[name]})
        else:
            seen_names[name] = rel
    by_dir = {rel: parsed[rel]["name"] for rel in parsed}
    by_package = {}
    pkg_counts = {}
    for rel in sorted(parsed):
        pkg_counts[parsed[rel]["name"]] = pkg_counts.get(parsed[rel]["name"], 0) + 1
        by_package.setdefault(parsed[rel]["name"], (rel, parsed[rel]["name"]))
    members = []
    reverse = {rel: [] for rel in parsed}
    for rel in sorted(parsed):
        doc = parsed[rel]["doc"]
        owner, owner_kind, kind = owner_of(rel)
        if owner is None:
            gaps.append({"kind": "owner_unresolved", "member": rel})
        deps = []
        for dep in dep_entries(doc, root / rel):
            entry = resolve_dep(dep, root, ws_deps, by_dir, by_package, gaps, rel, patch, pkg_counts)
            deps.append(entry)
            if dep["kind"] == "dependencies" and entry["resolved_path"] in reverse and not entry["external"]:
                reverse[entry["resolved_path"]].append({"path": rel, "package": parsed[rel]["name"], "kind": dep["kind"]})
        src = root / rel / "src"
        rs_files = []
        if src.is_dir():
            rs_files = sorted(
                posix_rel(p, root) for p in src.rglob("*.rs") if p.is_file()
            )
        roots = crate_roots(doc, root, rel, gaps)
        if not roots:
            gaps.append({"kind": "crate_root_missing", "member": rel, "severity": "gap"})
        reach = reachable_files(root, roots)
        exports = root_exports(root, rel, roots)
        exports.sort(key=lambda e: (e["kind"], e["name"], e["file"], e["line"]))
        bounds, flat = boundaries(root, rel, kind, rs_files, reach, gaps, notices)
        for path in flat:
            notices.append({"kind": "layer_without_workflow_dirs", "member": rel, "path": path, "severity": "notice"})
        members.append(
            {
                "path": rel,
                "manifest": f"{rel}/Cargo.toml",
                "package": parsed[rel]["name"],
                "owner": owner,
                "owner_kind": owner_kind,
                "owner_key": owner_key_of(owner, owner_kind),
                "kind": kind,
                "crate_roots": roots,
                "rs_files": len(rs_files),
                "reachable_rs_files": len(reach),
                "dependencies": deps,
                "reverse_callers": [],
                "public_exports": exports,
                "workflow_boundaries": bounds,
                "flat_layers": flat,
                "unresolved": owner is None or not roots,
            }
        )
    for member in members:
        callers = reverse.get(member["path"], [])
        callers.sort(key=lambda c: (c["path"], c["package"], c["kind"]))
        member["reverse_callers"] = callers
    disk = set()
    for pattern in DISK_PATTERNS:
        for hit in root.glob(pattern):
            disk.add(posix_rel(hit.parent, root))
    for extra in sorted(disk - set(member_map)):
        gaps.append({"kind": "disk_crate_not_in_workspace", "path": extra})
    if metadata_path:
        metadata_gaps(root, metadata_path, sorted(parsed), gaps)
    serialized_by_path = {}
    unverifiable = []
    for path, kind in SERIALIZED:
        if path is None:
            unverifiable.append({"kind": kind, "serialized": True, "exists": None, "verifiable": False})
            continue
        entry = serialized_by_path.setdefault(
            path, {"path": path, "kinds": [], "serialized": True, "exists": (root / path).exists(), "verifiable": True}
        )
        entry["kinds"].append(kind)
    serialized = [serialized_by_path[p] for p in sorted(serialized_by_path)]
    for entry in serialized:
        entry["kinds"].sort()
        if not entry["exists"]:
            gaps.append({"kind": "serialized_path_missing", "path": entry["path"], "serialized_kinds": entry["kinds"], "severity": "gap"})
    for gap in gaps:
        gap.setdefault("severity", "gap")
    gaps.sort(key=lambda g: json.dumps(g, sort_keys=True))
    notices.sort(key=lambda g: json.dumps(g, sort_keys=True))
    gap_members = {g["member"] for g in gaps if g.get("member")}
    for member in members:
        member["unresolved"] = (
            member["path"] in gap_members
            or member["owner"] is None
            or not member["crate_roots"]
            or any(d["unresolved"] for d in member["dependencies"])
        )
    dep_total = sum(len(m["dependencies"]) for m in members)
    prod_total = sum(1 for m in members for d in m["dependencies"] if d["kind"] == "dependencies")
    owner_keys = sorted({m["owner_key"] for m in members if m["owner_key"]})
    unresolved_kinds = {}
    for gap in gaps:
        unresolved_kinds[gap["kind"]] = unresolved_kinds.get(gap["kind"], 0) + 1
    return {
        "schema": SCHEMA,
        "workspace_root": ".",
        "scope": {
            "disk_patterns": list(DISK_PATTERNS),
            "metadata_compared": bool(metadata_path),
            "exports": "crate-root directly visible pub mod/use/items only; items inside modules and recursive pub use targets are not guessed (limitation); cfg(test) items excluded; non-test cfg/feature gates not evaluated; static lexical scan, not type checking",
            "crate_roots": "explicit [lib]/[[bin]] paths (missing = gap) plus Cargo autodiscovery unless autobins=false",
            "workflow_boundaries": "Structural inventory only. A feature entry groups reachable Rust files by business name with possible operations. Other entries describe transitional layers or infrastructure. No entry certifies implementation, ownership or architectural compliance.",
        },
        "members": members,
        "serialized_shared_paths": serialized,
        "unverifiable_serialized": sorted(unverifiable, key=lambda s: s["kind"]),
        "unresolved": gaps,
        "notices": notices,
        "summary": {
            "members": len(members),
            "packages": len({m["package"] for m in members}),
            "owners": len(owner_keys),
            "owner_keys": owner_keys,
            "dependencies": dep_total,
            "production_dependencies": prod_total,
            "reverse_edges": sum(len(m["reverse_callers"]) for m in members),
            "public_exports": sum(len(m["public_exports"]) for m in members),
            "workflow_boundaries": sum(len(m["workflow_boundaries"]) for m in members),
            "feature_candidates": sum(
                b["layer"] == "feature" for m in members for b in m["workflow_boundaries"]
            ),
            "serialized_shared_paths": len(serialized),
            "unverifiable_serialized": len(unverifiable),
            "unresolved": len(gaps),
            "unresolved_kinds": unresolved_kinds,
            "notices": len(notices),
        },
    }


def main(argv=None):
    parser = argparse.ArgumentParser(prog="rust_workspace_inventory.py")
    parser.add_argument("root", nargs="?", default=None)
    parser.add_argument("--metadata", default=None)
    parser.add_argument("--lenient", action="store_true", help="exit 0 even when unresolved gaps exist")
    args = parser.parse_args(argv)
    root = Path(args.root) if args.root else Path(__file__).resolve().parents[2]
    try:
        result = inventory(root, args.metadata)
    except Exception as error:
        print(f"rust_workspace_inventory: {error}", file=sys.stderr)
        return 2
    print(json.dumps(result, indent=2, sort_keys=True))
    if result["unresolved"] and not args.lenient:
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
