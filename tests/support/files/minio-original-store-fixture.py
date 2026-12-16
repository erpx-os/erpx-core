#!/usr/bin/env python3
"""Seed ephemeral MinIO data, then run a command with the fixture settings.

Invoke as python3 tests/support/files/minio-original-store-fixture.py -- <test command>.
The MinIO server and seed tools run locally. Only the child command receives
the synthetic ERPX_MINIO_PROOF_* settings, and the fixture is removed on exit.
"""

import hashlib
from http.client import HTTPConnection
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import os
from pathlib import Path
import secrets
import shutil
import signal
import socket
import subprocess
import sys
from tempfile import TemporaryDirectory
from threading import Event, Thread
import time
from urllib.error import URLError
from urllib.parse import urlsplit
from urllib.request import ProxyHandler, build_opener


ROOT = Path(__file__).resolve().parent
WORKSPACE = ROOT.parents[2]
SCRATCH = WORKSPACE / ".scratch/dev/minio-original-store"
SEED = ROOT / "minio-original-store-seed.ts"
BUN = shutil.which("bun") or str(Path.home() / ".bun/bin/bun")
API_PORT = 43270
CONSOLE_PORT = 43271
REPLACE_PORT = 43272
NATIVE_TEST = "files_object_store::tests::reads_minio_originals_and_rejects_corruption"


def verify_available(port):
    with socket.socket() as probe:
        probe.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        probe.bind(("127.0.0.1", port))


def wait_ready(service, endpoint):
    opener = build_opener(ProxyHandler({}))
    until = time.monotonic() + 30
    while time.monotonic() < until:
        if service.poll() is not None:
            raise RuntimeError("Isolated MinIO stopped during startup")
        try:
            with opener.open(f"{endpoint}/minio/health/live", timeout=1) as response:
                if response.status == 200:
                    return
        except (URLError, TimeoutError):
            pass
        time.sleep(0.15)
    raise RuntimeError("Isolated MinIO startup timed out")


def terminated(signum, frame):
    raise SystemExit(128 + signum)


def stop_service(service):
    if service.poll() is not None:
        return
    service.terminate()
    try:
        service.wait(timeout=4)
    except subprocess.TimeoutExpired:
        service.kill()
        service.wait(timeout=2)


def replacement_proxy(env):
    suffix = hashlib.sha256(b"proof/replaced").hexdigest()
    endpoint_path = f"/{env['ERPX_MINIO_PROOF_BUCKET']}/environments/local/holdings/h001/{suffix}"
    observed_precondition = Event()
    head_etag = None

    class BeforeGet(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def forward(self):
            nonlocal head_etag
            if urlsplit(self.path).path != endpoint_path:
                self.send_error(404)
                return
            if self.command == "GET":
                subprocess.run(
                    [str(BUN), str(SEED), "replace"],
                    cwd=WORKSPACE, env=env, check=True,
                )
            upstream = HTTPConnection("127.0.0.1", API_PORT, timeout=5)
            try:
                upstream.request(self.command, self.path, headers=dict(self.headers))
                response = upstream.getresponse()
                if self.command == "HEAD" and response.status == 200:
                    head_etag = response.getheader("etag")
                if (self.command == "GET" and response.status == 412
                        and head_etag and self.headers.get("If-Match") == head_etag):
                    observed_precondition.set()
                self.send_response_only(response.status)
                for header, value in response.getheaders():
                    if header.lower() not in ("connection", "transfer-encoding"):
                        self.send_header(header, value)
                self.end_headers()
                if self.command == "GET":
                    self.wfile.write(response.read())
            finally:
                upstream.close()

        do_HEAD = forward
        do_GET = forward

    return ThreadingHTTPServer(("127.0.0.1", REPLACE_PORT), BeforeGet), observed_precondition


def run(args):
    minio = shutil.which("minio")
    if minio is None:
        raise SystemExit("Install the MinIO server executable and make it available on PATH.")
    SCRATCH.mkdir(mode=0o700, parents=True, exist_ok=True)
    for port in (API_PORT, CONSOLE_PORT, REPLACE_PORT):
        verify_available(port)
    signal.signal(signal.SIGTERM, terminated)
    signal.signal(signal.SIGINT, terminated)
    endpoint = f"http://127.0.0.1:{API_PORT}"
    access_key = f"minio-proof-{secrets.token_hex(6)}"
    secret_key = secrets.token_hex(24)
    with TemporaryDirectory(prefix="instance-", dir=SCRATCH) as temporary:
        instance = Path(temporary)
        for name in ("data", "certs", "local"):
            (instance / name).mkdir(mode=0o700)
        env = {
            key: value
            for key, value in os.environ.items()
            if not key.startswith(("MINIO_", "ERPX_MINIO_"))
        }
        service_env = {
            **env,
            "MINIO_ROOT_USER": access_key,
            "MINIO_ROOT_PASSWORD": secret_key,
            "MINIO_BROWSER": "off",
            "MINIO_UPDATE": "off",
        }
        fixture_env = {
            **env,
            "ERPX_MINIO_PROOF_ENDPOINT": endpoint,
            "ERPX_MINIO_PROOF_BUCKET": "erpx-minio-proof",
            "ERPX_MINIO_PROOF_ACCESS_KEY": access_key,
            "ERPX_MINIO_PROOF_SECRET_KEY": secret_key,
            "ERPX_MINIO_PROOF_LOCAL_ROOT": str(instance / "local"),
            "ERPX_MINIO_PROOF_REPLACE_ENDPOINT": f"http://127.0.0.1:{REPLACE_PORT}",
        }
        with (instance / "service.log").open("wb") as log:
            service = subprocess.Popen(
                [
                    minio, "server",
                    "--address", f"127.0.0.1:{API_PORT}",
                    "--console-address", f"127.0.0.1:{CONSOLE_PORT}",
                    "--certs-dir", str(instance / "certs"),
                    "--anonymous", str(instance / "data"),
                ],
                env=service_env,
                stdout=log,
                stderr=subprocess.STDOUT,
            )
            try:
                wait_ready(service, endpoint)
                subprocess.run(
                    [str(BUN), str(SEED)], cwd=WORKSPACE,
                    env=fixture_env, check=True,
                )
                proxy, observed_precondition = replacement_proxy(fixture_env)
                with proxy:
                    proxy_thread = Thread(target=proxy.serve_forever, daemon=True)
                    proxy_thread.start()
                    try:
                        subprocess.run(
                            [str(BUN), str(SEED), "verify-replacement"],
                            cwd=WORKSPACE, env=fixture_env, check=True,
                        )
                        if not observed_precondition.is_set():
                            raise RuntimeError("Fixture failed to observe the signed conditional GET")
                        observed_precondition.clear()
                        if args:
                            result = subprocess.run(args, cwd=WORKSPACE, env=fixture_env)
                            if result.returncode == 0 and NATIVE_TEST in args:
                                if not observed_precondition.is_set():
                                    raise RuntimeError("Native reader did not send the original ETag as If-Match")
                                print("Observed the native If-Match request and MinIO's HTTP 412 response.")
                            return result.returncode
                        return 0
                    finally:
                        proxy.shutdown()
                        proxy_thread.join(timeout=2)
            finally:
                stop_service(service)


if __name__ == "__main__":
    argv = sys.argv[1:]
    raise SystemExit(run(argv[1:] if argv[:1] == ["--"] else argv))
