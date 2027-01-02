#!/usr/bin/env python3
import argparse
import json
import re
import sys

_MAX = 8192
_LINE = 512
_KEYS = {"kind", "source", "target", "name"}
_KINDS = ("table", "fk", "view")
_NAME = re.compile(r"^[a-z_][a-z0-9_]*\Z")
_EXPECTED = frozenset({
    ("table", "erpx_probe_parent", "erpx_probe_parent", "erpx_probe_parent"),
    ("table", "erpx_probe_child", "erpx_probe_child", "erpx_probe_child"),
    ("table", "erpx_probe_external", "erpx_probe_external", "erpx_probe_external"),
    ("fk", "erpx_probe_child", "erpx_probe_parent", "erpx_probe_child_parent_fk"),
    ("fk", "erpx_probe_external", "erpx_probe_child", "erpx_probe_external_child_fk"),
    ("view", "erpx_probe_view", "erpx_probe_child", "erpx_probe_view"),
    ("view", "erpx_probe_matview", "erpx_probe_view", "erpx_probe_matview"),
})


def _hook(pairs):
    out = {}
    for k, v in pairs:
        if k in out:
            raise ValueError("duplicate key")
        out[k] = v
    return out


def _const(_v):
    raise ValueError("invalid constant")


def verify(raw: bytes) -> bool:
    if not isinstance(raw, (bytes, bytearray, memoryview)) or len(raw) == 0 or len(raw) > _MAX:
        return False
    try:
        text = bytes(raw).decode("utf-8")
    except UnicodeDecodeError:
        return False
    if not text.isascii():
        return False
    for ch in text:
        o = ord(ch)
        if o == 127 or (o < 32 and ch not in "\n\t"):
            return False
    lines = text.split("\n")
    if lines[-1] == "":
        lines.pop()
    if len(lines) != 7:
        return False
    seen = set()
    for line in lines:
        if not line.strip() or len(line) > _LINE:
            return False
        try:
            row = json.loads(line, object_pairs_hook=_hook, parse_constant=_const)
        except (ValueError, RecursionError):
            return False
        if not isinstance(row, dict) or set(row) != _KEYS:
            return False
        kind = row["kind"]
        source = row["source"]
        target = row["target"]
        name = row["name"]
        if not all(isinstance(v, str) and v for v in (kind, source, target, name)):
            return False
        if kind not in _KINDS:
            return False
        if not (_NAME.match(source) and _NAME.match(target) and _NAME.match(name)):
            return False
        if kind == "table" and not (source == target == name):
            return False
        if kind == "view" and name != source:
            return False
        key = (kind, source, target, name)
        if key in seen:
            return False
        seen.add(key)
    return seen == _EXPECTED


def main(argv=None):
    ap = argparse.ArgumentParser(
        prog="check_catalog_fixture.py",
        description=(
            "Offline verifier for psql output of catalog_fixture.sql. "
            "Reads newline-delimited JSON from stdin, validates exactly seven expected objects, "
            "and exits nonzero on failure without printing input rows."
        ),
        epilog=(
            "Usage (bash or zsh, pipefail required so a psql failure propagates):\n"
            "  set -o pipefail\n"
            "  psql -XqAt -v ON_ERROR_STOP=1 -d <disposable-empty-db> -f scripts/testing/product_schema/catalog_fixture.sql | python3 scripts/testing/product_schema/check_catalog_fixture.py\n"
            "Reads only stdin. Each row must be one JSON object with keys exactly kind, source, target, name. "
            "Rejects extra or missing fields, duplicate rows, duplicate JSON keys, and malformed or truncated input."
        ),
        formatter_class=argparse.RawDescriptionHelpFormatter,
    )
    ap.parse_args(argv)
    stream = getattr(sys.stdin, "buffer", sys.stdin)
    raw = stream.read(_MAX + 1)
    if isinstance(raw, str):
        raw = raw.encode("utf-8")
    if verify(raw):
        print("ok: catalog fixture verified")
        return 0
    print("error: catalog fixture verification failed", file=sys.stderr)
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
