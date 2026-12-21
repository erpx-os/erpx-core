import argparse
import json
import os
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path

RULE = "cross-product-production-dependency"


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


def scan(meta):
    root = meta.get("workspace_root")
    if not root:
        raise ValueError("metadata has no workspace_root")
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


def main(argv=None):
    parser = argparse.ArgumentParser(prog="rust_product_boundaries.py")
    parser.add_argument("root", nargs="?", default=None)
    parser.add_argument("--metadata", default=None)
    args = parser.parse_args(argv)
    root = Path(args.root) if args.root else Path(__file__).resolve().parents[2]
    try:
        meta = load(root, args.metadata)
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
