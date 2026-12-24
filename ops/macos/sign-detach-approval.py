#!/usr/bin/env python3
import argparse
import os
import re
import shutil
import stat
import struct
import subprocess
import sys
import tempfile
import time
import unicodedata
from pathlib import Path

DOMAIN = b"erpx-detach-successor-approval-v1"
LABEL = b"detach-successor-approval"
STATEMENT = b"replacement-sign-in-approved"
DER_HEAD = bytes.fromhex("302e020100300506032b657004220420")


def fail(msg):
    raise SystemExit(f"error: {msg}")


def ok(v):
    try:
        n = len(v.encode())
    except UnicodeEncodeError:
        return False
    return (
        0 < n <= 200
        and not any(c.isspace() or unicodedata.category(c) == "Cc" for c in v)
    )


def uid_ok(v):
    try:
        n = len(v.encode("utf-16-le")) // 2
    except UnicodeEncodeError:
        return False
    return (
        v != ""
        and n <= 200
        and not any(unicodedata.category(c) == "Cc" for c in v)
    )


def fld(out, b):
    out += struct.pack(">Q", len(b))
    out += b


def num(out, v):
    fld(out, struct.pack(">q", v))


def build(a, at):
    out = bytearray()
    fld(out, DOMAIN)
    fld(out, LABEL)
    fld(out, a.pair_id.encode())
    fld(out, a.holding_id.encode())
    fld(out, a.company_id.encode())
    fld(out, a.initiator_company_id.encode())
    fld(out, a.peer_company_id.encode())
    fld(out, a.initiator_installation_id.encode())
    fld(out, a.peer_installation_id.encode())
    fld(out, a.peer_fingerprint.encode())
    num(out, a.pair_version)
    fld(out, a.agreement_ref.encode())
    fld(out, a.grant_revision.encode())
    fld(out, a.role.encode())
    fld(out, a.person_id.encode())
    fld(out, a.user_id.encode())
    fld(out, a.manifest_ref.encode())
    fld(out, a.rollback_plan_ref.encode())
    fld(out, STATEMENT)
    num(out, at)
    return bytes(out)


def read_key(p):
    try:
        fd = os.open(p, os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0))
    except OSError:
        fail("signing key file cannot be opened")
    try:
        st = os.fstat(fd)
        if not stat.S_ISREG(st.st_mode):
            fail("signing key must be a regular file")
        if st.st_mode & 0o077:
            fail("signing key file must have mode 0600 or stricter")
        if st.st_size == 0 or st.st_size > 8192:
            fail("signing key file has an unsupported size")
        data = b""
        while chunk := os.read(fd, 8192):
            data += chunk
    finally:
        os.close(fd)
    return data


def kind_of(data):
    if len(data) == 32 and not data.startswith(b"-----"):
        return "seed", data
    if re.fullmatch(rb"[0-9a-fA-F]{64}\s*", data):
        return "seed", bytes.fromhex(data.decode().strip())
    if data.lstrip().startswith(b"-----BEGIN") and b"PRIVATE KEY" in data:
        return "pem", None
    if len(data) == 48 and data.startswith(DER_HEAD):
        return "der", None
    fail("signing key must be an Ed25519 PEM private key, DER PKCS8 key, raw 32-byte seed, or 64-char hex seed file")


def write_into(path, data):
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    try:
        os.write(fd, data)
    finally:
        os.close(fd)


def emit(path, data):
    p = Path(path)
    if not p.parent.is_dir():
        fail("output directory does not exist")
    tmp = p.parent / (p.name + ".tmp-sign")
    try:
        write_into(tmp, data)
    except FileExistsError:
        fail("output temporary file already exists")
    os.replace(tmp, p)
    p.chmod(0o600)


def run(exe, args):
    return subprocess.run(
        [exe, *args], stdin=subprocess.DEVNULL, capture_output=True, check=False
    )


def main():
    ap = argparse.ArgumentParser(
        description="Offline Ed25519 signer for a detach successor approval payload. The signature binds the pair, holding, companies, installations, peer fingerprint, agreement, grant revision, role, manifest and rollback plan shown at confirmation."
    )
    ap.add_argument("--pair-id", required=True)
    ap.add_argument("--holding-id", required=True)
    ap.add_argument("--company-id", required=True)
    ap.add_argument("--initiator-company-id", required=True)
    ap.add_argument("--peer-company-id", required=True)
    ap.add_argument("--initiator-installation-id", required=True)
    ap.add_argument("--peer-installation-id", required=True)
    ap.add_argument("--peer-fingerprint", required=True)
    ap.add_argument("--pair-version", required=True, type=int)
    ap.add_argument("--agreement-ref", required=True)
    ap.add_argument("--grant-revision", required=True)
    ap.add_argument("--role", required=True, choices=["branch", "centre"])
    ap.add_argument("--person-id", required=True)
    ap.add_argument("--user-id", required=True)
    ap.add_argument("--manifest-ref", required=True)
    ap.add_argument("--rollback-plan-ref", required=True)
    ap.add_argument("--key-file", required=True, help="Ed25519 private key file with mode 0600. Contents are never printed.")
    ap.add_argument("--signed-at-ms", type=int, default=None, help="Signing time in epoch milliseconds. Defaults to the local clock.")
    ap.add_argument("--out", default=None, help="Write signature hex to this file instead of stdout.")
    ap.add_argument("--payload-out", default=None, help="Write the exact payload bytes to this file for offline audit.")
    ap.add_argument("--yes", action="store_true", help="Explicit approval confirmation in place of the interactive prompt. The summary is still printed first; use only after reading it.")
    a = ap.parse_args()
    for name in ("pair_id", "holding_id", "company_id", "initiator_company_id", "peer_company_id", "initiator_installation_id", "peer_installation_id", "agreement_ref", "grant_revision", "person_id", "manifest_ref", "rollback_plan_ref"):
        if not ok(getattr(a, name)):
            fail(f"invalid --{name.replace('_', '-')}")
    if not ok(a.peer_fingerprint) or not re.fullmatch(r"[0-9a-f]{64}", a.peer_fingerprint):
        fail("invalid --peer-fingerprint")
    if not uid_ok(a.user_id):
        fail("invalid --user-id")
    if a.manifest_ref == a.rollback_plan_ref:
        fail("manifest and rollback refs must differ")
    if not -(2**63) <= a.pair_version <= 2**63 - 1:
        fail("invalid --pair-version")
    at = a.signed_at_ms if a.signed_at_ms is not None else int(time.time() * 1000)
    if at <= 0 or at > 2**63 - 1:
        fail("invalid --signed-at-ms")
    cand = os.environ.get("ERPX_OPENSSL", "openssl")
    exe = shutil.which(cand)
    if exe is None and Path(cand).is_file() and os.access(cand, os.X_OK):
        exe = cand
    if exe is None:
        fail("openssl not found")
    kp = Path(a.key_file)
    data = read_key(kp)
    kind, seed = kind_of(data)
    if (kind == "seed" and not any(seed)) or (kind == "der" and not any(data[-32:])):
        fail("signing seed must not be all zero")
    for opt in (a.out, a.payload_out):
        if opt is not None and Path(opt).resolve() == kp.resolve():
            fail("output must not overwrite the signing key")
    if a.out is not None and a.payload_out is not None and Path(a.out).resolve() == Path(a.payload_out).resolve():
        fail("signature and payload outputs must differ")
    e = sys.stderr
    print("Detach successor approval - signing request", file=e)
    print(f"pair_id: {a.pair_id}", file=e)
    print(f"holding_id: {a.holding_id}", file=e)
    print(f"company_id: {a.company_id}", file=e)
    print(f"initiator_company_id: {a.initiator_company_id}", file=e)
    print(f"peer_company_id: {a.peer_company_id}", file=e)
    print(f"initiator_installation_id: {a.initiator_installation_id}", file=e)
    print(f"peer_installation_id: {a.peer_installation_id}", file=e)
    print(f"peer_fingerprint: {a.peer_fingerprint}", file=e)
    print(f"pair_version: {a.pair_version}", file=e)
    print(f"agreement_ref: {a.agreement_ref}", file=e)
    print(f"grant_revision: {a.grant_revision}", file=e)
    print(f"role: {a.role}", file=e)
    print(f"person_id: {a.person_id}", file=e)
    print(f"user_id: {a.user_id}", file=e)
    print(f"manifest_ref: {a.manifest_ref}", file=e)
    print(f"rollback_plan_ref: {a.rollback_plan_ref}", file=e)
    print(f"signed_at_ms: {at}", file=e)
    print("statement: replacement-sign-in-approved", file=e)
    print(f"signing_key: {kp} (Ed25519, mode 0600, contents never printed)", file=e)
    if not a.yes:
        e.write("Type APPROVE to sign this detachment successor approval: ")
        e.flush()
        if sys.stdin.readline().rstrip("\r\n") != "APPROVE":
            fail("confirmation not given; nothing signed")
    body = build(a, at)
    with tempfile.TemporaryDirectory(prefix="erpx-sign-") as td:
        t = Path(td)
        write_into(t / "payload.bin", body)
        if kind == "seed":
            write_into(t / "key.der", DER_HEAD + seed)
            seed = None
            kf, kf_form, kf_inform = t / "key.der", ["-keyform", "DER"], ["-inform", "DER"]
        elif kind == "der":
            kf, kf_form, kf_inform = kp, ["-keyform", "DER"], ["-inform", "DER"]
        else:
            kf, kf_form, kf_inform = kp, [], []
        chk = run(exe, ["pkey", *kf_inform, "-in", str(kf), "-noout", "-text"])
        if chk.returncode != 0 or b"ED25519" not in chk.stdout.upper():
            fail("signing key is not a readable Ed25519 private key")
        sgn = run(exe, ["pkeyutl", "-sign", "-rawin", *kf_form, "-inkey", str(kf), "-in", str(t / "payload.bin"), "-out", str(t / "sig.bin")])
        if sgn.returncode != 0:
            fail("openssl signing failed")
        sig = (t / "sig.bin").read_bytes()
        if len(sig) != 64:
            fail("openssl produced an unexpected signature length")
        pub = run(exe, ["pkey", *kf_inform, "-in", str(kf), "-pubout"])
        if pub.returncode != 0 or not pub.stdout:
            fail("cannot derive the public key for self-verification")
        write_into(t / "pub.pem", pub.stdout)
        ver = run(exe, ["pkeyutl", "-verify", "-rawin", "-pubin", "-inkey", str(t / "pub.pem"), "-sigfile", str(t / "sig.bin"), "-in", str(t / "payload.bin")])
        if ver.returncode != 0:
            fail("signature self-verification failed; signature withheld")
        hx = sig.hex()
        if a.payload_out is not None:
            emit(a.payload_out, body)
    if a.out is not None:
        emit(a.out, hx.encode())
        print(f"Signed. Signature hex written to {a.out}", file=sys.stderr)
    else:
        print(hx)
        print("Signed. Signature hex written to stdout.", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
