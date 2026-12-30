import argparse
import json
import os
import re
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path

RULE = "cross-product-production-dependency"
UI_DIRS = ("ui", "ui-dioxus")
TRAIT_RE = re.compile(r"^\s*pub\s+trait\s+([A-Z]\w*Port)\b", re.M)
IMPL_RE = re.compile(
    r"\bimpl\s*(?:<[^;{}]*?>)?\s*((?:[A-Za-z_]\w*::)*[A-Z]\w*Port)\s+for\s+([A-Z]\w*)",
    re.S,
)
METHOD_RE = re.compile(r"^\s*(?:pub\s+)?(?:async\s+)?(?:unsafe\s+)?fn\s+([A-Za-z_]\w*)")


@dataclass(frozen=True)
class Hit:
    src: str
    src_name: str
    dst: str
    dst_name: str
    dep: str
    rename: str | None
    cfg: str | None


def pid(rel):
    parts = rel.parts
    if len(parts) > 1 and parts[0] == "products":
        return parts[1]
    return None


def rel_dir(path, root):
    real = Path(os.path.realpath(path))
    try:
        return real.relative_to(Path(os.path.realpath(root)))
    except ValueError:
        return None


def manifest(rel):
    return (rel / "Cargo.toml").as_posix()


def mdir(path, root):
    rel = rel_dir(path, root)
    return rel.parent if rel is not None else None


def resolve(dep, root, by_dir, by_name):
    path = dep.get("path")
    if path:
        pkg = by_dir.get(os.path.realpath(path))
        if pkg is not None:
            return pkg, mdir(pkg["manifest_path"], root)
        return None, rel_dir(path, root)
    if dep.get("source") is None:
        pkg = by_name.get(dep.get("name"))
        if pkg is not None:
            return pkg, mdir(pkg["manifest_path"], root)
    return None, None


def members(meta):
    ids = set(meta.get("workspace_members") or [])
    pkgs = meta.get("packages") or []
    if ids:
        return [p for p in pkgs if p.get("id") in ids]
    return list(pkgs)


def check(meta):
    if not isinstance(meta, dict):
        raise ValueError("metadata must be an object")
    root = meta.get("workspace_root")
    if not isinstance(root, str) or not root:
        raise ValueError("metadata has no workspace_root")
    pkgs = meta.get("packages")
    if not isinstance(pkgs, list) or not pkgs:
        raise ValueError("metadata packages must be a non-empty list")
    seen = set()
    for pkg in pkgs:
        if not isinstance(pkg, dict):
            raise ValueError("metadata package must be an object")
        for field in ("id", "name", "manifest_path"):
            if not isinstance(pkg.get(field), str) or not pkg.get(field):
                raise ValueError(f"metadata package {field} must be a non-empty string")
        if pkg["id"] in seen:
            raise ValueError(f"metadata duplicate package id {pkg['id']}")
        seen.add(pkg["id"])
        deps = pkg.get("dependencies")
        if deps is not None:
            if not isinstance(deps, list):
                raise ValueError("metadata package dependencies must be a list")
            for dep in deps:
                if not isinstance(dep, dict) or not isinstance(dep.get("name"), str) or not dep.get("name"):
                    raise ValueError("metadata dependency name must be a non-empty string")
                for field in ("path", "kind", "rename", "target", "source"):
                    if dep.get(field) is not None and not isinstance(dep.get(field), str):
                        raise ValueError(f"metadata dependency {field} must be a string")
    ids = meta.get("workspace_members")
    if ids is not None:
        if not isinstance(ids, list) or any(not isinstance(i, str) or not i for i in ids):
            raise ValueError("metadata workspace_members must be a list of strings")
        if len(set(ids)) != len(ids):
            raise ValueError("metadata duplicate workspace member id")
        unknown = sorted(set(ids) - seen)
        if unknown:
            raise ValueError(f"metadata workspace member unknown package id {unknown[0]}")
    names = set()
    dirs = set()
    bins = {}
    for pkg in members(meta):
        if pkg["name"] in names:
            raise ValueError(f"metadata duplicate workspace package name {pkg['name']}")
        names.add(pkg["name"])
        crate_dir = os.path.realpath(Path(pkg["manifest_path"]).parent)
        if crate_dir in dirs:
            raise ValueError(f"metadata duplicate workspace package directory {crate_dir}")
        dirs.add(crate_dir)
        for target in pkg.get("targets") or []:
            if not isinstance(target, dict) or "bin" not in (target.get("kind") or []):
                continue
            bname = target.get("name")
            if not isinstance(bname, str) or not bname:
                continue
            if bname in bins:
                prev, prev_manifest = bins[bname]
                raise ValueError(
                    f"metadata duplicate workspace binary name {bname}: "
                    f"{prev} ({prev_manifest}), {pkg['name']} ({pkg['manifest_path']})"
                )
            bins[bname] = (pkg["name"], pkg["manifest_path"])


def scan(meta):
    check(meta)
    root = meta.get("workspace_root")
    pkgs = members(meta)
    by_dir = {}
    by_name = {}
    for pkg in pkgs:
        by_dir[os.path.realpath(Path(pkg["manifest_path"]).parent)] = pkg
        by_name[pkg["name"]] = pkg
    found = []
    prod = 0
    for pkg in pkgs:
        src_rel = rel_dir(pkg["manifest_path"], root)
        if src_rel is None:
            continue
        src_dir = src_rel.parent
        src_pid = pid(src_dir)
        for dep in pkg.get("dependencies") or []:
            if dep.get("kind") is not None:
                continue
            prod += 1
            if src_pid is None:
                continue
            tgt, tgt_rel = resolve(dep, root, by_dir, by_name)
            if tgt_rel is None:
                continue
            dst_pid = pid(tgt_rel)
            if dst_pid is None or dst_pid == src_pid:
                continue
            found.append(
                Hit(
                    manifest(src_dir),
                    pkg["name"],
                    manifest(tgt_rel),
                    tgt["name"] if tgt is not None else dep.get("name", "?"),
                    dep.get("name", "?"),
                    dep.get("rename"),
                    dep.get("target"),
                )
            )
    found.sort(key=lambda h: (h.src, h.dst, h.dep, h.rename or "", h.cfg or ""))
    return found, len(pkgs), prod


def hits(meta):
    return scan(meta)[0]


def fmt(hit):
    extra = ""
    if hit.rename:
        extra += f" renamed as '{hit.rename}'"
    if hit.cfg:
        extra += f" for target '{hit.cfg}'"
    return (
        f"{RULE}: {hit.src} ({hit.src_name}) depends on {hit.dst} ({hit.dst_name}) "
        f"via production dependency '{hit.dep}'{extra}; "
        "depend on a platform/ contract instead, or move the shared contract under platform/"
    )


def load(root, meta_path=None):
    if meta_path:
        return json.loads(Path(meta_path).read_text(encoding="utf-8"))
    manifest_path = Path(root) / "Cargo.toml"
    run = subprocess.run(
        [
            "cargo",
            "metadata",
            "--no-deps",
            "--locked",
            "--format-version",
            "1",
            "--manifest-path",
            str(manifest_path),
        ],
        capture_output=True,
        text=True,
    )
    if run.returncode != 0:
        raise RuntimeError(run.stderr.strip() or "cargo metadata failed")
    return json.loads(run.stdout)


def is_test_rel(rel):
    parts = rel.parts
    name = parts[-1] if parts else ""
    return "tests" in parts or name.endswith("_tests.rs") or name.endswith("_test.rs")


def test_flags(text):
    flags = []
    depth = 0
    pending = False
    stack = []
    for line in text.splitlines():
        stripped = line.strip()
        while stack and depth <= stack[-1]:
            stack.pop()
        active = bool(stack)
        if stripped.startswith("#[cfg(test)]"):
            if re.search(r"\bimpl\b", stripped):
                stack.append(depth)
                flags.append(True)
            elif re.search(r"\bmod\s+\w+\s*\{", stripped):
                stack.append(depth)
                flags.append(True)
            else:
                pending = True
                flags.append(active)
        elif pending and re.match(r"(?:pub\s+)?mod\s+[A-Za-z_]\w*", stripped):
            stack.append(depth)
            flags.append(True)
            pending = False
        elif pending and re.search(r"\bimpl\b", stripped):
            stack.append(depth)
            flags.append(True)
            pending = False
        else:
            if pending and stripped and not stripped.startswith("#["):
                pending = False
            flags.append(active)
        depth += line.count("{") - line.count("}")
    return flags


def trait_methods(text, start):
    lines = text.splitlines()
    start_line = text[:start].count("\n")
    depth = 0
    opened = False
    methods = []
    for line in lines[start_line:]:
        before = depth
        depth += line.count("{") - line.count("}")
        if not opened:
            if depth > before:
                opened = True
            continue
        if before == 1:
            found = METHOD_RE.match(line)
            if found:
                methods.append(found.group(1))
        if depth == 0:
            break
    return methods


def rel_posix(path, root):
    try:
        return path.relative_to(root).as_posix()
    except ValueError:
        return Path(os.path.relpath(path, root)).as_posix()


def scan_traits(abs_dir, crate_rel, root):
    src = abs_dir / "src"
    found = []
    if not src.is_dir():
        return found
    for path in sorted(src.rglob("*.rs")):
        if "target" in path.parts:
            continue
        text = path.read_text(encoding="utf-8", errors="replace")
        rel = rel_posix(path, root)
        for match in TRAIT_RE.finditer(text):
            found.append(
                {
                    "trait": match.group(1),
                    "file": rel,
                    "line": text[: match.start()].count("\n") + 1,
                    "crate": crate_rel,
                    "methods": trait_methods(text, match.start()),
                }
            )
    found.sort(key=lambda item: (item["trait"], item["file"], item["line"]))
    return found


def scan_impls(meta, root, trait_owners):
    production = {}
    test = {}
    seen = set()
    for pkg in members(meta):
        manifest_path = Path(pkg["manifest_path"])
        mrel = rel_dir(manifest_path, meta.get("workspace_root") or root)
        if mrel is None:
            continue
        crate_rel = mrel.parent
        if not crate_rel.parts or crate_rel.parts[0] not in ("products", "platform", "apps"):
            continue
        pkg_dir = manifest_path.parent
        for sub in ("src", "tests"):
            base = pkg_dir / sub
            if not base.is_dir():
                continue
            for path in sorted(base.rglob("*.rs")):
                if "target" in path.parts:
                    continue
                rel = Path(rel_posix(path, root))
                text = path.read_text(encoding="utf-8", errors="replace")
                flags = test_flags(text) if sub == "src" else None
                path_test = sub == "tests" or is_test_rel(rel)
                for match in IMPL_RE.finditer(text):
                    segments = match.group(1).split("::")
                    trait = segments[-1]
                    owners = trait_owners.get(trait)
                    if owners is None:
                        continue
                    qualifier = segments[:-1]
                    if qualifier:
                        first = qualifier[0]
                        if first == "crate":
                            if crate_rel.as_posix() not in owners["dirs"]:
                                continue
                        elif first.replace("-", "_") not in owners["packages"]:
                            continue
                    elif crate_rel.as_posix() not in owners["dirs"]:
                        continue
                    line_no = text[: match.start()].count("\n") + 1
                    key = (trait, match.group(2), rel.as_posix(), line_no)
                    if key in seen:
                        continue
                    seen.add(key)
                    entry = {
                        "type": match.group(2),
                        "file": rel.as_posix(),
                        "line": line_no,
                        "crate": crate_rel.as_posix(),
                        "package": pkg["name"],
                    }
                    is_test = path_test or (
                        flags is not None and line_no - 1 < len(flags) and flags[line_no - 1]
                    )
                    (test if is_test else production).setdefault(trait, []).append(entry)
    for group in (production, test):
        for trait in group:
            group[trait].sort(key=lambda item: (item["type"], item["file"], item["line"]))
    return production, test


def inventory(meta):
    found, pkg_count, prod_count = scan(meta)
    root = Path(meta["workspace_root"])
    meta_crates = {}
    for pkg in members(meta):
        mrel = rel_dir(pkg["manifest_path"], root)
        if mrel is None:
            continue
        crate_dir = mrel.parent
        parts = crate_dir.parts
        if len(parts) == 3 and parts[0] == "products" and parts[2] in UI_DIRS:
            meta_crates.setdefault(parts[1], []).append(
                {
                    "dir": crate_dir.as_posix(),
                    "manifest": mrel.as_posix(),
                    "package": pkg["name"],
                }
            )
    disk_crates = {}
    disk_products = set()
    products_dir = root / "products"
    if products_dir.is_dir():
        for product_dir in sorted(products_dir.iterdir()):
            if not product_dir.is_dir():
                continue
            disk_products.add(product_dir.name)
            for sub in UI_DIRS:
                if (product_dir / sub / "Cargo.toml").is_file():
                    rel = rel_posix(product_dir / sub, root)
                    disk_crates.setdefault(product_dir.name, []).append(rel)
    gaps = []
    products = []
    definitions = []
    for product in sorted(set(meta_crates) | set(disk_crates) | disk_products):
        crates = {}
        for crate in meta_crates.get(product, []):
            crates[crate["dir"]] = crate
        for rel in disk_crates.get(product, []):
            if rel not in crates:
                gaps.append(
                    {
                        "kind": "rust_ui_crate_not_in_workspace",
                        "product": product,
                        "crate": rel,
                    }
                )
                crates[rel] = {"dir": rel, "manifest": f"{rel}/Cargo.toml", "package": None}
        crate_list = [crates[key] for key in sorted(crates)]
        if not crate_list:
            gaps.append({"kind": "missing_rust_ui_crate", "product": product})
        elif len(crate_list) > 1:
            gaps.append({"kind": "multiple_rust_ui_crates", "product": product})
        product_defs = []
        for crate in crate_list:
            crate_defs = scan_traits(root / crate["dir"], crate["dir"], root)
            if not crate_defs:
                gaps.append(
                    {
                        "kind": "rust_ui_crate_without_port",
                        "product": product,
                        "crate": crate["dir"],
                    }
                )
            product_defs.extend(crate_defs)
        definitions.extend(product_defs)
        products.append(
            {
                "product": product,
                "crates": crate_list,
                "traits": sorted({item["trait"] for item in product_defs}),
            }
        )
    trait_names = sorted({item["trait"] for item in definitions})
    crate_packages = {
        crate["dir"]: crate["package"]
        for item in products
        for crate in item["crates"]
        if crate["package"]
    }
    trait_owners = {}
    for item in definitions:
        owner = trait_owners.setdefault(item["trait"], {"packages": set(), "dirs": set()})
        owner["dirs"].add(item["crate"])
        package = crate_packages.get(item["crate"])
        if package:
            owner["packages"].add(package.replace("-", "_"))
    production, test_doubles = scan_impls(meta, root, trait_owners)
    ports = []
    for trait in trait_names:
        trait_defs = sorted(
            (item for item in definitions if item["trait"] == trait),
            key=lambda item: (item["file"], item["line"]),
        )
        owners = sorted({Path(item["crate"]).parts[1] for item in trait_defs})
        prod = production.get(trait, [])
        if not prod:
            gaps.append(
                {
                    "kind": "port_trait_without_production_adapter",
                    "trait": trait,
                    "products": owners,
                }
            )
        ports.append(
            {
                "trait": trait,
                "products": owners,
                "definitions": trait_defs,
                "production_adapters": prod,
                "test_doubles": test_doubles.get(trait, []),
            }
        )
    trait_groups = {}
    for item in definitions:
        trait_groups.setdefault((item["trait"], item["crate"]), []).append(item)
    duplicate_traits = [
        {
            "trait": trait,
            "crate": crate,
            "definitions": [
                {"file": item["file"], "line": item["line"], "crate": item["crate"]}
                for item in sorted(items, key=lambda x: (x["file"], x["line"]))
            ],
        }
        for (trait, crate), items in sorted(trait_groups.items())
        if len(items) > 1
    ]
    adapter_groups = {}
    for port in ports:
        for item in port["production_adapters"]:
            key = (port["trait"], item["crate"], item["type"])
            adapter_groups.setdefault(key, []).append(item)
    duplicate_adapters = [
        {
            "trait": trait,
            "crate": crate,
            "type": typ,
            "adapters": sorted(items, key=lambda x: (x["file"], x["line"])),
        }
        for (trait, crate, typ), items in sorted(adapter_groups.items())
        if len(items) > 1
    ]
    gaps.sort(
        key=lambda item: (
            item["kind"],
            item.get("product", ""),
            item.get("trait", ""),
            item.get("crate", ""),
        )
    )
    return {
        "products": products,
        "ports": ports,
        "duplicates": {
            "trait_definitions": duplicate_traits,
            "production_adapters": duplicate_adapters,
        },
        "gaps": gaps,
        "violations": [
            {
                "src": hit.src,
                "src_name": hit.src_name,
                "dst": hit.dst,
                "dst_name": hit.dst_name,
                "dep": hit.dep,
                "rename": hit.rename,
                "cfg": hit.cfg,
            }
            for hit in found
        ],
        "summary": {
            "workspace_packages": pkg_count,
            "production_edges": prod_count,
            "products": len(products),
            "rust_ui_crates": sum(len(item["crates"]) for item in products),
            "ports": len(ports),
            "production_adapters": sum(len(item["production_adapters"]) for item in ports),
            "test_doubles": sum(len(item["test_doubles"]) for item in ports),
            "duplicate_trait_definitions": len(duplicate_traits),
            "duplicate_production_adapter_ports": len(duplicate_adapters),
            "gaps": len(gaps),
            "violations": len(found),
        },
    }


def main(argv=None):
    parser = argparse.ArgumentParser(prog="rust_product_boundaries.py")
    parser.add_argument("root", nargs="?", default=None)
    parser.add_argument("--metadata", default=None)
    parser.add_argument("--inventory", action="store_true")
    args = parser.parse_args(argv)
    root = Path(args.root) if args.root else Path(__file__).resolve().parents[2]
    try:
        meta = load(root, args.metadata)
        if args.inventory:
            inv = inventory(meta)
            print(json.dumps(inv, indent=2, sort_keys=True))
            traits = inv["duplicates"]["trait_definitions"]
            adapters = inv["duplicates"]["production_adapters"]
            if inv["gaps"] or traits or adapters or inv["violations"]:
                print(
                    f"rust_product_boundaries: inventory failed: {len(inv['gaps'])} gap(s), "
                    f"{len(traits)} duplicate trait definition(s), "
                    f"{len(adapters)} duplicate production adapter(s), "
                    f"{len(inv['violations'])} violation(s)",
                    file=sys.stderr,
                )
                return 1
            return 0
        found, pkg_count, prod_count = scan(meta)
    except Exception as error:
        print(f"rust_product_boundaries: {error}", file=sys.stderr)
        return 2
    if found:
        for hit in found:
            print(fmt(hit), file=sys.stderr)
        print(
            f"rust_product_boundaries: {len(found)} violation(s) in {pkg_count} workspace packages",
            file=sys.stderr,
        )
        return 1
    print(
        f"Rust product boundaries passed: {pkg_count} workspace packages, "
        f"{prod_count} production edges checked, no cross-product production dependencies under {root}."
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
