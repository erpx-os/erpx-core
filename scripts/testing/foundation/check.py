#!/usr/bin/env python3
import argparse
import json
import re
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

PACKAGES = ("erpx-ui", "erpx-client", "erpx-catalog", "erpx-edge", "erpx-launcher")
NO_SERVER = {"erpx-ui", "erpx-client", "erpx-catalog"}
RENDERER_OK = {"erpx-launcher"}
RENDERERS = {
    "dioxus-native",
    "dioxus-web",
    "dioxus-desktop",
    "dioxus-mobile",
    "dioxus-liveview",
    "blitz-dom",
    "blitz-shell",
}
RENDERER_PREFIXES = ("blitz-",)
SERVER_EXTRA = {"sqlx", "axum"}
WORKSPACE_KEYS = ("edition", "version", "rust-version", "license", "publish")
SKIP_DIRS = {"target", ".git", ".hg"}

RAW_STR = re.compile(r'(?:br|r)(#+)"|(?:br|r)"')
USE_RE = re.compile(r"(?m)^[ \t]*(?:pub(?:\([^)]*\))?[ \t]+)?(?:use|extern[ \t]+crate)[ \t]+([A-Za-z_][A-Za-z0-9_]*)")


def is_renderer(name):
    return name in RENDERERS or name.startswith(RENDERER_PREFIXES)


def is_server_dep(name):
    return name in SERVER_EXTRA or name.endswith("-server")


def scan_rs(text):
    out = []
    comments = []
    i = 0
    n = len(text)
    line = 1
    col = 1

    def take(count, blank=True):
        nonlocal i, line, col
        seg = text[i:i + count]
        for ch in seg:
            out.append(" " if blank and ch != "\n" else ch)
            if ch == "\n":
                line += 1
                col = 1
            else:
                col += 1
        i += count
        return seg

    def peek(offset=0):
        j = i + offset
        return text[j] if j < n else ""

    while i < n:
        start_line, start_col = line, col
        two = text[i:i + 2]
        if two == "//":
            if text[i:i + 3] == "//!":
                kind = "inner-doc comment"
            elif text[i:i + 3] == "///":
                kind = "doc comment"
            else:
                kind = "line comment"
            comments.append((start_line, start_col, kind))
            end = text.find("\n", i)
            take(n - i if end < 0 else end - i)
            continue
        if two == "/*":
            comments.append((start_line, start_col, "block comment"))
            depth = 0
            while i < n:
                if text[i:i + 2] == "/*":
                    depth += 1
                    take(2)
                elif text[i:i + 2] == "*/":
                    depth -= 1
                    take(2)
                    if depth == 0:
                        break
                else:
                    take(1)
            continue
        match = RAW_STR.match(text, i)
        if match and (i == 0 or not (text[i - 1].isalnum() or text[i - 1] == "_")):
            hashes = match.group(1) or ""
            closer = '"' + hashes
            end = text.find(closer, match.end())
            take(n - i if end < 0 else end + len(closer) - i)
            continue
        if peek() == '"' or (peek() == "b" and peek(1) == '"'):
            if peek() == "b":
                take(1)
            take(1)
            while i < n:
                ch = peek()
                if ch == "\\":
                    take(2)
                elif ch == '"':
                    take(1)
                    break
                else:
                    take(1)
            continue
        if peek() == "'":
            end = char_end(text, i)
            if end is not None:
                take(end - i)
                continue
        take(1, blank=False)
    return "".join(out), comments


def char_end(text, i):
    n = len(text)
    j = i + 1
    if j >= n:
        return None
    if text[j] == "\\":
        j += 1
        if j >= n:
            return None
        esc = text[j]
        if esc == "x":
            j += 3
        elif esc == "u" and j + 1 < n and text[j + 1] == "{":
            close = text.find("}", j)
            if close < 0:
                return None
            j = close + 1
        else:
            j += 1
    elif text[j] == "'":
        return None
    else:
        j += 1
    if j < n and text[j] == "'":
        return j + 1
    return None


def load_toml(path):
    with open(path, "rb") as handle:
        return tomllib.load(handle)


def inherited(value):
    return isinstance(value, dict) and value.get("workspace") is True


def resolve(base, raw):
    path = Path(raw)
    return path if path.is_absolute() else Path(base) / path


def check_toml(root, pkg, manifest, findings):
    name = pkg["name"]
    package = manifest.get("package", {})
    for key in WORKSPACE_KEYS:
        if not inherited(package.get(key)):
            findings.append((
                "workspace-inherit", name, str(manifest.get("__path__", "")),
                f"[package].{key} must use {key}.workspace = true, got {package.get(key)!r}",
            ))
    if not inherited(manifest.get("lints")):
        findings.append((
            "workspace-inherit", name, str(manifest.get("__path__", "")),
            "[lints] must use workspace = true",
        ))


def check_root(root_manifest, findings):
    try:
        data = load_toml(root_manifest)
    except (OSError, tomllib.TOMLDecodeError) as err:
        findings.append(("workspace", "-", str(root_manifest), f"cannot read workspace manifest: {err}"))
        return
    workspace = data.get("workspace", {})
    shared = workspace.get("package", {})
    for key in WORKSPACE_KEYS:
        if key not in shared:
            findings.append((
                "workspace", "-", str(root_manifest),
                f"[workspace.package].{key} is not defined",
            ))
    if workspace.get("resolver") != "3":
        findings.append((
            "workspace", "-", str(root_manifest),
            f"[workspace].resolver must be \"3\", got {workspace.get('resolver')!r}",
        ))


def check_deps(pkg, findings):
    name = pkg["name"]
    for dep in pkg.get("dependencies", []):
        if dep.get("kind") == "dev":
            continue
        dep_name = dep.get("name", "")
        if name in NO_SERVER and is_server_dep(dep_name):
            findings.append((
                "server-dep", name, str(pkg.get("manifest_path", "")),
                f"forbidden dependency {dep_name!r} (kind={dep.get('kind') or 'normal'})",
            ))
        renderer_features = {"native", "web", "desktop", "mobile", "liveview"}
        selects_renderer = dep_name == "dioxus" and renderer_features.intersection(dep.get("features", []))
        if name not in RENDERER_OK and (is_renderer(dep_name) or selects_renderer):
            findings.append((
                "renderer-dep", name, str(pkg.get("manifest_path", "")),
                f"renderer dependency {dep_name!r} outside apps (only erpx-launcher may select a renderer)",
            ))


def rust_files(crate_dir):
    files = []
    for path in sorted(crate_dir.rglob("*.rs")):
        if any(part in SKIP_DIRS for part in path.relative_to(crate_dir).parts):
            continue
        files.append(path)
    return files


def check_sources(pkg, server_idents, findings):
    name = pkg["name"]
    manifest_path = Path(pkg.get("manifest_path", ""))
    crate_dir = manifest_path.parent
    if not crate_dir.is_dir():
        findings.append(("source", name, str(manifest_path), "crate directory not found"))
        return
    patterns = []
    if name in NO_SERVER and server_idents:
        alt = "|".join(re.escape(item) for item in sorted(server_idents))
        patterns.append(re.compile(rf"\b(?:{alt})\s*::"))
    for path in rust_files(crate_dir):
        try:
            text = path.read_text(encoding="utf-8", errors="strict")
        except (OSError, UnicodeDecodeError) as err:
            findings.append(("source", name, str(path), f"cannot read source: {err}"))
            continue
        clean, comments = scan_rs(text)
        for line, col, kind in comments:
            findings.append((
                "comment", name, f"{path}:{line}:{col}",
                f"{kind} is not allowed in Foundation crates",
            ))
        if name in NO_SERVER:
            use_spans = []
            for match in USE_RE.finditer(clean):
                use_spans.append(match.span())
                ident = match.group(1)
                if ident in server_idents:
                    line = clean.count("\n", 0, match.start(1)) + 1
                    findings.append((
                        "server-import", name, f"{path}:{line}",
                        f"imports server crate {ident!r}",
                    ))
            for pattern in patterns:
                for match in pattern.finditer(clean):
                    if any(start <= match.start() < end for start, end in use_spans):
                        continue
                    line = clean.count("\n", 0, match.start()) + 1
                    findings.append((
                        "server-import", name, f"{path}:{line}",
                        f"uses server path {match.group(0).strip()!r}",
                    ))


def run_checks(metadata):
    findings = []
    packages = metadata.get("packages", [])
    by_name = {}
    for pkg in packages:
        by_name.setdefault(pkg.get("name", ""), pkg)
    server_idents = set(SERVER_EXTRA)
    for pkg in packages:
        dep_name = pkg.get("name", "")
        if dep_name.endswith("-server"):
            server_idents.add(dep_name.replace("-", "_"))
    workspace_root = Path(metadata.get("workspace_root", "."))
    for name in PACKAGES:
        if name not in by_name:
            findings.append((
                "missing-package", name, "-",
                "expected Foundation crate absent from cargo metadata",
            ))
    root_manifest = workspace_root / "Cargo.toml"
    if root_manifest.is_file():
        check_root(root_manifest, findings)
    else:
        findings.append(("workspace", "-", str(root_manifest), "workspace Cargo.toml not found"))
    for name in PACKAGES:
        pkg = by_name.get(name)
        if pkg is None:
            continue
        manifest_path = resolve(workspace_root, pkg.get("manifest_path", ""))
        pkg = dict(pkg)
        pkg["manifest_path"] = str(manifest_path)
        try:
            manifest = load_toml(manifest_path)
            manifest["__path__"] = str(manifest_path)
        except (OSError, tomllib.TOMLDecodeError) as err:
            findings.append(("workspace-inherit", name, str(manifest_path), f"cannot parse manifest: {err}"))
            manifest = None
        if manifest is not None:
            check_toml(workspace_root, pkg, manifest, findings)
        check_deps(pkg, findings)
        check_sources(pkg, server_idents, findings)
    findings.sort()
    inspected = [name for name in PACKAGES if name in by_name]
    return inspected, findings


def load_metadata(args):
    if args.stdin:
        raw = sys.stdin.read()
        if not raw.strip():
            raise ValueError("no cargo metadata on stdin")
        return json.loads(raw), "stdin"
    if not sys.stdin.isatty():
        raw = sys.stdin.read()
        if raw.strip():
            return json.loads(raw), "stdin"
    command = ["cargo", "metadata", "--format-version", "1", "--no-deps", "--locked"]
    if args.manifest_path:
        command += ["--manifest-path", args.manifest_path]
    result = subprocess.run(command, capture_output=True, text=True, check=False)
    if result.returncode != 0:
        raise ValueError(f"cargo metadata failed ({result.returncode}): {result.stderr.strip()}")
    return json.loads(result.stdout), "cargo"


def clean_source():
    return (
        'pub fn label<\'a>(value: &\'a str) -> &\'a str { value }\n'
        'pub const URL: &str = "https://example.com/a//b";\n'
        'pub const RAW: &str = r#"// not a comment"#;\n'
        "pub const SLASH: char = '/';\n"
        "pub const QUOTE: char = '\\'';\n"
    )


def fixture(tmp, mutate=None):
    root = Path(tmp)
    (root / "Cargo.toml").write_text(
        '[workspace]\nresolver = "3"\n\n[workspace.package]\n'
        'version = "0.1.0"\nedition = "2024"\nrust-version = "1.99.1"\n'
        'license = "Apache-2.0"\npublish = false\n',
        encoding="utf-8",
    )
    packages = []
    deps = {
        "erpx-ui": [{"name": "dioxus", "kind": None}],
        "erpx-client": [{"name": "dioxus", "kind": None}, {"name": "dioxus-web", "kind": "dev"}],
        "erpx-catalog": [],
        "erpx-edge": [{"name": "axum", "kind": None}],
        "erpx-launcher": [{"name": "dioxus-web", "kind": None}],
    }
    sources = {name: clean_source() for name in deps}
    manifests = {}
    for name, dep_list in deps.items():
        crate = root / name
        (crate / "src").mkdir(parents=True)
        text = (
            f'[package]\nname = "{name}"\nversion.workspace = true\n'
            'edition.workspace = true\nrust-version.workspace = true\n'
            'license.workspace = true\npublish.workspace = true\n\n'
            '[lints]\nworkspace = true\n'
        )
        manifests[name] = text
        (crate / "src" / "lib.rs").write_text(sources[name], encoding="utf-8")
        packages.append({
            "name": name,
            "manifest_path": str(crate / "Cargo.toml"),
            "dependencies": dep_list,
        })
    if mutate is not None:
        mutate(root, packages, deps, sources, manifests)
    for name, text in manifests.items():
        (root / name / "Cargo.toml").write_text(text, encoding="utf-8")
    for name, text in sources.items():
        (root / name / "src" / "lib.rs").write_text(text, encoding="utf-8")
    packages.append({"name": "erpx-pos-server", "manifest_path": str(root / "srv/Cargo.toml"), "dependencies": []})
    return {"packages": packages, "workspace_root": str(root)}


def rules_of(findings):
    return {(rule, pkg) for rule, pkg, _, _ in findings}


def self_test():
    failures = []

    def case(label, mutate, expected):
        with tempfile.TemporaryDirectory() as tmp:
            metadata = fixture(tmp, mutate)
            _, findings = run_checks(metadata)
            got = rules_of(findings)
            if expected not in got:
                failures.append(f"{label}: expected {expected} in {sorted(got)}")

    def clean():
        with tempfile.TemporaryDirectory() as tmp:
            _, findings = run_checks(fixture(tmp))
            if findings:
                failures.append(f"clean fixture: expected no findings, got {findings}")

    clean()
    case("server dep", lambda r, p, d, s, m: d["erpx-ui"].append({"name": "erpx-pos-server", "kind": None}), ("server-dep", "erpx-ui"))
    case("renderer dep", lambda r, p, d, s, m: d["erpx-client"].append({"name": "dioxus-web", "kind": None}), ("renderer-dep", "erpx-client"))
    case("renderer feature", lambda r, p, d, s, m: d["erpx-ui"].append({"name": "dioxus", "features": ["native"]}), ("renderer-dep", "erpx-ui"))
    case("literal edition", lambda r, p, d, s, m: m.__setitem__("erpx-catalog", m["erpx-catalog"].replace("edition.workspace = true", 'edition = "2021"')), ("workspace-inherit", "erpx-catalog"))
    case("missing lints", lambda r, p, d, s, m: m.__setitem__("erpx-edge", m["erpx-edge"].replace("[lints]\nworkspace = true\n", "")), ("workspace-inherit", "erpx-edge"))
    case("line comment", lambda r, p, d, s, m: s.__setitem__("erpx-ui", s["erpx-ui"] + "// note\n"), ("comment", "erpx-ui"))
    case("doc comment", lambda r, p, d, s, m: s.__setitem__("erpx-ui", s["erpx-ui"] + "/// note\n"), ("comment", "erpx-ui"))
    case("block comment", lambda r, p, d, s, m: s.__setitem__("erpx-ui", s["erpx-ui"] + "/* a /* b */ c */\n"), ("comment", "erpx-ui"))
    case("server import", lambda r, p, d, s, m: s.__setitem__("erpx-client", "use erpx_pos_server::Charge;\n"), ("server-import", "erpx-client"))
    case("server path", lambda r, p, d, s, m: s.__setitem__("erpx-client", "pub fn f() { let _ = sqlx::query; }\n"), ("server-import", "erpx-client"))
    case("missing package", lambda r, p, d, s, m: p.remove(next(x for x in p if x["name"] == "erpx-edge")), ("missing-package", "erpx-edge"))
    if failures:
        print("self-test FAILED")
        for failure in failures:
            print(f"  {failure}")
        return 1
    print("self-test: 12 cases passed")
    return 0


def main(argv=None):
    parser = argparse.ArgumentParser(
        description="P03-QUALITY Foundation gate: checks erpx-ui, erpx-client, erpx-catalog, erpx-edge, erpx-launcher from cargo metadata (stdin or locked cargo metadata --no-deps).",
    )
    parser.add_argument("--stdin", action="store_true", help="read cargo metadata JSON from stdin")
    parser.add_argument("--manifest-path", help="Cargo.toml path for cargo metadata mode")
    parser.add_argument("--format", choices=("text", "json"), default="text")
    parser.add_argument("--self-test", action="store_true", help="run synthetic-fixture self-tests without cargo or network")
    args = parser.parse_args(argv)
    if args.self_test:
        return self_test()
    try:
        metadata, source = load_metadata(args)
    except (ValueError, json.JSONDecodeError) as err:
        print(f"error: {err}", file=sys.stderr)
        return 2
    inspected, findings = run_checks(metadata)
    if args.format == "json":
        payload = {
            "ok": not findings,
            "source": source,
            "inspected": inspected,
            "findings": [
                {"rule": rule, "package": pkg, "where": where, "message": message}
                for rule, pkg, where, message in findings
            ],
        }
        print(json.dumps(payload, indent=2))
    else:
        for rule, pkg, where, message in findings:
            print(f"FAIL [{rule}] {pkg} {where}: {message}")
        print(f"inspected={','.join(inspected) or '-'} findings={len(findings)} source={source}")
        if not findings:
            print("PASS")
    return 1 if findings else 0


if __name__ == "__main__":
    sys.exit(main())
