#!/usr/bin/env python3
import argparse
import os
import secrets as rnd
import shutil
import subprocess
import sys
import urllib.request
from datetime import datetime, timezone
from pathlib import Path


def load_env(path):
    env = {}
    for line in Path(path).read_text().splitlines():
        line = line.strip()
        if line and not line.startswith("#") and "=" in line:
            key, value = line.split("=", 1)
            env[key.strip()] = value.strip()
    return env


def run(cmd, extra_env=None, stdin_text=None, timeout=30):
    env = dict(os.environ)
    if extra_env:
        env.update(extra_env)
    env.pop("DOCKER_HOST", None)
    env.pop("DOCKER_CONTEXT", None)
    proc = subprocess.run(
        cmd, input=stdin_text, capture_output=True, text=True, env=env, timeout=timeout
    )
    return proc.returncode, proc.stdout, proc.stderr


def find_psql():
    candidates = [
        "/opt/homebrew/opt/postgresql@18/bin/psql",
        "/opt/homebrew/opt/postgresql/bin/psql",
        shutil.which("psql") or "",
    ]
    for cand in candidates:
        if cand and Path(cand).is_file():
            return cand
    return None


def main():
    default_secrets = (
        Path(__file__).resolve().parents[2]
        / ".scratch/dev/codex-resume/mac-services/secrets.env"
    )
    parser = argparse.ArgumentParser()
    parser.add_argument("--secrets", default=str(default_secrets))
    parser.add_argument("--context", default="orbstack")
    args = parser.parse_args()

    secrets_path = Path(args.secrets)
    env = load_env(secrets_path)
    work_dir = secrets_path.parent
    token = "macdev-proof-" + rnd.token_hex(8)
    checks = []

    def check(name, ok, detail):
        checks.append((name, bool(ok), detail))
        print(f"{'PASS' if ok else 'FAIL'} {name}: {detail}")

    rc_ep, out_ep, err_ep = run(["docker", "--context", args.context, "context", "inspect", "-f", "{{.Endpoints.docker.Host}}", args.context])
    want_ep = f"unix://{Path.home()}/.orbstack/run/docker.sock"
    ep_ok = args.context == "orbstack" and rc_ep == 0 and out_ep.strip() == want_ep
    check(
        "docker context is orbstack on the exact local socket",
        ep_ok,
        f"context={args.context} endpoint={out_ep.strip() or err_ep.strip()[:120]}",
    )
    if not ep_ok:
        return 1

    pg_port = env["ERPX_MACDEV_PG_PORT"]
    minio_port = env["ERPX_MACDEV_MINIO_PORT"]
    console_port = env["ERPX_MACDEV_MINIO_CONSOLE_PORT"]
    bucket = env["MINIO_BUCKET"]

    psql = find_psql()
    check("psql client present on Mac", psql is not None, psql or "not found")

    if psql:
        base = [psql, "-X", "-h", "127.0.0.1", "-p", pg_port, "-v", "ON_ERROR_STOP=1"]

        rc, _, err = run(
            base + ["-U", env["ERPX_LOCAL_APP_USER"], "-d", env["POSTGRES_DB"], "-c", "SELECT 1"],
            {"PGPASSWORD": "invalid-password-for-proof", "PGCONNECT_TIMEOUT": "5"},
        )
        check("DB rejects wrong app password", rc != 0 and "password authentication failed" in err, f"exit={rc} {err.strip().splitlines()[-1] if err.strip() else ''}")

        sql = (
            "CREATE TEMP TABLE macdev_proof (id integer PRIMARY KEY, note text NOT NULL);\n"
            f"INSERT INTO macdev_proof VALUES (1, '{token}');\n"
            "SELECT note FROM macdev_proof WHERE id = 1;\n"
        )
        rc, out, err = run(
            base + ["-U", env["ERPX_LOCAL_APP_USER"], "-d", env["POSTGRES_DB"], "-At"],
            {"PGPASSWORD": env["ERPX_LOCAL_APP_PASSWORD"], "PGCONNECT_TIMEOUT": "5"},
            stdin_text=sql,
        )
        lines = [ln.strip() for ln in out.splitlines() if ln.strip()]
        check(
            "DB app user authenticated temp-table write/read over loopback",
            rc == 0 and token in lines,
            f"exit={rc} lines={lines} {err.strip()[:200]}",
        )

        rc, out, err = run(
            base
            + [
                "-U",
                env["POSTGRES_USER"],
                "-d",
                env["POSTGRES_DB"],
                "-At",
                "-c",
                "SELECT current_database() || '|' || current_user || '|' || version();",
            ],
            {"PGPASSWORD": env["POSTGRES_PASSWORD"], "PGCONNECT_TIMEOUT": "5"},
        )
        fields = [f.strip() for f in out.strip().split("|")] if rc == 0 else []
        version_ok = len(fields) >= 3 and "PostgreSQL 18.6" in fields[2]
        check(
            "DB owner identity and PostgreSQL 18.6 server version",
            rc == 0 and len(fields) >= 2 and fields[0] == env["POSTGRES_DB"] and fields[1] == env["POSTGRES_USER"],
            f"db/user={fields[:2]} version={fields[2][:60] if len(fields) > 2 else err.strip()[:120]}",
        )
        check("DB server version string is 18.6", version_ok, fields[2][:60] if len(fields) > 2 else "unavailable")
    else:
        check("DB app user authenticated write/read/drop over loopback", False, "psql missing")

    try:
        with urllib.request.urlopen(
            f"http://127.0.0.1:{minio_port}/minio/health/live", timeout=5
        ) as resp:
            health_status = resp.status
    except Exception as exc:
        health_status = f"error: {exc}"
    check("MinIO liveness over Mac loopback", health_status == 200, f"HTTP {health_status}")

    mc = shutil.which("mc")
    check("mc client present on Mac", mc is not None, mc or "not found")
    if mc:
        mc_env = {"MC_CONFIG_DIR": str(work_dir / "mc-config")}
        endpoint = f"http://127.0.0.1:{minio_port}"
        run([mc, "alias", "remove", "macdev"], mc_env)
        rc, _, _ = run(
            [mc, "alias", "set", "macdev", endpoint],
            mc_env,
            stdin_text=f"{env['MINIO_ROOT_USER']}\n{env['MINIO_ROOT_PASSWORD']}\n",
        )
        check("MinIO mc alias set with root credentials via stdin", rc == 0, f"exit={rc}")

        rc_mb, _, err_mb = run([mc, "mb", f"macdev/{bucket}"], mc_env)
        rc_ls, _, _ = run([mc, "ls", f"macdev/{bucket}"], mc_env)
        check(
            "MinIO authenticated bucket create/ensure",
            rc_ls == 0,
            f"mb-exit={rc_mb} ls-exit={rc_ls} {err_mb.strip()[:120]}",
        )

        proof_file = work_dir / "proof" / "hello.txt"
        proof_file.parent.mkdir(parents=True, exist_ok=True)
        proof_file.write_text(token + "\n")
        rc_cp, _, err_cp = run([mc, "cp", str(proof_file), f"macdev/{bucket}/proof/hello.txt"], mc_env)
        rc_cat, out_cat, err_cat = run([mc, "cat", f"macdev/{bucket}/proof/hello.txt"], mc_env)
        check(
            "MinIO authenticated object write/read from Mac",
            rc_cp == 0 and rc_cat == 0 and out_cat.strip() == token,
            f"cp-exit={rc_cp} cat-exit={rc_cat} match={out_cat.strip() == token} {err_cp.strip()[:120]} {err_cat.strip()[:120]}",
        )

        run([mc, "alias", "remove", "macdevbad"], mc_env)
        run(
            [mc, "alias", "set", "macdevbad", endpoint],
            mc_env,
            stdin_text=f"{env['MINIO_ROOT_USER']}\ninvalid-password-for-proof\n",
        )
        rc_bad, _, err_bad = run([mc, "ls", f"macdevbad/{bucket}"], mc_env)
        check("MinIO rejects wrong root password", rc_bad != 0 and rc_ls == 0, f"exit={rc_bad} positive_ls_exit={rc_ls} err={err_bad.strip()[:120]}")

    for container, cport, hport in [
        ("erpx-macdev-postgres-1", "5432", pg_port),
        ("erpx-macdev-minio-1", "9000", minio_port),
        ("erpx-macdev-minio-1", "9001", console_port),
    ]:
        rc, out, err = run(["docker", "--context", args.context, "port", container, cport])
        expected = f"127.0.0.1:{hport}"
        check(
            f"loopback binding {container} {cport} -> {expected}",
            rc == 0 and expected in out,
            out.strip() or err.strip()[:120],
        )

    pre_up_path = work_dir / "pre-up-containers.txt"
    pre_up = (
        [ln.strip() for ln in pre_up_path.read_text().splitlines() if ln.strip()]
        if pre_up_path.is_file()
        else []
    )
    rc_ps, out_ps, _ = run(["docker", "--context", args.context, "ps", "--format", "{{.Names}}"])
    running_now = {ln.strip() for ln in out_ps.splitlines() if ln.strip()} if rc_ps == 0 else set()
    still_running = [name for name in pre_up if name in running_now]
    missing_pre = [name for name in pre_up if name not in running_now]

    images = {}
    for container in ["erpx-macdev-postgres-1", "erpx-macdev-minio-1"]:
        rc_im, out_im, _ = run(
            ["docker", "--context", args.context, "inspect", container, "--format", "{{.Config.Image}} {{.Image}}"]
        )
        images[container] = out_im.strip() if rc_im == 0 else "unavailable"

    mode = oct(secrets_path.stat().st_mode & 0o777)
    passed = sum(1 for _, ok, _ in checks if ok)
    lines = [
        "# Mac development services evidence",
        "",
        f"- Generated (UTC): {datetime.now(timezone.utc).isoformat()}",
        f"- Docker context: {args.context}",
        f"- Compose project: erpx-macdev",
        f"- Private env file: {secrets_path} (mode {mode}, git-ignored, values never printed)",
        f"- PostgreSQL container image (name + id): {images.get('erpx-macdev-postgres-1')}",
        f"- MinIO container image (name + id): {images.get('erpx-macdev-minio-1')} (built locally from official minio/minio source RELEASE.2025-09-07T16-13-09Z; see mac-development.md)",
        f"- Database: {env['POSTGRES_DB']} ports 127.0.0.1:{pg_port}->5432; owner {env['POSTGRES_USER']}; app user {env['ERPX_LOCAL_APP_USER']}",
        f"- MinIO bucket: {bucket} ports 127.0.0.1:{minio_port}->9000, 127.0.0.1:{console_port}->9001",
        f"- Proof token (synthetic, non-secret): {token}",
        "",
        "## Checks",
        "",
    ]
    for name, ok, detail in checks:
        lines.append(f"- {'PASS' if ok else 'FAIL'} {name}: {detail}")
    lines += [
        "",
        "## Pre-existing containers (informational, not controlled by this task)",
        "",
        f"- Snapshot before up: {len(pre_up)} containers",
    ]
    if pre_up:
        lines.append(f"- Still running at proof time: {len(still_running)}/{len(pre_up)}")
        if missing_pre:
            lines.append(f"- Not running at proof time: {', '.join(missing_pre)}")
        else:
            lines.append("- Not running at proof time: none")
    lines += [
        "",
        f"Result: {passed}/{len(checks)} checks passed.",
        "",
    ]
    evidence_path = work_dir / "evidence.md"
    evidence_path.write_text("\n".join(lines))
    print(f"evidence written: {evidence_path}")
    return 0 if passed == len(checks) else 1


if __name__ == "__main__":
    sys.exit(main())
