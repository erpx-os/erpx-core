import contextlib
import importlib.util
import io
import json
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parents[3]
SCRIPT = ROOT / "scripts/local/workspace_build.py"
FIXTURES = ROOT / ".scratch/dev/coordination/drain23/buildtests51"
HELPER = "import sys,time\nlog=sys.argv[1]; delay=float(sys.argv[2])\nopen(log,'a').write(f'S {time.time():.3f}\\n')\ntime.sleep(delay)\nopen(log,'a').write(f'E {time.time():.3f}\\n')\n"


def load(path):
    spec = importlib.util.spec_from_file_location("workspace_build", path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


class FakeProc:
    pid = 424242

    def __init__(self, rc):
        self.rc = rc

    def wait(self):
        return self.rc


class WorkspaceBuild(unittest.TestCase):
    def setUp(self):
        FIXTURES.mkdir(parents=True, exist_ok=True)
        self.tmp = tempfile.TemporaryDirectory(dir=FIXTURES)
        self.addCleanup(self.tmp.cleanup)
        self.ws = Path(self.tmp.name).resolve() / "ws"
        (self.ws / "scripts/local").mkdir(parents=True)
        (self.ws / ".cargo").mkdir()
        (self.ws / ".cargo/config.toml").write_text("")
        (self.ws / "Cargo.toml").write_text("")
        self.script = self.ws / "scripts/local/workspace_build.py"
        shutil.copyfile(SCRIPT, self.script)
        self.mod = load(self.script)
        self.old_cwd = Path.cwd()
        self.addCleanup(os.chdir, self.old_cwd)
        os.chdir(self.ws)
        self.env_patch = mock.patch.dict(os.environ, {}, clear=False)
        self.env_patch.start()
        self.addCleanup(self.env_patch.stop)
        for key in ("CARGO_TARGET_DIR", "CARGO_BUILD_TARGET_DIR", "SCCACHE_DIR", "SCCACHE_SERVER_UDS", "SCCACHE_SERVER_PORT", "SCCACHE_START_SERVER", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "CARGO_BUILD_RUSTC_WRAPPER", "ERPX_VERIFICATION_LEASE", "ERPX_BUILD_PURPOSE", "ERPX_BUILD_ACCEPTANCE", "ERPX_VERIFICATION_RESOURCE", "ERPX_WORKER_ID", "ERPX_COORDINATION_DIR", "ERPX_CI_CARGO_PROFILE", "ERPX_BUILD_LANE", "CARGO_BUILD_JOBS", "SCCACHE_CACHE_SIZE"):
            os.environ.pop(key, None)
        self.calls = []
        self.ensure_calls = []

    def fake_popen(self, rc=0):
        def run(cmd, **kw):
            self.calls.append((list(cmd), dict(kw.get("env", {}))))
            return FakeProc(rc)
        return run

    def run_main(self, args, rc=0):
        with mock.patch.object(self.mod.subprocess, "Popen", side_effect=self.fake_popen(rc)), mock.patch.object(self.mod, "ensure_sccache", lambda env, sdir: self.ensure_calls.append((dict(env), sdir))):
            return self.mod.main(args)

    def target_root(self):
        return (self.ws / "target").resolve()

    def test_usage(self):
        self.assertEqual(self.mod.main(["--help"]), 0)
        self.assertEqual(self.mod.main(["-h"]), 0)
        self.assertEqual(self.mod.main(["cargo", "check"]), 2)
        self.assertEqual(self.mod.main(["--"]), 2)

    def test_default_env(self):
        self.assertEqual(self.run_main(["--", "echo", "hi"]), 0)
        cmd, env = self.calls[0]
        self.assertEqual(cmd, ["echo", "hi"])
        tr = self.target_root()
        self.assertEqual(env["CARGO_TARGET_DIR"], str(tr))
        self.assertEqual(env["SCCACHE_DIR"], str(tr / "sccache"))
        self.assertNotIn("SCCACHE_START_SERVER", env)
        self.assertEqual(self.ensure_calls, [])
        self.assertTrue(tr.is_dir())
        self.assertTrue((tr / ".workspace-build.lock").is_file())

    def test_cargo_env_sets_start_server_and_uds(self):
        (self.ws / ".cargo/config.toml").write_text('rustc-wrapper = "sccache"\n')
        self.assertEqual(self.run_main(["--", "cargo", "check"]), 0)
        env = self.calls[0][1]
        tr = self.target_root()
        self.assertNotIn("SCCACHE_START_SERVER", env)
        uds = env.get("SCCACHE_SERVER_UDS", "")
        if uds:
            self.assertTrue(Path(uds).is_relative_to(tr))
            self.assertNotIn("SCCACHE_SERVER_PORT", env)
        else:
            self.assertTrue(env.get("SCCACHE_SERVER_PORT", "").isdigit())
        self.assertEqual(len(self.ensure_calls), 1)

    def test_start_server_cleared_for_child(self):
        (self.ws / ".cargo/config.toml").write_text('rustc-wrapper = "sccache"\n')
        for value in ("0", "1"):
            with self.subTest(value=value):
                self.calls.clear()
                with mock.patch.dict(os.environ, {"SCCACHE_START_SERVER": value}):
                    self.assertEqual(self.run_main(["--", "cargo", "check"]), 0)
                self.assertNotIn("SCCACHE_START_SERVER", self.calls[0][1])
        with mock.patch.dict(os.environ, {"SCCACHE_START_SERVER": "1"}):
            self.assertEqual(self.run_main(["--", "echo"]), 0)
        self.assertNotIn("SCCACHE_START_SERVER", self.calls[-1][1])

    def test_wrapper_optout_skips_ensure_and_start_server(self):
        (self.ws / ".cargo/config.toml").write_text('rustc-wrapper = "sccache"\n')
        for key in ("RUSTC_WRAPPER", "CARGO_BUILD_RUSTC_WRAPPER"):
            with self.subTest(key=key):
                self.calls.clear()
                self.ensure_calls.clear()
                with mock.patch.dict(os.environ, {key: ""}):
                    self.assertEqual(self.run_main(["--", "cargo", "check"]), 0)
                self.assertEqual(self.ensure_calls, [])
                self.assertNotIn("SCCACHE_START_SERVER", self.calls[0][1])

    def test_external_port_overridden_when_needed(self):
        (self.ws / ".cargo/config.toml").write_text('rustc-wrapper = "sccache"\n')
        os.environ["SCCACHE_SERVER_PORT"] = "29999"
        self.assertEqual(self.run_main(["--", "cargo", "check"]), 0)
        env = self.calls[0][1]
        self.assertNotEqual(env.get("SCCACHE_SERVER_PORT"), "29999")
        self.assertTrue(env.get("SCCACHE_SERVER_PORT", "").isdigit() or bool(env.get("SCCACHE_SERVER_UDS")))

    def test_custom_inside_env(self):
        os.environ["CARGO_TARGET_DIR"] = "target/custom"
        os.environ["CARGO_BUILD_TARGET_DIR"] = "target/other"
        os.environ["SCCACHE_DIR"] = "target/cache"
        self.assertEqual(self.run_main(["--", "echo"]), 0)
        env = self.calls[0][1]
        self.assertEqual(env["CARGO_TARGET_DIR"], str(self.target_root() / "custom"))
        self.assertEqual(env["CARGO_BUILD_TARGET_DIR"], str(self.target_root() / "other"))
        self.assertEqual(Path(env["SCCACHE_DIR"]), self.target_root() / "cache")
        self.assertTrue((self.target_root() / "custom").is_dir())

    def test_target_dir_arg_inside(self):
        self.assertEqual(self.run_main(["--", "cargo", "--target-dir=target/td"]), 0)
        self.assertEqual(self.run_main(["--", "cargo", "--target-dir", "target/td2"]), 0)
        self.assertEqual(len(self.calls), 2)
        self.assertEqual(self.calls[0][0], ["cargo", "--target-dir=" + str(self.target_root() / "td")])
        self.assertEqual(self.calls[1][0], ["cargo", "--target-dir", str(self.target_root() / "td2")])

    def test_cwd_subdir_canonicalizes(self):
        sub = self.ws / "sub"
        sub.mkdir()
        os.chdir(sub)
        with mock.patch.dict(os.environ, {"CARGO_BUILD_TARGET_DIR": "../target/other"}):
            self.assertEqual(self.run_main(["--", "cargo", "--target-dir=../target/td"]), 0)
        cmd, env = self.calls[0]
        self.assertEqual(env["CARGO_BUILD_TARGET_DIR"], str(self.target_root() / "other"))
        self.assertEqual(cmd, ["cargo", "--target-dir=" + str(self.target_root() / "td")])

    def test_target_dir_after_separator_ignored(self):
        self.assertEqual(self.run_main(["--", "cargo", "rustc", "--", "--target-dir=/tmp/evil"]), 0)
        self.assertEqual(self.run_main(["--", "cargo", "rustc", "--", "--target-dir", "../evil"]), 0)
        self.assertEqual(len(self.calls), 2)

    def test_escape_env(self):
        cases = [
            ("CARGO_TARGET_DIR", "/tmp/evil-target"),
            ("CARGO_TARGET_DIR", "../evil"),
            ("CARGO_TARGET_DIR", "target/../outside"),
            ("CARGO_TARGET_DIR", str(self.ws / "target_evil")),
            ("CARGO_BUILD_TARGET_DIR", "/tmp/evil"),
            ("SCCACHE_DIR", "/tmp/evil-cache"),
            ("SCCACHE_DIR", "../cache"),
            ("SCCACHE_SERVER_UDS", "/tmp/evil.sock"),
        ]
        for key, value in cases:
            with self.subTest(key=key, value=value):
                self.calls.clear()
                with mock.patch.dict(os.environ, {key: value}):
                    with self.assertRaises(SystemExit) as cm:
                        self.run_main(["--", "echo"])
                self.assertEqual(cm.exception.code, 2)
                self.assertEqual(self.calls, [])

    def test_escape_target_dir_arg(self):
        for args in (["--", "cargo", "--target-dir=/tmp/evil"], ["--", "cargo", "--target-dir", "../evil"], ["--", "cargo", "--target-dir=target/../../evil"]):
            with self.subTest(args=args):
                self.calls.clear()
                with self.assertRaises(SystemExit) as cm:
                    self.run_main(args)
                self.assertEqual(cm.exception.code, 2)
                self.assertEqual(self.calls, [])

    def test_symlink_escape(self):
        outside = Path(self.tmp.name).resolve() / "outside"
        outside.mkdir()
        (self.target_root()).mkdir(parents=True, exist_ok=True)
        (self.target_root() / "link").symlink_to(outside, target_is_directory=True)
        with mock.patch.dict(os.environ, {"CARGO_TARGET_DIR": "target/link/sub"}):
            with self.assertRaises(SystemExit) as cm:
                self.run_main(["--", "echo"])
        self.assertEqual(cm.exception.code, 2)
        self.assertEqual(self.calls, [])

    def test_post_lock_symlink_swap_rejected(self):
        outside = Path(self.tmp.name).resolve() / "outside2"
        outside.mkdir()
        tr = self.target_root()
        (tr / "real").mkdir(parents=True)
        link = tr / "link"
        link.symlink_to(tr / "real", target_is_directory=True)
        orig_flock = self.mod.fcntl.flock
        def swapping_flock(fd, op):
            link.unlink()
            link.symlink_to(outside, target_is_directory=True)
            return orig_flock(fd, op)
        with mock.patch.dict(os.environ, {"CARGO_TARGET_DIR": "target/link/sub"}), mock.patch.object(self.mod.fcntl, "flock", side_effect=swapping_flock):
            with self.assertRaises(SystemExit) as cm:
                self.run_main(["--", "echo"])
        self.assertEqual(cm.exception.code, 2)
        self.assertEqual(self.calls, [])

    def test_exit_propagation(self):
        self.assertEqual(self.run_main(["--", "echo"], rc=7), 7)
        self.assertEqual(self.run_main(["--", "echo"], rc=-9), 137)

    def test_root_and_inside(self):
        self.assertEqual(self.mod.root(), self.ws.resolve())
        tr = self.target_root()
        self.assertTrue(self.mod.inside(tr, tr))
        self.assertTrue(self.mod.inside(tr / "a/b", tr))
        self.assertFalse(self.mod.inside(self.ws.resolve() / "target_evil", tr))
        self.assertFalse(self.mod.inside(tr.parent, tr))

    def test_needs_sccache(self):
        (self.ws / ".cargo/config.toml").write_text('rustc-wrapper = "sccache"\n')
        for argv0 in ("cargo", "rustc", "dx", "dioxus", "sccache"):
            self.assertTrue(self.mod.needs_sccache([argv0], {}, self.ws))
        self.assertFalse(self.mod.needs_sccache(["echo"], {}, self.ws))
        self.assertTrue(self.mod.needs_sccache(["echo"], {"RUSTC_WRAPPER": "/x/sccache"}, self.ws))
        self.assertTrue(self.mod.needs_sccache(["echo"], {"CARGO_BUILD_RUSTC_WRAPPER": "/x/sccache"}, self.ws))
        self.assertFalse(self.mod.needs_sccache(["cargo"], {"RUSTC_WRAPPER": ""}, self.ws))
        self.assertFalse(self.mod.needs_sccache(["cargo"], {"CARGO_BUILD_RUSTC_WRAPPER": ""}, self.ws))
        self.assertFalse(self.mod.needs_sccache(["cargo"], {"RUSTC_WRAPPER": "/x/other-wrapper"}, self.ws))
        (self.ws / ".cargo/config.toml").write_text('[build]\n# sccache mentioned in comment\n')
        self.assertFalse(self.mod.needs_sccache(["cargo"], {}, self.ws))

    def test_cache_location_parsing(self):
        self.assertEqual(self.mod.cache_location('Cache location   Local disk: "/a/b"'), "/a/b")
        self.assertEqual(self.mod.cache_location("Cache location: /plain"), "/plain")
        self.assertEqual(self.mod.cache_location("Cache location: '/sq'"), "/sq")
        self.assertEqual(self.mod.cache_location(r'Cache location   Local disk: "/with \"q\" path"'), '/with "q" path')
        self.assertIsNone(self.mod.cache_location("no location"))
        self.assertIsNone(self.mod.cache_location("Cache location: "))

    def test_signal_before_spawn_forwarded_after(self):
        def fake(cmd, **kw):
            self.calls.append((list(cmd), dict(kw.get("env", {}))))
            signal.getsignal(signal.SIGTERM)(signal.SIGTERM, None)
            return FakeProc(0)
        with mock.patch.object(self.mod.subprocess, "Popen", side_effect=fake), mock.patch.object(self.mod, "ensure_sccache", lambda env, sdir: None), mock.patch.object(os, "killpg") as killpg:
            self.assertEqual(self.mod.main(["--", "echo"]), 0)
        killpg.assert_called_once_with(FakeProc.pid, signal.SIGTERM)

    def run_sccache(self, which, runs):
        env = dict(os.environ)
        env["PATH"] = "/fake"
        env["SCCACHE_START_SERVER"] = "1"
        self.sccache_envs = []
        sdir = self.target_root() / "sccache"
        results = iter(runs)
        def fake_run(argv, **kw):
            self.sccache_envs.append(dict(kw.get("env", {})))
            return next(results)
        with mock.patch.object(self.mod.shutil, "which", return_value=which), mock.patch.object(self.mod.subprocess, "run", side_effect=fake_run):
            return self.mod.ensure_sccache(env, sdir), sdir

    def test_ensure_sccache_missing(self):
        with mock.patch.object(self.mod.shutil, "which", return_value=None), mock.patch.object(self.mod.subprocess, "run") as run:
            with self.assertRaises(SystemExit) as cm:
                self.mod.ensure_sccache(dict(os.environ), self.target_root() / "sccache")
        self.assertEqual(cm.exception.code, 2)
        run.assert_not_called()

    def test_ensure_sccache_match_and_mismatch(self):
        quoted = subprocess.CompletedProcess([], 0, f'Cache location   Local disk: "{self.target_root() / "sccache"}"\n', "")
        self.run_sccache("/fake/sccache", [quoted])
        bad = subprocess.CompletedProcess([], 0, "Cache location: /tmp/elsewhere\n", "")
        with self.assertRaises(SystemExit) as cm:
            self.run_sccache("/fake/sccache", [bad])
        self.assertEqual(cm.exception.code, 2)

    def test_ensure_sccache_start_then_ok_and_address_in_use(self):
        quoted = subprocess.CompletedProcess([], 0, f'Cache location   Local disk: "{self.target_root() / "sccache"}"\n', "")
        down = subprocess.CompletedProcess([], 1, "", "connect failed")
        started = subprocess.CompletedProcess([], 0, "", "")
        self.run_sccache("/fake/sccache", [down, started, quoted])
        in_use = subprocess.CompletedProcess([], 2, "", "sccache: error: Address already in use (os error 48)")
        self.run_sccache("/fake/sccache", [down, in_use, quoted])
        self.assertTrue(self.sccache_envs)
        self.assertTrue(all("SCCACHE_START_SERVER" not in e for e in self.sccache_envs))

    def test_ensure_sccache_all_fail_reports_stderr(self):
        down = subprocess.CompletedProcess([], 1, "", "connect failed boom2")
        in_use = subprocess.CompletedProcess([], 2, "", "start boom1 address in use")
        buf = io.StringIO()
        with contextlib.redirect_stderr(buf), self.assertRaises(SystemExit) as cm:
            self.run_sccache("/fake/sccache", [down, in_use, down])
        self.assertEqual(cm.exception.code, 2)
        self.assertIn("boom1", buf.getvalue())
        self.assertIn("boom2", buf.getvalue())

    def test_concurrent_serialization(self):
        helper = Path(self.tmp.name) / "helper.py"
        helper.write_text(HELPER)
        log = Path(self.tmp.name) / "order.log"
        cmd = [sys.executable, str(self.script), "--", sys.executable, str(helper), str(log), "0.4"]
        env = {k: v for k, v in os.environ.items() if k not in ("CARGO_TARGET_DIR", "CARGO_BUILD_TARGET_DIR", "SCCACHE_DIR", "SCCACHE_SERVER_UDS", "SCCACHE_SERVER_PORT", "SCCACHE_START_SERVER", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "CARGO_BUILD_RUSTC_WRAPPER")}
        start = time.monotonic()
        procs = [subprocess.Popen(cmd, cwd=self.ws, env=env) for _ in range(2)]
        rcs = [p.wait(timeout=15) for p in procs]
        elapsed = time.monotonic() - start
        self.assertEqual(rcs, [0, 0])
        self.assertGreaterEqual(elapsed, 0.75)
        events = [line.split() for line in log.read_text().splitlines() if line.strip()]
        self.assertEqual([e[0] for e in events], ["S", "E", "S", "E"])
        times = [float(e[1]) for e in events]
        self.assertLessEqual(times[1], times[2] + 0.02, json.dumps(events))

    def run_batch(self, entries, rc=0):
        return self.run_main(["--batch", json.dumps(entries)], rc=rc)

    def coord_env(self, task="testfix1207", token=1207, lease_token=None, resource="cargo", purpose="focused-cargo-check", acceptance="cargo-check-a", resources=("cargo",), criteria=None):
        coord = self.ws / ".scratch/dev/coordination"
        (coord / "assignments").mkdir(parents=True, exist_ok=True)
        (coord / "lead.json").write_text(json.dumps({"state": "active", "holder": "lead-testfix1207", "fencing_token": token}))
        record = {"task_id": task, "worker_id": task, "base_sha": self.mod.PINNED_BASE_SHA, "fencing_token": token, "lead_holder": "lead-testfix1207", "status": "active", "workflow": purpose, "purpose": purpose, "acceptance": acceptance, "resource_leases": list(resources)}
        if criteria is not None:
            record["acceptance_criteria"] = list(criteria)
        (coord / "assignments" / f"{task}.json").write_text(json.dumps(record))
        return {"ERPX_COORDINATION_DIR": str(coord), "ERPX_VERIFICATION_LEASE": f"{task}:{token if lease_token is None else lease_token}", "ERPX_BUILD_PURPOSE": purpose, "ERPX_BUILD_ACCEPTANCE": acceptance, "ERPX_VERIFICATION_RESOURCE": resource}

    def prompt_setup(self, task="promptfix1224", batch="drain23", purpose="prompt-check", acceptance=None, criteria=("cargo-check-a",), include_purpose=True):
        coord = self.ws / ".scratch/dev/coordination"
        prompt_dir = coord / batch if batch else coord
        prompt_dir.mkdir(parents=True, exist_ok=True)
        data = {"task_id": task, "worker_id": task, "base_sha": self.mod.PINNED_BASE_SHA, "resource_leases": ["cargo"]}
        if include_purpose:
            data["workflow"] = purpose
        if acceptance is not None:
            data["acceptance"] = acceptance
        if criteria is not None:
            data["acceptance_criteria"] = list(criteria)
        path = prompt_dir / f"{task}.prompt"
        path.write_text("lease\n" + json.dumps(data) + "\n")
        path.chmod(0o600)
        ancestor = f"muse exec --prompt-file {path}"
        env = {"ERPX_COORDINATION_DIR": str(coord), "ERPX_WORKER_ID": task, "ERPX_BUILD_PURPOSE": purpose, "ERPX_BUILD_ACCEPTANCE": "cargo-check-a"}
        return path, ancestor, env

    def test_batch_help(self):
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            self.assertEqual(self.mod.main(["--help"]), 0)
        self.assertIn("--batch", buf.getvalue())
        self.assertEqual(self.mod.main(["--batch"]), 2)
        self.assertEqual(self.mod.main(["--batch", "[]", "extra"]), 2)
        self.assertEqual(self.calls, [])

    def test_batch_sequential_one_lock_ensure_once(self):
        (self.ws / ".cargo/config.toml").write_text('rustc-wrapper = "sccache"\n')
        lock = self.target_root() / ".workspace-build.lock"
        states = []
        def fake(cmd, **kw):
            self.calls.append((list(cmd), dict(kw.get("env", {}))))
            fd = os.open(lock, os.O_RDWR)
            try:
                try:
                    self.mod.fcntl.flock(fd, self.mod.fcntl.LOCK_EX | self.mod.fcntl.LOCK_NB)
                    states.append("free")
                    self.mod.fcntl.flock(fd, self.mod.fcntl.LOCK_UN)
                except OSError:
                    states.append("locked")
            finally:
                os.close(fd)
            return FakeProc(0)
        entries = [["cargo", "check", "--locked", "-p", "a"], ["cargo", "test", "--locked", "-p", "b"], ["cargo", "build", "--locked", "-p", "c"]]
        with mock.patch.object(self.mod.subprocess, "Popen", side_effect=fake), mock.patch.object(self.mod, "ensure_sccache", lambda env, sdir: self.ensure_calls.append((dict(env), sdir))):
            self.assertEqual(self.mod.main(["--batch", json.dumps(entries)]), 0)
        self.assertEqual([c[0] for c in self.calls], entries)
        self.assertEqual(states, ["locked"] * 3)
        self.assertEqual(len(self.ensure_calls), 1)
        tr = self.target_root()
        self.assertTrue(all(c[1]["CARGO_TARGET_DIR"] == str(tr) for c in self.calls))

    def test_batch_fail_fast(self):
        rcs = iter([0, 7, 0])
        def fake(cmd, **kw):
            self.calls.append((list(cmd), dict(kw.get("env", {}))))
            return FakeProc(next(rcs))
        entries = [["cargo", "check", "--locked", "-p", "a"], ["cargo", "test", "--locked", "-p", "b"], ["cargo", "check", "--locked", "-p", "c"]]
        with mock.patch.object(self.mod.subprocess, "Popen", side_effect=fake), mock.patch.object(self.mod, "ensure_sccache", lambda env, sdir: None):
            self.assertEqual(self.mod.main(["--batch", json.dumps(entries)]), 7)
        self.assertEqual([c[0] for c in self.calls], entries[:2])

    def test_batch_dedup_consecutive_check_build_clippy_never_test(self):
        a = ["cargo", "check", "--locked", "-p", "a"]
        b = ["cargo", "test", "--locked", "-p", "b"]
        c = ["cargo", "build", "--locked", "-p", "c"]
        d = ["cargo", "clippy", "--locked", "-p", "d"]
        entries = [a, a, b, b, c, c, a, d, d]
        self.assertEqual(self.run_batch(entries), 0)
        self.assertEqual([x[0] for x in self.calls], [a, b, b, c, a, d])

    def test_batch_dedup_after_target_dir_canonicalization(self):
        first = ["cargo", "check", "--locked", "--target-dir=target/td"]
        second = ["cargo", "check", "--locked", "--target-dir=./target/td"]
        self.assertEqual(self.run_batch([first, second]), 0)
        self.assertEqual([x[0] for x in self.calls], [["cargo", "check", "--locked", "--target-dir=" + str(self.target_root() / "td")]])

    def test_batch_markers_only_when_opted_in(self):
        entries = [["cargo", "check", "--locked", "-p", "a"], ["cargo", "test", "--locked", "-p", "b"]]
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            self.assertEqual(self.run_batch(entries), 0)
        self.assertEqual(buf.getvalue(), "")
        self.calls.clear()
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            self.assertEqual(self.run_main(["--batch", "--markers", json.dumps(entries)]), 0)
        self.assertEqual(buf.getvalue().splitlines(), ["ERPX_WORKSPACE_BUILD_BATCH_START:0", "ERPX_WORKSPACE_BUILD_BATCH_END:0", "ERPX_WORKSPACE_BUILD_BATCH_START:1", "ERPX_WORKSPACE_BUILD_BATCH_END:1"])
        self.assertEqual([c[0] for c in self.calls], entries)
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            self.assertEqual(self.run_main(["--", "cargo", "test", "-p", "a"]), 0)
        self.assertEqual(buf.getvalue(), "")
        self.assertEqual(self.calls[-1][0], ["cargo", "test", "-p", "a"])

    def test_batch_markers_dedup_stdin_and_fail_fast(self):
        a = ["cargo", "check", "--locked", "-p", "a"]
        b = ["cargo", "test", "--locked", "-p", "b"]
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf), mock.patch.object(sys, "stdin", io.StringIO(json.dumps([a, a, b]))):
            self.assertEqual(self.run_main(["--batch", "--markers", "-"]), 0)
        self.assertEqual([c[0] for c in self.calls], [a, b])
        self.assertEqual(buf.getvalue().splitlines(), ["ERPX_WORKSPACE_BUILD_BATCH_START:0", "ERPX_WORKSPACE_BUILD_BATCH_END:0", "ERPX_WORKSPACE_BUILD_BATCH_START:1", "ERPX_WORKSPACE_BUILD_BATCH_END:1"])
        self.calls.clear()
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            self.assertEqual(self.run_main(["--batch", "--markers", json.dumps([a, b])], rc=7), 7)
        self.assertEqual([c[0] for c in self.calls], [a])
        self.assertEqual(buf.getvalue().splitlines(), ["ERPX_WORKSPACE_BUILD_BATCH_START:0", "ERPX_WORKSPACE_BUILD_BATCH_END:0"])
        self.assertEqual(self.mod.main(["--batch", "--markers"]), 2)
        self.assertEqual(self.mod.main(["--batch", "--bogus", json.dumps([a])]), 2)
        self.assertEqual([c[0] for c in self.calls], [a])

    def test_batch_validation_before_execution(self):
        bad = ["not json", "{}", "[]", '["cargo"]', "[[]]", "[[1]]", '[[""]]', '[["echo","hi"]]', '[["cargo"]]', '[["cargo","run"]]', '[["cargo","--locked","check"]]', '[["cargo","check","a\\u0000b"]]', '[["cargo","check","--target-dir"]]', '[["cargo","check","--target-dir="]]', '[["cargo","check","-p","a"]]', '[["cargo","test","--","--locked"]]', '[["cargo","check","--","--frozen"]]', '[["cargo","build"]]', json.dumps([["cargo", "check", "--locked"], ["cargo", "test"]]), json.dumps([["cargo", "check", "--locked"], ["cargo", "test"], ["cargo", "check", "--target-dir=/tmp/evil"]])]
        for raw in bad:
            with self.subTest(raw=raw):
                self.calls.clear()
                with self.assertRaises(SystemExit) as cm:
                    self.run_main(["--batch", raw])
                self.assertEqual(cm.exception.code, 2)
                self.assertEqual(self.calls, [])

    def test_batch_stdin(self):
        entries = [["cargo", "check", "--locked", "-p", "a"]]
        with mock.patch.object(sys, "stdin", io.StringIO(json.dumps(entries))):
            self.assertEqual(self.run_main(["--batch", "-"]), 0)
        self.assertEqual([c[0] for c in self.calls], entries)

    def test_batch_preserves_jobs_and_cache_env(self):
        with mock.patch.dict(os.environ, {"CARGO_TARGET_DIR": "target/custom", "SCCACHE_DIR": "target/cache"}):
            self.assertEqual(self.run_batch([["cargo", "check", "-j", "2", "--locked", "-p", "a"]]), 0)
        cmd, env = self.calls[0]
        self.assertEqual(cmd, ["cargo", "check", "-j", "2", "--locked", "-p", "a"])
        self.assertEqual(env["CARGO_TARGET_DIR"], str(self.target_root() / "custom"))
        self.assertEqual(env["SCCACHE_DIR"], str(self.target_root() / "cache"))

    def test_batch_requires_locked_or_frozen_before_separator(self):
        frozen = ["cargo", "test", "--frozen", "-p", "a", "--", "--locked"]
        self.assertEqual(self.run_batch([frozen]), 0)
        self.assertEqual([c[0] for c in self.calls], [frozen])
        self.calls.clear()
        for entries in ([["cargo", "check", "-p", "a"]], [["cargo", "test", "--", "--locked"]], [["cargo", "check", "--locked"], ["cargo", "clippy", "-p", "d"]]):
            with self.subTest(entries=entries):
                self.calls.clear()
                with self.assertRaises(SystemExit) as cm:
                    self.run_batch(entries)
                self.assertEqual(cm.exception.code, 2)
                self.assertEqual(self.calls, [])
        self.calls.clear()
        self.assertEqual(self.run_main(["--", "cargo", "check", "-p", "a"]), 0)
        self.assertEqual([c[0] for c in self.calls], [["cargo", "check", "-p", "a"]])

    def test_batch_signal_stops_after_current(self):
        entries = [["cargo", "check", "--locked"], ["cargo", "test", "--locked"]]
        def fake(cmd, **kw):
            self.calls.append((list(cmd), dict(kw.get("env", {}))))
            signal.getsignal(signal.SIGTERM)(signal.SIGTERM, None)
            return FakeProc(0)
        with mock.patch.object(self.mod.subprocess, "Popen", side_effect=fake), mock.patch.object(self.mod, "ensure_sccache", lambda env, sdir: None), mock.patch.object(os, "killpg") as killpg:
            self.assertEqual(self.mod.main(["--batch", json.dumps(entries)]), 128 + signal.SIGTERM)
        killpg.assert_called_once_with(FakeProc.pid, signal.SIGTERM)
        self.assertEqual(len(self.calls), 1)

    def test_batch_integrated_single_lock_across_processes(self):
        bin_dir = Path(self.tmp.name) / "bin"
        bin_dir.mkdir()
        log = Path(self.tmp.name) / "cargo.log"
        shim = bin_dir / "cargo"
        shim.write_text("#!" + sys.executable + "\nimport os,sys,time\nlabel=sys.argv[2]\nopen(os.environ['FAKE_CARGO_LOG'],'a').write(f'S {label}\\n')\ntime.sleep(0.3)\nopen(os.environ['FAKE_CARGO_LOG'],'a').write(f'E {label}\\n')\n")
        shim.chmod(0o755)
        env = {k: v for k, v in os.environ.items() if k not in ("CARGO_TARGET_DIR", "CARGO_BUILD_TARGET_DIR", "SCCACHE_DIR", "SCCACHE_SERVER_UDS", "SCCACHE_SERVER_PORT", "SCCACHE_START_SERVER", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "CARGO_BUILD_RUSTC_WRAPPER")}
        env["PATH"] = str(bin_dir) + os.pathsep + env.get("PATH", "")
        env["FAKE_CARGO_LOG"] = str(log)
        procs = []
        for label in ("A", "B"):
            batch = json.dumps([["cargo", "check", label, "--locked"], ["cargo", "test", label, "--locked"]])
            procs.append(subprocess.Popen([sys.executable, str(self.script), "--batch", batch], cwd=self.ws, env=env))
        self.assertEqual([p.wait(timeout=15) for p in procs], [0, 0])
        events = [line.split() for line in log.read_text().splitlines() if line.strip()]
        self.assertEqual([e[0] for e in events], ["S", "E", "S", "E"] * 2)
        labels = [e[1] for e in events]
        self.assertEqual(len(set(labels[:4])), 1, labels)
        self.assertEqual(len(set(labels[4:])), 1, labels)
        self.assertNotEqual(labels[0], labels[4])

    def test_integrated_main_subprocess(self):
        tr = self.target_root()
        bin_dir = Path(self.tmp.name) / "bin"
        bin_dir.mkdir()
        shim_log = Path(self.tmp.name) / "sccache.jsonl"
        shim = (
            "import fcntl,json,os,sys\n"
            "from pathlib import Path\n"
            "sdir = os.environ.get('SCCACHE_DIR', '')\n"
            "lock_state = 'locked'\n"
            "try:\n"
            "    fd = os.open(str(Path(sdir).parent / '.workspace-build.lock'), os.O_RDWR)\n"
            "    try:\n"
            "        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)\n"
            "        lock_state = 'free'\n"
            "        fcntl.flock(fd, fcntl.LOCK_UN)\n"
            "    except OSError:\n"
            "        pass\n"
            "    os.close(fd)\n"
            "except OSError:\n"
            "    pass\n"
            "open(os.environ['FAKE_SCCACHE_LOG'], 'a').write(json.dumps({'args': sys.argv[1:], 'start': os.environ.get('SCCACHE_START_SERVER'), 'lock': lock_state}) + '\\n')\n"
            "if sys.argv[1:2] == ['--show-stats']:\n"
            "    print(f'Cache location   Local disk: \"{sdir}\"')\n"
        )
        fake_sccache = bin_dir / "sccache"
        fake_sccache.write_text("#!" + sys.executable + "\n" + shim)
        fake_sccache.chmod(0o755)
        child = Path(self.tmp.name) / "child.py"
        child.write_text(
            "import json,os,sys\n"
            "keys = ('CARGO_TARGET_DIR', 'CARGO_BUILD_TARGET_DIR', 'SCCACHE_DIR', 'SCCACHE_START_SERVER', 'SCCACHE_SERVER_UDS')\n"
            "data = {'argv': sys.argv[2:], 'env': {k: os.environ.get(k) for k in keys}}\n"
            "open(sys.argv[1], 'w').write(json.dumps(data))\n"
        )
        out = Path(self.tmp.name) / "child.json"
        sub = self.ws / "sub"
        sub.mkdir(exist_ok=True)
        env = {k: v for k, v in os.environ.items() if k not in ("CARGO_TARGET_DIR", "CARGO_BUILD_TARGET_DIR", "SCCACHE_DIR", "SCCACHE_SERVER_UDS", "SCCACHE_SERVER_PORT", "SCCACHE_START_SERVER", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "CARGO_BUILD_RUSTC_WRAPPER")}
        env["PATH"] = str(bin_dir) + os.pathsep + env.get("PATH", "")
        env["RUSTC_WRAPPER"] = "sccache"
        env["SCCACHE_START_SERVER"] = "1"
        env["CARGO_BUILD_TARGET_DIR"] = "../target/other"
        env["FAKE_SCCACHE_LOG"] = str(shim_log)
        run = subprocess.run([sys.executable, str(self.script), "--", sys.executable, str(child), str(out), "--target-dir=../target/td"], cwd=sub, env=env, capture_output=True, text=True, timeout=30)
        self.assertEqual(run.returncode, 0, run.stderr)
        data = json.loads(out.read_text())
        self.assertEqual(data["argv"], ["--target-dir=" + str(tr / "td")])
        self.assertEqual(data["env"]["CARGO_TARGET_DIR"], str(tr))
        self.assertEqual(data["env"]["CARGO_BUILD_TARGET_DIR"], str(tr / "other"))
        self.assertEqual(data["env"]["SCCACHE_DIR"], str(tr / "sccache"))
        self.assertIsNone(data["env"]["SCCACHE_START_SERVER"])
        entries = [json.loads(line) for line in shim_log.read_text().splitlines() if line.strip()]
        self.assertTrue(any(e["args"] == ["--show-stats"] for e in entries), entries)
        self.assertTrue(all(e["start"] is None for e in entries), entries)
        self.assertTrue(all(e["lock"] == "locked" for e in entries), entries)

    def install_fake_storage(self):
        log = Path(self.tmp.name) / "storage.jsonl"
        src = (
            "import fcntl,json,os\n"
            "from pathlib import Path\n"
            "def _rec(d):\n"
            "    open(os.environ['FAKE_STORAGE_LOG'],'a').write(json.dumps(d)+'\\n')\n"
            "def _probe():\n"
            "    p = Path(os.environ.get('SCCACHE_DIR','')).parent / '.workspace-build.lock'\n"
            "    try:\n"
            "        fd = os.open(p, os.O_RDWR)\n"
            "    except OSError:\n"
            "        return 'absent'\n"
            "    try:\n"
            "        try:\n"
            "            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)\n"
            "            fcntl.flock(fd, fcntl.LOCK_UN)\n"
            "            return 'free'\n"
            "        except OSError:\n"
            "            return 'locked'\n"
            "    finally:\n"
            "        os.close(fd)\n"
            "def main(argv):\n"
            "    _rec({'main': list(argv), 'lock': _probe(), 'sccache_dir': os.environ.get('SCCACHE_DIR'), 'size': os.environ.get('SCCACHE_CACHE_SIZE'), 'fd': os.environ.get('ERPX_CACHE_LOCK_FD')})\n"
            "    return 0\n"
            "def guard_build(root, argv):\n"
            "    _rec({'guard': list(argv), 'root': str(root)})\n"
            "    if '--locked' not in argv and '--frozen' not in argv:\n"
            "        raise RuntimeError('denied: locked or frozen build required')\n"
        )
        (self.ws / "scripts/local/storage_budget.py").write_text(src)
        self.mod.storage_budget = None
        self.addCleanup(sys.modules.pop, "erpx_storage_budget", None)
        self.addCleanup(sys.modules.pop, "storage_budget", None)
        return log

    def storage_entries(self, log):
        if not log.is_file():
            return []
        return [json.loads(line) for line in log.read_text().splitlines() if line.strip()]

    def test_lease_lock_held_during_single_child(self):
        lock = self.target_root() / ".workspace-build.lock"
        states = []
        def fake(cmd, **kw):
            self.calls.append((list(cmd), dict(kw.get("env", {}))))
            fd = os.open(lock, os.O_RDWR)
            try:
                try:
                    self.mod.fcntl.flock(fd, self.mod.fcntl.LOCK_EX | self.mod.fcntl.LOCK_NB)
                    states.append("free")
                    self.mod.fcntl.flock(fd, self.mod.fcntl.LOCK_UN)
                except OSError:
                    states.append("locked")
            finally:
                os.close(fd)
            return FakeProc(0)
        with mock.patch.object(self.mod.subprocess, "Popen", side_effect=fake), mock.patch.object(self.mod, "ensure_sccache", lambda env, sdir: None):
            self.assertEqual(self.mod.main(["--", "cargo", "check", "--locked"]), 0)
        self.assertEqual(states, ["locked"])

    def test_worker_lease_requires_purpose_and_acceptance(self):
        env = self.coord_env()
        env["ERPX_BUILD_PURPOSE"] = ""
        env["ERPX_BUILD_ACCEPTANCE"] = ""
        with mock.patch.dict(os.environ, env):
            with self.assertRaises(SystemExit) as cm:
                self.run_main(["--", "cargo", "check", "--locked", "-p", "a"])
        self.assertEqual(cm.exception.code, 2)
        self.assertEqual(self.calls, [])

    def test_coordination_lease_task_token_cargo_resource_accepted_and_recorded(self):
        with mock.patch.dict(os.environ, self.coord_env()):
            self.assertEqual(self.run_main(["--", "cargo", "check", "--locked", "-p", "a"]), 0)
        self.assertEqual([c[0] for c in self.calls], [["cargo", "check", "--locked", "-p", "a"]])
        metrics = (self.target_root() / ".workspace-build/metrics.jsonl").read_text().splitlines()
        last = json.loads(metrics[-1])
        self.assertEqual(last["lease_kind"], "coordination")
        self.assertEqual(last["lease_task"], "testfix1207")
        self.assertEqual(last["purpose"], "focused-cargo-check")
        self.assertEqual(last["acceptance"], "cargo-check-a")
        self.assertEqual(last["requests"], 1)
        self.assertEqual(last["executed"], 1)
        self.assertEqual(last["deduped"], 0)

    def test_coordination_lease_invalid_token_missing_grant_and_wrong_resource_refused(self):
        cases = [self.coord_env(lease_token=9999), self.coord_env(resource="postgres"), {**self.coord_env(), "ERPX_VERIFICATION_LEASE": "missing1207:1207"}]
        for env in cases:
            with self.subTest(lease=env["ERPX_VERIFICATION_LEASE"], resource=env["ERPX_VERIFICATION_RESOURCE"]):
                self.calls.clear()
                with mock.patch.dict(os.environ, env), self.assertRaises(SystemExit) as cm:
                    self.run_main(["--", "cargo", "check", "--locked", "-p", "a"])
                self.assertEqual(cm.exception.code, 2)
                self.assertEqual(self.calls, [])

    def test_coordination_lease_unscoped_cargo_refused(self):
        with mock.patch.dict(os.environ, self.coord_env()):
            with self.assertRaises(SystemExit) as cm:
                self.run_main(["--", "cargo", "check", "--locked"])
        self.assertEqual(cm.exception.code, 2)
        self.assertEqual(self.calls, [])

    def test_purpose_acceptance_carried_not_leaked_to_markers(self):
        entries = [["cargo", "check", "--locked", "-p", "a"]]
        env = {"ERPX_BUILD_PURPOSE": "qtests1185-focused", "ERPX_BUILD_ACCEPTANCE": "cargo-check-a"}
        buf = io.StringIO()
        with mock.patch.dict(os.environ, env), contextlib.redirect_stdout(buf):
            self.assertEqual(self.run_main(["--batch", "--markers", json.dumps(entries)]), 0)
        self.assertEqual(buf.getvalue().splitlines(), ["ERPX_WORKSPACE_BUILD_BATCH_START:0", "ERPX_WORKSPACE_BUILD_BATCH_END:0"])
        self.assertEqual(self.calls[0][1].get("ERPX_BUILD_PURPOSE"), "qtests1185-focused")
        self.assertEqual(self.calls[0][1].get("ERPX_BUILD_ACCEPTANCE"), "cargo-check-a")

    def test_profile_override_drift_refused_and_compact_pinned(self):
        refused = [
            {"ERPX_CI_CARGO_PROFILE": "bogus-profile", "CARGO_INCREMENTAL": "1", "CARGO_PROFILE_DEV_DEBUG": "2"},
            {"ERPX_CI_CARGO_PROFILE": "compact-v1", "CARGO_INCREMENTAL": "1"},
            {"ERPX_CI_CARGO_PROFILE": "compact-v1", "CARGO_PROFILE_DEV_DEBUG": "2"},
            {"ERPX_CI_CARGO_PROFILE": "compact-v1", "CARGO_PROFILE_DEV_INCREMENTAL": "1"},
            {"ERPX_CI_CARGO_PROFILE": "compact-v1", "CARGO_PROFILE_TEST_INCREMENTAL": "true"},
            {"ERPX_CI_CARGO_PROFILE": "compact-v1", "CARGO_PROFILE_DEV_INCREMENTAL": "bogus"},
            {"CARGO_INCREMENTAL": "1"},
            {"CARGO_PROFILE_DEV_INCREMENTAL": "1"},
            {"CARGO_PROFILE_RELEASE_INCREMENTAL": "true"},
            {"SCCACHE_CACHE_SIZE": "121G"},
            {"ERPX_CI_CARGO_PROFILE": "compact-v1", "SCCACHE_CACHE_SIZE": "121G"},
            {"ERPX_CI_CARGO_PROFILE": "compact-v1", "SCCACHE_CACHE_SIZE": "bogus"},
        ]
        for env in refused:
            with self.subTest(env=env):
                self.calls.clear()
                with mock.patch.dict(os.environ, env), self.assertRaises(SystemExit) as cm:
                    self.run_main(["--", "echo"])
                self.assertEqual(cm.exception.code, 2)
                self.assertEqual(self.calls, [])
        with mock.patch.dict(os.environ, {"ERPX_CI_CARGO_PROFILE": "compact-v1"}):
            self.assertEqual(self.run_main(["--", "echo"]), 0)
        child_env = self.calls[-1][1]
        self.assertEqual(child_env["CARGO_INCREMENTAL"], "0")
        self.assertEqual(child_env["CARGO_PROFILE_DEV_DEBUG"], "0")
        self.assertEqual(child_env["CARGO_PROFILE_TEST_DEBUG"], "0")
        self.assertNotIn("CARGO_PROFILE_DEV_INCREMENTAL", child_env)
        self.assertNotIn("CARGO_PROFILE_TEST_INCREMENTAL", child_env)
        self.assertEqual(child_env["SCCACHE_CACHE_SIZE"], "120G")
        metrics = (self.target_root() / ".workspace-build/metrics.jsonl").read_text().splitlines()
        self.assertEqual(json.loads(metrics[-1])["profile"], "compact-v1")
        self.calls.clear()
        with mock.patch.dict(os.environ, {"ERPX_CI_CARGO_PROFILE": "compact-v1", "CARGO_PROFILE_DEV_INCREMENTAL": "0", "CARGO_PROFILE_TEST_INCREMENTAL": "false"}):
            self.assertEqual(self.run_main(["--", "echo"]), 0)
        child_env = self.calls[-1][1]
        self.assertEqual(child_env["CARGO_PROFILE_DEV_INCREMENTAL"], "false")
        self.assertEqual(child_env["CARGO_PROFILE_TEST_INCREMENTAL"], "false")
        self.calls.clear()
        with mock.patch.dict(os.environ, {"CARGO_PROFILE_RELEASE_INCREMENTAL": "0"}):
            self.assertEqual(self.run_main(["--", "echo"]), 0)
        self.assertEqual(self.calls[-1][1]["CARGO_PROFILE_RELEASE_INCREMENTAL"], "false")
        metrics = (self.target_root() / ".workspace-build/metrics.jsonl").read_text().splitlines()
        self.assertEqual(json.loads(metrics[-1])["profile"], "")
        self.calls.clear()
        with mock.patch.dict(os.environ, {"SCCACHE_CACHE_SIZE": "5G"}):
            self.assertEqual(self.run_main(["--", "echo"]), 0)
        self.assertEqual(self.calls[-1][1]["SCCACHE_CACHE_SIZE"], "5G")

    def test_sccache_cache_size_cap_120(self):
        with mock.patch.dict(os.environ, {"SCCACHE_CACHE_SIZE": "120G"}):
            self.assertEqual(self.run_main(["--", "echo"]), 0)
        self.assertEqual(self.calls[-1][1]["SCCACHE_CACHE_SIZE"], "120G")
        self.calls.clear()
        with mock.patch.dict(os.environ, {"SCCACHE_CACHE_SIZE": "20G"}):
            self.assertEqual(self.run_main(["--", "echo"]), 0)
        self.assertEqual(self.calls[-1][1]["SCCACHE_CACHE_SIZE"], "20G")
        self.calls.clear()
        with mock.patch.dict(os.environ, {"SCCACHE_CACHE_SIZE": "121G"}):
            with self.assertRaises(SystemExit) as cm:
                self.run_main(["--", "echo"])
        self.assertEqual(cm.exception.code, 2)
        self.assertEqual(self.calls, [])
        with mock.patch.dict(os.environ, {"ERPX_CI_CARGO_PROFILE": "compact-v1", "SCCACHE_CACHE_SIZE": "120G"}):
            self.assertEqual(self.run_main(["--", "echo"]), 0)
        self.assertEqual(self.calls[-1][1]["SCCACHE_CACHE_SIZE"], "120G")
        self.calls.clear()
        with mock.patch.dict(os.environ, {"ERPX_CI_CARGO_PROFILE": "compact-v1", "SCCACHE_CACHE_SIZE": "20G"}):
            self.assertEqual(self.run_main(["--", "echo"]), 0)
        self.assertEqual(self.calls[-1][1]["SCCACHE_CACHE_SIZE"], "120G")

    def test_shared_sccache_dir_accepted_from_other_target(self):
        shared = self.mod.SHARED_SCCACHE_DIR
        self.assertEqual(str(shared), "/Volumes/NVME/erpx/target/sccache")
        self.assertNotEqual(shared.resolve().parent.parent, self.target_root().parent.resolve())
        with mock.patch.dict(os.environ, {"SCCACHE_DIR": str(shared)}):
            self.assertEqual(self.run_main(["--", "echo"]), 0)
        self.assertEqual(self.calls[-1][1]["SCCACHE_DIR"], str(shared.resolve()))
        self.calls.clear()
        with mock.patch.dict(os.environ, {"SCCACHE_SERVER_UDS": str(shared / "server.sock")}):
            self.assertEqual(self.run_main(["--", "echo"]), 0)
        self.assertEqual(self.calls[-1][1]["SCCACHE_SERVER_UDS"], str((shared / "server.sock").resolve()))
        for env in ({"SCCACHE_DIR": str(shared / "sub")}, {"SCCACHE_DIR": "/tmp/evil-cache"}, {"SCCACHE_SERVER_UDS": "/tmp/evil.sock"}):
            with self.subTest(env=env):
                self.calls.clear()
                with mock.patch.dict(os.environ, env):
                    with self.assertRaises(SystemExit) as cm:
                        self.run_main(["--", "echo"])
                self.assertEqual(cm.exception.code, 2)
                self.assertEqual(self.calls, [])

    def test_build_lane_jobs(self):
        for lane, budget in (("writer", "7"), ("verify", "5"), ("ui", "4"), ("test", "4")):
            with self.subTest(lane=lane):
                self.calls.clear()
                with mock.patch.dict(os.environ, {"ERPX_BUILD_LANE": lane}):
                    self.assertEqual(self.run_main(["--", "echo"]), 0)
                self.assertEqual(self.calls[-1][1]["CARGO_BUILD_JOBS"], budget)
        with mock.patch.dict(os.environ, {"ERPX_BUILD_LANE": "verify", "CARGO_BUILD_JOBS": "3"}):
            self.assertEqual(self.run_main(["--", "echo"]), 0)
        self.assertEqual(self.calls[-1][1]["CARGO_BUILD_JOBS"], "3")
        with mock.patch.dict(os.environ, {"ERPX_BUILD_LANE": "writer", "CARGO_BUILD_JOBS": "7"}):
            self.assertEqual(self.run_main(["--", "echo"]), 0)
        self.assertEqual(self.calls[-1][1]["CARGO_BUILD_JOBS"], "7")
        self.assertEqual(self.run_main(["--", "echo"]), 0)
        self.assertNotIn("CARGO_BUILD_JOBS", self.calls[-1][1])
        for env in ({"ERPX_BUILD_LANE": "bogus"}, {"ERPX_BUILD_LANE": "writer", "CARGO_BUILD_JOBS": "8"}, {"ERPX_BUILD_LANE": "ui", "CARGO_BUILD_JOBS": "5"}, {"ERPX_BUILD_LANE": "test", "CARGO_BUILD_JOBS": "5"}, {"ERPX_BUILD_LANE": "verify", "CARGO_BUILD_JOBS": "6"}):
            with self.subTest(env=env):
                self.calls.clear()
                with mock.patch.dict(os.environ, env):
                    with self.assertRaises(SystemExit) as cm:
                        self.run_main(["--", "echo"])
                self.assertEqual(cm.exception.code, 2)
                self.assertEqual(self.calls, [])

    def test_post_lock_sccache_symlink_swap_rejected(self):
        outside = Path(self.tmp.name).resolve() / "outside-cache"
        outside.mkdir()
        tr = self.target_root()
        (tr / "cache-real").mkdir(parents=True)
        link = tr / "sccache"
        link.symlink_to(tr / "cache-real", target_is_directory=True)
        orig_flock = self.mod.fcntl.flock
        def swapping_flock(fd, op):
            link.unlink()
            link.symlink_to(outside, target_is_directory=True)
            return orig_flock(fd, op)
        with mock.patch.dict(os.environ, {"SCCACHE_DIR": "target/sccache"}), mock.patch.object(self.mod.fcntl, "flock", side_effect=swapping_flock):
            with self.assertRaises(SystemExit) as cm:
                self.run_main(["--", "echo"])
        self.assertEqual(cm.exception.code, 2)
        self.assertEqual(self.calls, [])

    def test_batch_lock_flag_exact_and_before_separator(self):
        for entries in ([["cargo", "check", "--locked=1", "-p", "a"]], [["cargo", "test", "-p", "a", "--", "--locked"]]):
            with self.subTest(entries=entries):
                self.calls.clear()
                with self.assertRaises(SystemExit) as cm:
                    self.run_batch(entries)
                self.assertEqual(cm.exception.code, 2)
                self.assertEqual(self.calls, [])

    def test_batch_changed_flags_lock_or_target_not_coalesced(self):
        a = ["cargo", "check", "--locked", "-p", "a"]
        frozen = ["cargo", "check", "--frozen", "-p", "a"]
        feat = ["cargo", "check", "--locked", "-p", "a", "--features", "x"]
        td = ["cargo", "check", "--locked", "-p", "a", "--target-dir=target/td"]
        canon_td = ["cargo", "check", "--locked", "-p", "a", "--target-dir=" + str(self.target_root() / "td")]
        self.assertEqual(self.run_batch([a, frozen, feat, td, td]), 0)
        self.assertEqual([c[0] for c in self.calls], [a, frozen, feat, canon_td])

    def test_batch_coalesces_identical_safe_build_and_clippy(self):
        b = ["cargo", "build", "--locked", "-p", "a"]
        c = ["cargo", "clippy", "--locked", "-p", "a"]
        self.assertEqual(self.run_batch([b, b, c, c]), 0)
        self.assertEqual([x[0] for x in self.calls], [b, c])

    def test_batch_never_dedup_test_commands(self):
        t = ["cargo", "test", "--locked", "-p", "a"]
        self.assertEqual(self.run_batch([t, t]), 0)
        self.assertEqual([x[0] for x in self.calls], [t, t])

    def test_batch_changed_source_not_coalesced(self):
        a = ["cargo", "check", "--locked", "-p", "a"]
        def fake(cmd, **kw):
            self.calls.append((list(cmd), dict(kw.get("env", {}))))
            (self.ws / "lib.rs").write_text("v-next\n")
            return FakeProc(0)
        with mock.patch.object(self.mod.subprocess, "Popen", side_effect=fake), mock.patch.object(self.mod, "ensure_sccache", lambda env, sdir: None):
            self.assertEqual(self.mod.main(["--batch", json.dumps([a, a])]), 0)
        self.assertEqual([x[0] for x in self.calls], [a, a])
        self.calls.clear()
        def fake_cfg(cmd, **kw):
            self.calls.append((list(cmd), dict(kw.get("env", {}))))
            (self.ws / ".cargo/config.toml").write_text("drift = 1\n")
            return FakeProc(0)
        with mock.patch.object(self.mod.subprocess, "Popen", side_effect=fake_cfg), mock.patch.object(self.mod, "ensure_sccache", lambda env, sdir: None):
            self.assertEqual(self.mod.main(["--batch", json.dumps([a, a])]), 0)
        self.assertEqual([x[0] for x in self.calls], [a, a])

    def test_fresh_benchmark_mode_is_controlled(self):
        with self.assertRaises(SystemExit) as cm:
            self.run_main(["--fresh-benchmark", "--", "echo"])
        self.assertEqual(cm.exception.code, 2)
        self.assertEqual(self.calls, [])
        with mock.patch.dict(os.environ, self.coord_env()):
            with self.assertRaises(SystemExit) as cm:
                self.run_main(["--fresh-benchmark", "--", "echo"])
        self.assertEqual(cm.exception.code, 2)
        self.assertEqual(self.calls, [])
        a = ["cargo", "check", "--locked", "-p", "a"]
        with mock.patch.dict(os.environ, self.coord_env()):
            self.assertEqual(self.run_main(["--fresh-benchmark", "--batch", json.dumps([a, a])]), 0)
        self.assertEqual([c[0] for c in self.calls], [a, a])

    def test_guard_build_denial_blocks_unlocked_and_sees_full_vector(self):
        log = self.install_fake_storage()
        with mock.patch.dict(os.environ, {"FAKE_STORAGE_LOG": str(log)}):
            with self.assertRaises(SystemExit) as cm:
                self.run_main(["--", "cargo", "check", "-p", "a"])
            self.assertEqual(cm.exception.code, 2)
            self.assertEqual(self.calls, [])
            entries = self.storage_entries(log)
            self.assertEqual(entries[0]["guard"], ["cargo", "check", "-p", "a"])
            self.assertEqual(entries[0]["root"], str(self.ws.resolve()))
            self.assertEqual(self.run_main(["--", "cargo", "check", "--locked", "-p", "a"]), 0)
        self.assertEqual([c[0] for c in self.calls], [["cargo", "check", "--locked", "-p", "a"]])
        self.assertEqual(self.storage_entries(log)[1]["guard"], ["cargo", "check", "--locked", "-p", "a"])

    def test_cache_unsafe_tokens_rejected_before_storage(self):
        log = self.install_fake_storage()
        with mock.patch.dict(os.environ, {"FAKE_STORAGE_LOG": str(log)}):
            with self.assertRaises(SystemExit) as cm:
                self.mod.main(["--cache", "prune", "--target-dir=/tmp/evil"])
            self.assertEqual(cm.exception.code, 2)
        self.assertEqual(self.storage_entries(log), [])

    def test_cache_runs_under_lock_and_pins_sccache(self):
        log = self.install_fake_storage()
        with mock.patch.dict(os.environ, {"FAKE_STORAGE_LOG": str(log), "SCCACHE_CACHE_SIZE": ""}):
            self.assertEqual(self.mod.main(["--cache", "report"]), 0)
        entries = self.storage_entries(log)
        self.assertEqual(len(entries), 1)
        self.assertEqual(entries[0]["main"], ["report"])
        self.assertEqual(entries[0]["lock"], "locked")
        self.assertEqual(entries[0]["size"], "120G")
        self.assertEqual(Path(entries[0]["sccache_dir"]), self.target_root() / "sccache")
        self.assertTrue(str(entries[0]["fd"]).isdigit())

    def test_cache_waits_for_build_lock_no_cleanup_race(self):
        log = self.install_fake_storage()
        tr = self.target_root()
        tr.mkdir(parents=True, exist_ok=True)
        lock = tr / ".workspace-build.lock"
        fd = os.open(lock, os.O_CREAT | os.O_RDWR, 0o600)
        self.mod.fcntl.flock(fd, self.mod.fcntl.LOCK_EX)
        env = {k: v for k, v in os.environ.items() if k not in ("CARGO_TARGET_DIR", "CARGO_BUILD_TARGET_DIR", "SCCACHE_DIR", "SCCACHE_SERVER_UDS", "SCCACHE_SERVER_PORT", "SCCACHE_START_SERVER", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "CARGO_BUILD_RUSTC_WRAPPER", "ERPX_CACHE_LOCK_FD")}
        env["FAKE_STORAGE_LOG"] = str(log)
        proc = subprocess.Popen([sys.executable, str(self.script), "--cache", "report"], cwd=self.ws, env=env)
        try:
            time.sleep(0.6)
            self.assertIsNone(proc.poll())
            self.assertEqual(self.storage_entries(log), [])
        finally:
            self.mod.fcntl.flock(fd, self.mod.fcntl.LOCK_UN)
            os.close(fd)
        self.assertEqual(proc.wait(timeout=15), 0)
        entries = self.storage_entries(log)
        self.assertEqual([e["main"] for e in entries], [["report"]])
        self.assertEqual(entries[0]["lock"], "locked")

    def test_prompt_grant_at_coord_root_and_batch_dirs(self):
        for batch in ("drain23", "custombatch", ""):
            with self.subTest(batch=batch):
                self.calls.clear()
                _path, ancestor, env = self.prompt_setup(batch=batch)
                with mock.patch.dict(os.environ, env), mock.patch.object(self.mod, "_ancestors", return_value=[ancestor]):
                    self.assertEqual(self.run_main(["--", "cargo", "check", "--locked", "-p", "a"]), 0)
                self.assertEqual([c[0] for c in self.calls], [["cargo", "check", "--locked", "-p", "a"]])
                metrics = (self.target_root() / ".workspace-build/metrics.jsonl").read_text().splitlines()
                self.assertEqual(json.loads(metrics[-1])["lease_kind"], "prompt")

    def test_prompt_grant_deep_or_outside_dir_ignored(self):
        _path, ancestor, env = self.prompt_setup(batch="a/b")
        with mock.patch.dict(os.environ, env), mock.patch.object(self.mod, "_ancestors", return_value=[ancestor]):
            with self.assertRaises(SystemExit) as cm:
                self.run_main(["--", "cargo", "check", "--locked", "-p", "a"])
        self.assertEqual(cm.exception.code, 2)
        self.assertEqual(self.calls, [])

    def test_prompt_acceptance_criteria_element_and_scalar_match(self):
        _path, ancestor, env = self.prompt_setup(criteria=("other-check", "cargo-check-a"))
        with mock.patch.dict(os.environ, env), mock.patch.object(self.mod, "_ancestors", return_value=[ancestor]):
            self.assertEqual(self.run_main(["--", "cargo", "check", "--locked", "-p", "a"]), 0)
        self.calls.clear()
        _path, ancestor, env = self.prompt_setup(acceptance="cargo-check-a", criteria=("a much longer detailed acceptance instruction that must not be required verbatim",))
        with mock.patch.dict(os.environ, env), mock.patch.object(self.mod, "_ancestors", return_value=[ancestor]):
            self.assertEqual(self.run_main(["--", "cargo", "check", "--locked", "-p", "a"]), 0)
        self.calls.clear()
        bad = dict(env)
        bad["ERPX_BUILD_ACCEPTANCE"] = "not-granted"
        with mock.patch.dict(os.environ, bad), mock.patch.object(self.mod, "_ancestors", return_value=[ancestor]):
            with self.assertRaises(SystemExit) as cm:
                self.run_main(["--", "cargo", "check", "--locked", "-p", "a"])
        self.assertEqual(cm.exception.code, 2)
        self.assertEqual(self.calls, [])

    def test_prompt_and_coord_empty_grant_denied(self):
        _path, ancestor, env = self.prompt_setup(include_purpose=False, criteria=None)
        with mock.patch.dict(os.environ, env), mock.patch.object(self.mod, "_ancestors", return_value=[ancestor]):
            with self.assertRaises(SystemExit) as cm:
                self.run_main(["--", "cargo", "check", "--locked", "-p", "a"])
        self.assertEqual(cm.exception.code, 2)
        self.assertEqual(self.calls, [])

    def test_coord_absent_worker_or_base_denied(self):
        for field in ("worker_id", "base_sha"):
            with self.subTest(field=field):
                self.calls.clear()
                env = self.coord_env()
                record_path = self.ws / ".scratch/dev/coordination/assignments/testfix1207.json"
                record = json.loads(record_path.read_text())
                record.pop(field)
                record_path.write_text(json.dumps(record))
                with mock.patch.dict(os.environ, env):
                    with self.assertRaises(SystemExit) as cm:
                        self.run_main(["--", "cargo", "check", "--locked", "-p", "a"])
                self.assertEqual(cm.exception.code, 2)
                self.assertEqual(self.calls, [])

    def test_unrelated_ancestor_prompt_not_trapped_on_real_ws(self):
        (self.ws / "Cargo.lock").write_text("")
        unrelated = "muse exec --prompt-file /elsewhere/other.prompt"
        with mock.patch.object(self.mod, "_ancestors", return_value=[unrelated]):
            info = self.mod.check_lease(self.ws, dict(os.environ))
        self.assertEqual(info["kind"], "none")
        _path, ancestor, env = self.prompt_setup()
        env = {k: v for k, v in env.items() if k not in ("ERPX_BUILD_PURPOSE", "ERPX_BUILD_ACCEPTANCE")}
        with mock.patch.object(self.mod, "_ancestors", return_value=[ancestor]):
            with self.assertRaises(RuntimeError):
                self.mod.check_lease(self.ws, dict(env))

    def test_wasm_scoped_locked_eligible_unscoped_refused(self):
        wasm = ["cargo", "check", "--locked", "--target", "wasm32-unknown-unknown", "-p", "a"]
        with mock.patch.dict(os.environ, self.coord_env()):
            self.assertEqual(self.run_main(["--", *wasm]), 0)
        self.assertEqual([c[0] for c in self.calls], [wasm])
        self.calls.clear()
        with mock.patch.dict(os.environ, self.coord_env()):
            with self.assertRaises(SystemExit) as cm:
                self.run_main(["--", "cargo", "check", "--locked", "--target", "wasm32-unknown-unknown"])
        self.assertEqual(cm.exception.code, 2)
        self.assertEqual(self.calls, [])

    def test_metrics_separate_coalesced_from_reused(self):
        a = ["cargo", "check", "--locked", "-p", "a"]
        self.assertEqual(self.run_batch([a, a]), 0)
        last = json.loads((self.target_root() / ".workspace-build/metrics.jsonl").read_text().splitlines()[-1])
        self.assertEqual(last["deduped"], 1)
        self.assertEqual(last["coalesced"], 1)
        self.assertEqual(last["coalesced_waiting"], 0)
        self.assertEqual(last["reused"], 0)
        self.assertEqual(last["executed"], 1)

    def test_waiting_identical_check_coalesced_cross_process(self):
        bin_dir = Path(self.tmp.name) / "bin"
        bin_dir.mkdir()
        log = Path(self.tmp.name) / "cargo-exec.log"
        shim = bin_dir / "cargo"
        shim.write_text("#!" + sys.executable + "\nimport os,time\nopen(os.environ['FAKE_CARGO_LOG'],'a').write('X\\n')\ntime.sleep(1.0)\n")
        shim.chmod(0o755)
        env = {k: v for k, v in os.environ.items() if k not in ("CARGO_TARGET_DIR", "CARGO_BUILD_TARGET_DIR", "SCCACHE_DIR", "SCCACHE_SERVER_UDS", "SCCACHE_SERVER_PORT", "SCCACHE_START_SERVER", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER", "CARGO_BUILD_RUSTC_WRAPPER", "ERPX_VERIFICATION_LEASE", "ERPX_WORKER_ID", "ERPX_BUILD_PURPOSE", "ERPX_BUILD_ACCEPTANCE", "ERPX_COORDINATION_DIR")}
        env["PATH"] = str(bin_dir) + os.pathsep + env.get("PATH", "")
        env["FAKE_CARGO_LOG"] = str(log)
        argv = [sys.executable, str(self.script), "--", "cargo", "check", "--locked", "-p", "a"]
        procs = [subprocess.Popen(argv, cwd=self.ws, env=env) for _ in range(2)]
        self.assertEqual([p.wait(timeout=20) for p in procs], [0, 0])
        self.assertEqual(log.read_text().splitlines(), ["X"])


if __name__ == "__main__":
    unittest.main()
