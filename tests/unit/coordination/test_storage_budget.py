import contextlib
import errno
import fcntl
import importlib.util
import io
import json
import os
import shutil
import tempfile
import time
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

ROOT = Path(__file__).resolve().parents[3]
SCRIPT = ROOT / "scripts/local/storage_budget.py"
FIXTURES = ROOT / ".scratch/dev/coordination/drain23/newtests1220"


def load(path):
    spec = importlib.util.spec_from_file_location("storage_budget", path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


class StorageBudget(unittest.TestCase):
    def setUp(self):
        FIXTURES.mkdir(parents=True, exist_ok=True)
        self.tmp = tempfile.TemporaryDirectory(dir=FIXTURES)
        self.addCleanup(self.tmp.cleanup)
        self.ws = Path(self.tmp.name).resolve() / "ws"
        (self.ws / "scripts/local").mkdir(parents=True)
        (self.ws / ".cargo").mkdir()
        (self.ws / ".cargo/config.toml").write_text("")
        (self.ws / "Cargo.toml").write_text("")
        (self.ws / "rust-toolchain.toml").write_text('[toolchain]\nchannel = "1.85.0"\n')
        self.script = self.ws / "scripts/local/storage_budget.py"
        shutil.copyfile(SCRIPT, self.script)
        self.mod = load(self.script)
        self.old_cwd = Path.cwd()
        self.addCleanup(os.chdir, self.old_cwd)
        os.chdir(self.ws)
        self.env_patch = mock.patch.dict(os.environ, {}, clear=False)
        self.env_patch.start()
        self.addCleanup(self.env_patch.stop)
        for key in list(os.environ):
            if key == self.mod.LOCK_ENV or key.startswith("CARGO_PROFILE_") or key in self.mod.TARGET_ENV or key in self.mod.WRAPPER_ENV or key in self.mod.RUSTFLAGS_ENV:
                os.environ.pop(key, None)
        for key in ("ERPX_CI_CARGO_PROFILE", "CARGO_INCREMENTAL", "CARGO_BUILD_JOBS", "CARGO_BUILD_TARGET", "SCCACHE_CACHE_SIZE", "RUSTUP_TOOLCHAIN", "RUSTC", "SCCACHE_SERVER_PORT", "ERPX_BUILD_LANE"):
            os.environ.pop(key, None)

    def marker(self, cand, **kw):
        data = {"owner": cand.name, "completed": True, "disposable": True}
        data.update(kw)
        (cand / self.mod.MARKER).write_text(json.dumps(data))

    def current(self, cand, created=None):
        if created is None:
            created = int(time.time()) - 25 * 3600
        data = {"owner": "app1", "task": cand.name, "completed": True, "disposable": True, "created_at": created}
        (cand / self.mod.MARKER).write_text(json.dumps(data))

    def scratch(self, name, marked=True, old=False):
        cand = self.ws / ".scratch/dev" / name
        cand.mkdir(parents=True, exist_ok=True)
        (cand / "payload.bin").write_text("x" * 64)
        if marked is True:
            self.marker(cand)
        elif marked:
            self.marker(cand, **marked)
        if old:
            self.stale(cand)
        return cand

    def state(self, **kw):
        target = self.ws / "target"
        target.mkdir(parents=True, exist_ok=True)
        data = {"rust_bytes": 0, "sccache_bytes": 0, "scratch_bytes": 0, "scratch_other_bytes": 0, "next_bytes": 0, "recorded_at": int(time.time())}
        data.update(kw)
        (target / self.mod.STATE_FILE).write_text(json.dumps(data) + "\n")
        return data

    def stale(self, path, age=25 * 3600):
        when = time.time() - age
        for root, dirs, files in os.walk(path, topdown=False):
            for name in files:
                os.utime(Path(root) / name, (when, when))
            os.utime(root, (when, when))

    def put(self, path, size=4096):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(b"x" * size)
        return path

    def dry(self, active=False):
        ref = mock.Mock(return_value=active)
        out = io.StringIO()
        with mock.patch.object(self.mod, "_ref_active", ref), contextlib.redirect_stdout(out):
            result = self.mod._prune_scratch(self.ws, False)
        return result, out.getvalue(), ref

    def patch_disk(self, free):
        return mock.patch.object(self.mod.shutil, "disk_usage", return_value=SimpleNamespace(free=free))

    def capture(self, fn, *args):
        out = io.StringIO()
        err = io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            result = fn(*args)
        return result, out.getvalue(), err.getvalue()

    def assert_env_denied(self, env):
        with mock.patch.dict(os.environ, env):
            with self.assertRaisesRegex(RuntimeError, "denied build"):
                self.mod._validate_env(self.ws, self.ws)

    def assert_env_ok(self, env):
        with mock.patch.dict(os.environ, env):
            self.assertIsNone(self.mod._validate_env(self.ws, self.ws))

    def report(self, scope, free, **sizes):
        base = {"rust_total": 0, "sccache": 0, "incremental": 0, "dx": 0, "wasm": 0, "rust": 0, "next": 0, "scratch_marked": 0, "scratch_other": 0}
        base.update(sizes)
        out = io.StringIO()
        with self.patch_disk(free), contextlib.redirect_stdout(out):
            self.mod._print_report(self.ws, base, scope)
        return out.getvalue()

    def test_parse_valid(self):
        cases = [
            ([], ("report", "--all", False, None)),
            (["--cache"], ("report", "--all", False, None)),
            (["report"], ("report", "--all", False, None)),
            (["report", "--rust"], ("report", "--rust", False, None)),
            (["report", "--scratch"], ("report", "--scratch", False, None)),
            (["--cache", "report", "--all"], ("report", "--all", False, None)),
            (["-h"], ("help", None, False, None)),
            (["--help"], ("help", None, False, None)),
            (["--cache", "--help"], ("help", None, False, None)),
            (["prune", "--rust"], ("prune", "--rust", False, None)),
            (["prune", "--apply", "--scratch"], ("prune", "--scratch", True, None)),
            (["--cache", "prune", "--all", "--apply"], ("prune", "--all", True, None)),
            (["prune", "--next", "app1"], ("next-prune", None, False, "app1")),
            (["prune", "--next=app1", "--apply"], ("next-prune", None, True, "app1")),
            (["next-prune", "app1"], ("next-prune", None, False, "app1")),
            (["next-prune", "--apply", "app1"], ("next-prune", None, True, "app1")),
        ]
        for argv, expected in cases:
            with self.subTest(argv=argv):
                self.assertEqual(self.mod._parse(list(argv)), expected)

    def test_parse_invalid(self):
        cases = [
            ["report", "--apply"],
            ["report", "--rust", "--all"],
            ["report", "bogus"],
            ["prune"],
            ["prune", "--rust", "--scratch"],
            ["prune", "--rust", "--rust"],
            ["prune", "bogus"],
            ["prune", "--rust", "--apply", "--apply"],
            ["prune", "--next"],
            ["prune", "--next", "app1", "--rust"],
            ["prune", "--next=app1", "--next=app2"],
            ["prune", "--next=", ],
            ["prune", "--next", "../evil"],
            ["next-prune"],
            ["next-prune", "app1", "extra"],
            ["next-prune", "app1", "--apply", "--apply"],
            ["next-prune", "-bad"],
            ["next-prune", "a/b"],
            ["next-prune", "a" * 65],
            ["bogus"],
            ["--rust"],
            ["--cache", "--cache", "report"],
        ]
        for argv in cases:
            with self.subTest(argv=argv):
                with self.assertRaises(self.mod.UsageError):
                    self.mod._parse(list(argv))

    def test_main_invalid_argv(self):
        for argv in (None, "report", 123, [""], [1], ["a\x00b"]):
            with self.subTest(argv=argv):
                result, _, err = self.capture(self.mod.main, argv)
                self.assertEqual(result, 2)
                self.assertIn("usage:", err)
        self.assertEqual(self.capture(self.mod.main, ["report", "--bogus"])[0], 2)
        self.assertEqual(self.capture(self.mod.main, ["--help"])[0], 0)
        self.assertEqual(self.capture(self.mod.main, ("--help",))[0], 0)

    def test_status_boundaries(self):
        gib = self.mod.GIB
        cases = [
            (0, 450, 550, "within budget"),
            (450 * gib, 450, 550, "within budget"),
            (450 * gib + 1, 450, 550, "over soft budget"),
            (550 * gib, 450, 550, "over soft budget"),
            (550 * gib + 1, 450, 550, "over hard budget"),
            (120 * gib + 1, None, 120, "over hard budget"),
            (5 * gib + 1, 5, None, "over soft budget"),
            (999 * gib, None, None, "within budget"),
        ]
        for nbytes, soft, hard, expected in cases:
            with self.subTest(nbytes=nbytes, soft=soft, hard=hard):
                self.assertEqual(self.mod._status(nbytes, soft, hard), expected)

    def test_report_scopes(self):
        gib = self.mod.GIB
        rust = self.report("--rust", 200 * gib)
        self.assertIn("Rust target (including sccache)", rust)
        self.assertIn("target/sccache", rust)
        self.assertNotIn("Next.js total", rust)
        self.assertNotIn("Disposable scratch", rust)
        scratch = self.report("--scratch", 200 * gib)
        self.assertIn("Scratch .scratch/dev (excluding credentials)", scratch)
        self.assertIn("disposable (marked complete, identity-bound)", scratch)
        self.assertIn("unmarked/unclassified, never pruned by scratch scope", scratch)
        self.assertIn("nested disposable below coordination", scratch)
        self.assertNotIn("Rust target", scratch)
        self.assertNotIn("Next.js total", scratch)
        both = self.report("--all", 200 * gib)
        self.assertIn("Rust target (including sccache)", both)
        self.assertIn("Next.js total", both)
        self.assertIn("Scratch .scratch/dev (excluding credentials)", both)

    def test_report_disk_labels(self):
        gib = self.mod.GIB
        for free_gib, label in [(39, "emergency"), (40, "critical"), (79, "critical"), (80, "warning"), (149, "warning"), (150, "ok"), (200, "ok")]:
            with self.subTest(free_gib=free_gib):
                self.assertIn(f"({label};", self.report("--rust", free_gib * gib))

    def test_report_budget_labels(self):
        gib = self.mod.GIB
        self.assertIn("over hard budget", self.report("--rust", 200 * gib, rust_total=551 * gib))
        self.assertIn("over hard budget", self.report("--rust", 200 * gib, sccache=121 * gib))
        self.assertIn("over soft budget", self.report("--scratch", 200 * gib, scratch_marked=31 * gib))
        self.assertIn("over hard budget", self.report("--scratch", 200 * gib, scratch_marked=61 * gib))
        unmarked_only = self.report("--scratch", 200 * gib, scratch_marked=0, scratch_other=64 * gib)
        self.assertIn("within budget", unmarked_only)
        self.assertNotIn("over hard budget", unmarked_only)
        self.assertNotIn("over soft budget", unmarked_only)
        self.assertIn("excluded from disposable budget", unmarked_only)
        self.assertIn("over soft budget", self.report("--scratch", 200 * gib, scratch_nested=31 * gib))
        self.assertIn("over hard budget", self.report("--scratch", 200 * gib, scratch_nested=61 * gib))
        self.assertIn("over hard budget", self.report("--all", 200 * gib, next=11 * gib))
        self.assertIn("within budget", self.report("--rust", 200 * gib, rust_total=450 * gib))
        self.assertEqual(self.mod.RUST_SOFT_GIB, 450)
        self.assertEqual(self.mod.RUST_HARD_GIB, 550)
        self.assertEqual(self.mod.SCCACHE_MAX_GIB, 120)
        self.assertEqual(self.mod.SCRATCH_SOFT_GIB, 30)
        self.assertEqual(self.mod.SCRATCH_HARD_GIB, 60)

    def test_sizes_classifies(self):
        def put(rel):
            path = self.ws / rel
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text("x" * 128)
        put("target/debug/incremental/f.bin")
        put("target/debug/other/f.bin")
        put("target/sccache/f.bin")
        put("target/dx/f.bin")
        put("target/wasm32-unknown-unknown/f.bin")
        put("target/release/f.bin")
        put("apps/web/.next/f.bin")
        self.scratch("marked1")
        self.scratch("unmarked1", marked=False)
        self.scratch("credentials", marked=False)
        sizes = self.mod._sizes(self.ws)
        for key in ("rust", "sccache", "incremental", "dx", "wasm", "next", "scratch_marked", "scratch_other"):
            with self.subTest(key=key):
                self.assertGreater(sizes[key], 0)
        self.assertEqual(sizes["rust_total"], sizes["rust"] + sizes["sccache"] + sizes["incremental"] + sizes["dx"] + sizes["wasm"])
        self.assertEqual(sizes["scratch_nested"], 0)

    def test_sizes_lanes_breakdown_counted_once(self):
        def put(rel):
            path = self.ws / rel
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text("x" * 128)
        put("target/lanes/writer/f.bin")
        put("target/lanes/verify/f.bin")
        put("target/lanes/ui/f.bin")
        put("target/release/f.bin")
        sizes = self.mod._sizes(self.ws)
        self.assertEqual(set(sizes["lanes"]), {"writer", "verify", "ui"})
        for lane in ("writer", "verify", "ui"):
            with self.subTest(lane=lane):
                self.assertGreater(sizes["lanes"][lane], 0)
        self.assertGreaterEqual(sizes["lanes_total"], sum(sizes["lanes"].values()))
        self.assertGreaterEqual(sizes["rust"], sizes["lanes_total"])
        self.assertEqual(sizes["rust_total"], sizes["rust"] + sizes["sccache"] + sizes["incremental"] + sizes["dx"] + sizes["wasm"])
        out = self.report("--rust", 200 * self.mod.GIB, lanes=sizes["lanes"], lanes_total=sizes["lanes_total"], rust=sizes["rust"])
        self.assertIn("target/lanes (included in target (other))", out)
        self.assertIn("target/lanes/writer", out)
        self.assertIn("target/lanes/verify", out)
        self.assertIn("target/lanes/ui", out)

    def test_report_lanes_lines(self):
        gib = self.mod.GIB
        out = self.report("--rust", 200 * gib, lanes={"writer": 7 * gib, "verify": 3 * gib}, lanes_total=10 * gib, rust=10 * gib)
        self.assertIn("target/lanes (included in target (other))", out)
        self.assertIn("target/lanes/writer", out)
        self.assertIn("target/lanes/verify", out)
        self.assertNotIn("target/lanes/ui", out)

    def test_sizes_protected_credentials_excluded(self):
        self.scratch("credentials", marked=False)
        self.scratch("credentials2", marked=False)
        cred = self.ws / ".scratch/dev/credentials"
        (cred / "payload.bin").write_text("y" * 4096)
        sizes = self.mod._sizes(self.ws)
        self.assertGreater(sizes["scratch_other"], 0)
        cred_only = self.ws / ".scratch/dev"
        for path in list(cred_only.iterdir()):
            if path.name == "credentials2":
                shutil.rmtree(path)
        sizes = self.mod._sizes(self.ws)
        self.assertEqual(sizes["scratch_other"], 0)
        self.assertEqual(sizes["scratch_marked"], 0)
        self.assertNotIn(cred, self.mod._scratch_candidates(self.ws))

    def test_sizes_symlink_target_and_next_ignored(self):
        real_target = self.ws / "real-target/debug/incremental"
        real_target.mkdir(parents=True)
        (real_target / "f.bin").write_text("x" * 128)
        os.symlink(self.ws / "real-target", self.ws / "target")
        real_next = self.ws / "real-next"
        real_next.mkdir()
        (real_next / "f.bin").write_text("x" * 128)
        (self.ws / "apps/web").mkdir(parents=True)
        os.symlink(real_next, self.ws / "apps/web/.next")
        sizes = self.mod._sizes(self.ws)
        self.assertEqual(sizes["rust_total"], 0)
        self.assertEqual(sizes["next"], 0)

    def test_scratch_candidates_marker_rules(self):
        self.assertEqual([p.name for p in self.mod._scratch_candidates(self.ws)], [])
        valid = self.scratch("valid1")
        curr = self.scratch("curr1", marked=False)
        self.current(curr)
        self.scratch("unmarked1", marked=False)
        self.scratch("incomplete1", marked={"completed": False})
        self.scratch("keep1", marked={"disposable": False})
        self.scratch("badowner1", marked={"owner": "../evil"})
        self.scratch("wrong1", marked={"owner": "app1"})
        self.scratch("emptyowner1", marked={"owner": ""})
        self.scratch("numowner1", marked={"owner": 7})
        extra = self.scratch("extra1")
        self.marker(extra, surplus=True)
        missing = self.scratch("missing1", marked=False)
        (missing / self.mod.MARKER).write_text(json.dumps({"owner": "app1", "completed": True}))
        malformed = self.scratch("malformed1", marked=False)
        (malformed / self.mod.MARKER).write_text("{bad")
        listed = self.scratch("listed1", marked=False)
        (listed / self.mod.MARKER).write_text("[]")
        names = [p.name for p in self.mod._scratch_candidates(self.ws)]
        self.assertEqual(names, ["curr1", "valid1"])
        self.assertTrue(valid.is_dir())

    def test_marker_symlink_and_oversize_refused(self):
        target = self.ws / "marker-target.json"
        data = {"owner": "app1", "completed": True, "disposable": True}
        target.write_text(json.dumps(data))
        linked = self.scratch("linked1", marked=False)
        os.symlink(target, linked / self.mod.MARKER)
        self.assertFalse(self.mod._marker_valid(linked))
        big = self.scratch("big1", marked=False)
        (big / self.mod.MARKER).write_text(json.dumps(data) + " " * 70000)
        self.assertFalse(self.mod._marker_valid(big))
        self.assertEqual(self.mod._scratch_candidates(self.ws), [])

    def test_scratch_candidates_protected_file_and_symlink(self):
        cred = self.scratch("credentials")
        self.assertTrue((cred / self.mod.MARKER).is_file())
        dev = self.ws / ".scratch/dev"
        (dev / "plainfile").write_text("x")
        real = self.scratch("realmarked")
        os.symlink(real, dev / "linkmarked")
        names = [p.name for p in self.mod._scratch_candidates(self.ws)]
        self.assertEqual(names, ["realmarked"])

    def test_is_dir_is_file_symlinks(self):
        real_dir = self.ws / "realdir"
        real_dir.mkdir()
        real_file = self.ws / "realfile"
        real_file.write_text("x")
        os.symlink(real_dir, self.ws / "linkdir")
        os.symlink(real_file, self.ws / "linkfile")
        self.assertTrue(self.mod._is_dir(real_dir))
        self.assertFalse(self.mod._is_dir(self.ws / "linkdir"))
        self.assertTrue(self.mod._is_file(real_file))
        self.assertFalse(self.mod._is_file(self.ws / "linkfile"))
        self.assertFalse(self.mod._is_dir(real_file))
        self.assertFalse(self.mod._is_file(real_dir))
        self.assertFalse(self.mod._is_dir(self.ws / "missing"))
        self.assertFalse(self.mod._is_file(self.ws / "missing"))

    def incremental(self, stale=False):
        inc = self.ws / "target/debug/incremental"
        inc.mkdir(parents=True, exist_ok=True)
        (inc / "f.bin").write_text("x" * 128)
        if stale:
            self.stale(inc)
        return inc

    def test_marker_current_identity_and_staleness(self):
        cand = self.scratch("curr1", marked=False)
        self.current(cand)
        self.assertTrue(self.mod._marker_valid(cand))
        self.assertFalse(self.mod._marker_stale(cand))
        aged = int(time.time()) - 25 * 3600
        os.utime(cand / self.mod.MARKER, (aged, aged))
        self.assertTrue(self.mod._marker_stale(cand))
        fresh = self.scratch("curr2", marked=False)
        self.current(fresh, created=int(time.time()))
        os.utime(fresh / self.mod.MARKER, (aged, aged))
        self.assertTrue(self.mod._marker_valid(fresh))
        self.assertFalse(self.mod._marker_stale(fresh))
        wrong = self.scratch("curr3", marked=False)
        data = {"owner": "app1", "task": "other1", "completed": True, "disposable": True, "created_at": aged}
        (wrong / self.mod.MARKER).write_text(json.dumps(data))
        self.assertFalse(self.mod._marker_valid(wrong))

    def test_tree_unsafe_entries(self):
        base = self.scratch("tree1", old=True)
        self.assertFalse(self.mod._tree_unsafe(base))
        cred = self.scratch("tree2", marked=False)
        (cred / "credentials").mkdir()
        self.assertTrue(self.mod._tree_unsafe(cred))
        env = self.scratch("tree3", marked=False)
        (env / ".env").write_text("x")
        self.assertTrue(self.mod._tree_unsafe(env))
        fifo = self.scratch("tree4", marked=False)
        os.mkfifo(fifo / "pipe")
        self.assertTrue(self.mod._tree_unsafe(fifo))
        linked = self.scratch("tree5", marked=False)
        os.symlink(self.ws / "Cargo.toml", linked / "link")
        self.assertTrue(self.mod._tree_unsafe(linked))

    def test_other_device_subtree_unsafe_and_unmeasured(self):
        cand = self.scratch("dev1", marked=False)
        sub = cand / "sub"
        sub.mkdir()
        (sub / "f.bin").write_text("x" * 128)
        whole = self.mod._size_of(cand, set())
        real_lstat = self.mod._lstat

        def fake(path):
            st = real_lstat(path)
            if st is None or str(path) != str(sub):
                return st
            return SimpleNamespace(st_mode=st.st_mode, st_dev=st.st_dev + 999, st_ino=st.st_ino, st_mtime=st.st_mtime, st_size=st.st_size, st_blocks=getattr(st, "st_blocks", 0))

        with mock.patch.object(self.mod, "_lstat", fake):
            self.assertTrue(self.mod._tree_unsafe(cand))
            self.assertIsNone(self.mod._newest_mtime(cand))
            self.assertLess(self.mod._size_of(cand, set()), whole)

    def test_prune_scratch_without_apply_keeps(self):
        cand = self.scratch("cand1", old=True)
        ref = mock.Mock(return_value=False)
        with mock.patch.object(self.mod, "_ref_active", ref):
            result, out, _ = self.capture(self.mod._prune_scratch, self.ws, False)
        self.assertEqual(result, (0, False))
        self.assertTrue(cand.is_dir())
        self.assertIn("Would remove", out)
        self.assertIn("--apply", out)
        ref.assert_called_once_with(cand)

    def test_prune_scratch_dry_active_ref_skips(self):
        cand = self.scratch("cand1", old=True)
        with mock.patch.object(self.mod, "_ref_active", return_value=True):
            result, out, _ = self.capture(self.mod._prune_scratch, self.ws, False)
        self.assertEqual(result, (0, False))
        self.assertTrue(cand.is_dir())
        self.assertIn("Would skip", out)
        self.assertIn("active process reference", out)

    def test_prune_scratch_apply_removes(self):
        cand = self.scratch("cand1", old=True)
        bound = self.mod._size_of(cand, set())
        shift = bound // 2
        free = mock.Mock(side_effect=[SimpleNamespace(free=10**12), SimpleNamespace(free=10**12 + shift)])
        with mock.patch.object(self.mod, "_ref_active", return_value=False), mock.patch.object(self.mod.shutil, "disk_usage", free):
            result, out, _ = self.capture(self.mod._prune_scratch, self.ws, True)
        total, removed = result
        self.assertTrue(removed)
        self.assertGreater(shift, 0)
        self.assertEqual(total, shift)
        self.assertFalse(cand.exists())
        self.assertIn("Removed", out)
        self.assertIn(f"free-space delta {shift} bytes", out)

    def test_prune_scratch_shared_hardlink_counted_once(self):
        first = self.scratch("aaa1")
        second = self.scratch("bbb1")
        os.link(first / "payload.bin", second / "shared.bin")
        self.stale(first)
        self.stale(second)
        seen = set()
        union = self.mod._size_of(first, seen) + self.mod._size_of(second, seen)
        fresh = self.mod._size_of(first, set()) + self.mod._size_of(second, set())
        self.assertGreater(fresh, union)
        with mock.patch.object(self.mod, "_ref_active", return_value=False), self.patch_disk(0):
            result, out, _ = self.capture(self.mod._prune_scratch, self.ws, True)
        total, removed = result
        self.assertTrue(removed)
        self.assertEqual(total, 0)
        self.assertIn(f"Reclaimed {self.mod._gib(0)}", out)
        self.assertIn(f"Estimated {self.mod._gib(union)} (inode-freed bound", out)
        self.assertIn("measured gain not claimed", out)
        self.assertNotIn("bytes;", out)
        self.assertFalse(first.exists())
        self.assertFalse(second.exists())

    def test_prune_scratch_retained_hardlink_not_reclaimed(self):
        cand = self.scratch("cand1")
        keeper = self.ws / ".scratch/dev/keeper1"
        keeper.mkdir()
        os.link(cand / "payload.bin", keeper / "kept.bin")
        self.stale(cand)
        st = os.lstat(cand / "payload.bin")
        shared = self.mod._alloc(st) or st.st_size
        expected = self.mod._size_of(cand, set()) - shared
        with mock.patch.object(self.mod, "_ref_active", return_value=False), self.patch_disk(0):
            result, out, _ = self.capture(self.mod._prune_scratch, self.ws, True)
        total, removed = result
        self.assertTrue(removed)
        self.assertEqual(total, 0)
        self.assertIn(f"Reclaimed {self.mod._gib(0)}", out)
        self.assertIn(f"Estimated {self.mod._gib(expected)} (inode-freed bound", out)
        self.assertIn("measured gain not claimed", out)
        self.assertNotIn("bytes;", out)
        self.assertFalse(cand.exists())
        self.assertEqual((keeper / "kept.bin").read_bytes(), b"x" * 64)

    def test_prune_scratch_dry_run_shared_hardlink_bound(self):
        first = self.scratch("aaa1")
        second = self.scratch("bbb1")
        os.link(first / "payload.bin", second / "shared.bin")
        self.stale(first)
        self.stale(second)
        seen = set()
        union = self.mod._size_of(first, seen) + self.mod._size_of(second, seen)
        with mock.patch.object(self.mod, "_ref_active", return_value=False):
            result, out, _ = self.capture(self.mod._prune_scratch, self.ws, False)
        self.assertEqual(result, (0, False))
        self.assertTrue(first.is_dir())
        self.assertTrue(second.is_dir())
        self.assertIn(f"Would reclaim {self.mod._gib(union)}", out)

    def test_prune_scratch_reclaim_prefers_bounded_free_delta(self):
        for label in ("half", "over", "negative", "zero"):
            with self.subTest(label=label):
                cand = self.scratch(f"cand-{label}", old=True)
                bound = self.mod._size_of(cand, set())
                shift = {"half": bound // 2, "over": bound + 4096, "negative": -4096, "zero": 0}[label]
                expected = bound // 2 if label == "half" else 0
                free = mock.Mock(side_effect=[SimpleNamespace(free=10**12), SimpleNamespace(free=10**12 + shift)])
                with mock.patch.object(self.mod, "_ref_active", return_value=False), mock.patch.object(self.mod.shutil, "disk_usage", free):
                    result, out, _ = self.capture(self.mod._prune_scratch, self.ws, True)
                self.assertEqual(result, (expected, True))
                if label == "half":
                    self.assertIn(f"free-space delta {shift} bytes", out)
                else:
                    self.assertIn(f"Reclaimed {self.mod._gib(0)}", out)
                    self.assertIn(f"Estimated {self.mod._gib(bound)} (inode-freed bound", out)
                    self.assertIn("measured gain not claimed", out)
                    self.assertNotIn("bytes;", out)
                self.assertFalse(cand.exists())

    def test_prune_scratch_mixed_marked_and_retained_links(self):
        first = self.scratch("aaa1")
        second = self.scratch("bbb1")
        (second / "private.bin").write_text("y" * 48)
        keeper = self.ws / ".scratch/dev/keeper1"
        keeper.mkdir()
        os.link(first / "payload.bin", second / "shared.bin")
        os.link(second / "private.bin", keeper / "kept.bin")
        self.stale(first)
        self.stale(second)
        shared_a = os.lstat(first / "payload.bin")
        shared_b = os.lstat(second / "shared.bin")
        self.assertEqual((shared_a.st_dev, shared_a.st_ino), (shared_b.st_dev, shared_b.st_ino))
        self.assertEqual(shared_a.st_nlink, 2)
        kept_a = os.lstat(second / "private.bin")
        kept_b = os.lstat(keeper / "kept.bin")
        self.assertEqual((kept_a.st_dev, kept_a.st_ino), (kept_b.st_dev, kept_b.st_ino))
        self.assertEqual(kept_a.st_nlink, 2)
        seen = set()
        union = self.mod._size_of(first, seen) + self.mod._size_of(second, seen)
        fresh = self.mod._size_of(first, set()) + self.mod._size_of(second, set())
        retained = self.mod._alloc(kept_a) or kept_a.st_size
        expected = union - retained
        self.assertGreater(fresh, expected)
        with mock.patch.object(self.mod, "_ref_active", return_value=False), self.patch_disk(0):
            result, out, _ = self.capture(self.mod._prune_scratch, self.ws, True)
        self.assertEqual(result, (0, True))
        self.assertFalse(first.exists())
        self.assertFalse(second.exists())
        self.assertEqual((keeper / "kept.bin").read_bytes(), b"y" * 48)
        self.assertEqual(os.lstat(keeper / "kept.bin").st_ino, kept_a.st_ino)
        self.assertIn(f"Reclaimed {self.mod._gib(0)}", out)
        self.assertIn(f"Estimated {self.mod._gib(expected)} (inode-freed bound", out)
        self.assertIn("measured gain not claimed", out)
        self.assertNotIn("bytes;", out)

    def test_prune_scratch_partial_failure_reraises_after_first_removal(self):
        first = self.scratch("aaa1", old=True)
        second = self.scratch("bbb1", old=True)
        self.state()
        real_remove = self.mod._remove
        real_write = self.mod._write_state
        calls = []
        writes = []

        def fake_remove(root, candidate, kind, ident):
            calls.append(candidate)
            if candidate == second:
                raise RuntimeError("synthetic partial failure")
            return real_remove(root, candidate, kind, ident)

        def fake_write(root, sizes):
            writes.append((root, dict(sizes)))
            return real_write(root, sizes)

        out = io.StringIO()
        with mock.patch.object(self.mod, "_ref_active", return_value=False), self.patch_disk(0), mock.patch.object(self.mod, "_remove", fake_remove), mock.patch.object(self.mod, "_write_state", fake_write), contextlib.redirect_stdout(out):
            with self.assertRaisesRegex(RuntimeError, "synthetic partial failure"):
                self.mod._prune_scratch(self.ws, True)
        text = out.getvalue()
        self.assertEqual(calls, [first, second])
        self.assertEqual(len(writes), 1)
        self.assertEqual(writes[0][0], self.ws)
        self.assertGreater(writes[0][1]["scratch_marked"], 0)
        self.assertIsNotNone(self.mod._read_state(self.ws))
        self.assertFalse(first.exists())
        self.assertTrue(second.is_dir())
        self.assertEqual((second / "payload.bin").read_text(), "x" * 64)
        self.assertEqual(text.count("Removed "), 1)
        self.assertNotIn("Reclaimed", text)

    def test_prune_scratch_suppressed_free_delta_reports_estimate_only(self):
        cand = self.scratch("cand1", old=True)
        bound = self.mod._size_of(cand, set())
        disk = mock.Mock(side_effect=OSError("synthetic suppressed delta"))
        with mock.patch.object(self.mod, "_ref_active", return_value=False), mock.patch.object(self.mod.shutil, "disk_usage", disk):
            result, out, _ = self.capture(self.mod._prune_scratch, self.ws, True)
        self.assertEqual(result, (0, True))
        self.assertEqual(disk.call_count, 1)
        self.assertFalse(cand.exists())
        self.assertIn(f"Reclaimed {self.mod._gib(0)}", out)
        self.assertIn(f"Estimated {self.mod._gib(bound)} (inode-freed bound", out)
        self.assertIn("measured gain not claimed", out)
        self.assertNotIn("bytes;", out)

    def test_prune_scratch_second_sample_suppressed_reports_estimate_only(self):
        cand = self.scratch("cand1", old=True)
        bound = self.mod._size_of(cand, set())
        disk = mock.Mock(side_effect=[SimpleNamespace(free=10**12), OSError("synthetic second sample failure")])
        with mock.patch.object(self.mod, "_ref_active", return_value=False), mock.patch.object(self.mod.shutil, "disk_usage", disk):
            result, out, _ = self.capture(self.mod._prune_scratch, self.ws, True)
        self.assertEqual(result, (0, True))
        self.assertEqual(disk.call_count, 2)
        self.assertFalse(cand.exists())
        self.assertIn(f"Reclaimed {self.mod._gib(0)}", out)
        self.assertIn(f"Estimated {self.mod._gib(bound)} (inode-freed bound", out)
        self.assertIn("measured gain not claimed", out)
        self.assertNotIn("bytes;", out)

    def test_prune_scratch_active_ref_blocks_apply(self):
        cand = self.scratch("cand1", old=True)
        with mock.patch.object(self.mod, "_ref_active", return_value=True):
            with self.assertRaisesRegex(RuntimeError, "active process reference"):
                self.mod._prune_scratch(self.ws, True)
        self.assertTrue(cand.is_dir())

    def test_prune_scratch_apply_preflight_blocks_all(self):
        first = self.scratch("aaa1", old=True)
        second = self.scratch("bbb1", old=True)
        ref = mock.Mock(side_effect=[False, True])
        with mock.patch.object(self.mod, "_ref_active", ref):
            with self.assertRaisesRegex(RuntimeError, "active process reference"):
                self.mod._prune_scratch(self.ws, True)
        self.assertTrue(first.is_dir())
        self.assertTrue(second.is_dir())
        self.assertEqual(ref.call_count, 2)

    def test_prune_scratch_unsafe_tree_blocks_apply(self):
        cand = self.scratch("cand1", old=True)
        os.symlink(self.ws / "Cargo.toml", cand / "link")
        result, out, _ = self.capture(self.mod._prune_scratch, self.ws, False)
        self.assertEqual(result, (0, False))
        self.assertTrue(cand.is_dir())
        self.assertIn("Would skip", out)
        self.assertIn("unsafe tree", out)
        with self.assertRaisesRegex(RuntimeError, "unsafe tree"):
            self.mod._prune_scratch(self.ws, True)
        self.assertTrue(cand.is_dir())

    def test_prune_scratch_no_candidates(self):
        self.scratch("unmarked1", marked=False)
        result, out, _ = self.capture(self.mod._prune_scratch, self.ws, True)
        self.assertEqual(result, (0, False))
        self.assertIn("No marked disposable scratch", out)

    def test_nested_marked_budgeted_but_not_prunable(self):
        gib = self.mod.GIB
        task = self.scratch("coordination/drain23/taskx", old=True)
        self.assertTrue(self.mod._marker_valid(task))
        self.assertTrue(self.mod._marker_stale(task))
        self.assertFalse(self.mod._tree_unsafe(task))
        sizes = self.mod._sizes(self.ws)
        self.assertEqual(sizes["scratch_marked"], 0)
        self.assertGreater(sizes["scratch_nested"], 0)
        coord = self.ws / ".scratch/dev/coordination"
        self.assertEqual(sizes["scratch_nested"] + sizes["scratch_other"], self.mod._size_of(coord, set()))
        self.assertEqual(self.mod._scratch_candidates(self.ws), [])
        self.assertFalse(self.mod._candidate_ok(self.ws, task, "scratch", self.mod._identity(task)))
        result, out, ref = self.dry()
        self.assertEqual(result, (0, False))
        self.assertIn("No marked disposable scratch", out)
        self.assertEqual(ref.call_count, 0)
        self.assertTrue(task.is_dir())
        (self.ws / "target").mkdir()
        self.mod._write_state(self.ws, sizes)
        state = self.mod._read_state(self.ws)
        self.assertIsNotNone(state)
        self.assertEqual(state["scratch_bytes"], sizes["scratch_nested"])
        self.assertEqual(state["scratch_other_bytes"], sizes["scratch_other"])
        self.assertEqual(self.check_disk(500 * gib, "build"), "")

    def test_top_level_marked_control_budgeted_and_dry_prunable(self):
        cand = self.scratch("top1", old=True)
        sizes = self.mod._sizes(self.ws)
        self.assertGreater(sizes["scratch_marked"], 0)
        self.assertEqual(sizes["scratch_nested"], 0)
        self.assertEqual(sizes["scratch_other"], 0)
        self.assertEqual([p.name for p in self.mod._scratch_candidates(self.ws)], ["top1"])
        self.assertTrue(self.mod._candidate_ok(self.ws, cand, "scratch", self.mod._identity(cand)))
        result, out, ref = self.dry()
        self.assertEqual(result, (0, False))
        self.assertIn("Would remove", out)
        self.assertEqual(ref.call_count, 1)
        self.assertTrue(cand.is_dir())

    def test_active_lease_blocks_dry_prune_and_changed_identity(self):
        cand = self.scratch("leased1", old=True)
        result, out, _ = self.dry(active=True)
        self.assertEqual(result, (0, False))
        self.assertIn("Would skip", out)
        self.assertIn("active process reference", out)
        self.assertTrue(cand.is_dir())
        other = self.scratch("other1", old=True)
        self.assertFalse(self.mod._candidate_ok(self.ws, cand, "scratch", self.mod._identity(other)))
        self.assertFalse(self.mod._candidate_ok(self.ws, cand, "scratch", None))
        self.assertTrue(self.mod._candidate_ok(self.ws, cand, "scratch", self.mod._identity(cand)))

    def test_protected_top_level_excluded_from_budget_and_candidates(self):
        cred = self.scratch("credentials", old=True)
        self.assertTrue(self.mod._marker_valid(cred))
        self.put(self.ws / ".scratch/dev/.env")
        sizes = self.mod._sizes(self.ws)
        self.assertEqual(sizes["scratch_marked"], 0)
        self.assertEqual(sizes["scratch_nested"], 0)
        self.assertEqual(sizes["scratch_other"], 0)
        self.assertEqual(self.mod._scratch_candidates(self.ws), [])
        result, out, ref = self.dry()
        self.assertEqual(result, (0, False))
        self.assertIn("No marked disposable scratch", out)
        self.assertEqual(ref.call_count, 0)
        self.assertTrue(cred.is_dir())

    def test_protected_inside_marked_counted_but_unsafe(self):
        cand = self.scratch("mcred", old=True)
        self.put(cand / "credentials/inner.bin", 8192)
        self.stale(cand)
        self.assertGreater(self.mod._size_of(cand, set()), 0)
        self.assertGreater(self.mod._sizes(self.ws)["scratch_marked"], 0)
        self.assertTrue(self.mod._tree_unsafe(cand))
        self.assertFalse(self.mod._candidate_ok(self.ws, cand, "scratch", self.mod._identity(cand)))
        result, out, ref = self.dry()
        self.assertEqual(result, (0, False))
        self.assertIn("Would skip", out)
        self.assertIn("unsafe tree", out)
        self.assertEqual(ref.call_count, 0)
        self.assertTrue(cand.is_dir())

    def test_env_inside_marked_unsafe_but_env_local_safe(self):
        env = self.scratch("menv", old=True)
        self.put(env / ".env")
        self.stale(env)
        local = self.scratch("mlocal", old=True)
        self.put(local / ".env.local")
        self.stale(local)
        self.assertTrue(self.mod._tree_unsafe(env))
        self.assertFalse(self.mod._tree_unsafe(local))
        self.assertFalse(self.mod._candidate_ok(self.ws, env, "scratch", self.mod._identity(env)))
        self.assertTrue(self.mod._candidate_ok(self.ws, local, "scratch", self.mod._identity(local)))
        self.assertEqual([p.name for p in self.mod._scratch_candidates(self.ws)], ["menv", "mlocal"])
        self.assertGreater(self.mod._sizes(self.ws)["scratch_marked"], 0)

    def test_symlink_candidate_and_unsafe_markers_excluded(self):
        real = self.scratch("real1", old=True)
        os.symlink(real, self.ws / ".scratch/dev/link1")
        self.assertFalse(self.mod._is_dir(self.ws / ".scratch/dev/link1"))
        linked = self.put(self.ws / ".scratch/dev/markerlink/payload.bin").parent
        outside = self.ws / "marker-target.json"
        outside.write_text(json.dumps({"owner": "markerlink", "completed": True, "disposable": True}))
        os.symlink(outside, linked / self.mod.MARKER)
        bad = self.put(self.ws / ".scratch/dev/badjson/payload.bin").parent
        (bad / self.mod.MARKER).write_text("{bad")
        wrong = self.put(self.ws / ".scratch/dev/wrongtask/payload.bin").parent
        (wrong / self.mod.MARKER).write_text(json.dumps({"owner": "app1", "task": "other1", "completed": True, "disposable": True, "created_at": int(time.time()) - 25 * 3600}))
        incomplete = self.scratch("incomplete1", marked={"completed": False})
        big = self.put(self.ws / ".scratch/dev/bigmark/payload.bin").parent
        (big / self.mod.MARKER).write_text(json.dumps({"owner": "bigmark", "completed": True, "disposable": True}) + " " * 70000)
        for cand in (linked, bad, wrong, incomplete, big):
            with self.subTest(cand=cand.name):
                self.assertFalse(self.mod._marker_valid(cand))
        self.assertEqual([p.name for p in self.mod._scratch_candidates(self.ws)], ["real1"])
        sizes = self.mod._sizes(self.ws)
        self.assertGreater(sizes["scratch_marked"], 0)
        self.assertEqual(sizes["scratch_nested"], 0)
        self.assertGreater(sizes["scratch_other"], 0)

    def test_symlink_and_fifo_inside_marked_unsafe_dry_skip(self):
        safe = self.scratch("safe1", old=True)
        target = self.put(self.ws / "target-file.bin")
        linked = self.scratch("linktree", old=True)
        os.symlink(target, linked / "link")
        fifo = self.scratch("fifotree", old=True)
        os.mkfifo(fifo / "pipe")
        self.stale(linked)
        self.stale(fifo)
        self.assertFalse(self.mod._tree_unsafe(safe))
        self.assertTrue(self.mod._candidate_ok(self.ws, safe, "scratch", self.mod._identity(safe)))
        for cand in (linked, fifo):
            with self.subTest(cand=cand.name):
                self.assertTrue(self.mod._tree_unsafe(cand))
                self.assertFalse(self.mod._candidate_ok(self.ws, cand, "scratch", self.mod._identity(cand)))
        result, out, ref = self.dry()
        self.assertEqual(result, (0, False))
        self.assertIn("Would remove", out)
        self.assertEqual(out.count("unsafe tree"), 2)
        self.assertEqual(ref.call_count, 1)
        for cand in (safe, linked, fifo):
            self.assertTrue(cand.is_dir())

    def test_nested_unmarked_depth3_protected_symlink_unsafe_unclassified(self):
        base = self.ws / ".scratch/dev/coordination/drain23"
        real = self.scratch("coordination/drain23/real1", old=True)
        self.scratch("coordination/drain23/taskx/deep1", old=True)
        self.put(base / "unmarked1/payload.bin")
        cred = self.scratch("coordination/drain23/credentials", old=True)
        unsafe = self.scratch("coordination/drain23/unsafe1", old=True)
        os.symlink(self.ws / "Cargo.toml", unsafe / "link")
        self.stale(unsafe)
        os.symlink(real, base / "linktask")
        self.assertTrue(self.mod._marker_valid(cred))
        sizes = self.mod._sizes(self.ws)
        self.assertEqual(sizes["scratch_marked"], 0)
        self.assertEqual(sizes["scratch_nested"], self.mod._size_of(real, set()))
        coord = self.ws / ".scratch/dev/coordination"
        self.assertEqual(sizes["scratch_nested"] + sizes["scratch_other"], self.mod._size_of(coord, set()))
        self.assertEqual(self.mod._scratch_candidates(self.ws), [])
        result, out, ref = self.dry()
        self.assertEqual(result, (0, False))
        self.assertIn("No marked disposable scratch", out)
        self.assertEqual(ref.call_count, 0)
        for cand in (real, cred, unsafe):
            self.assertTrue(cand.is_dir())
        self.assertTrue((base / "linktask").is_symlink())

    def test_nested_bytes_count_toward_disk_gate(self):
        gib = self.mod.GIB
        (self.ws / "target").mkdir(parents=True, exist_ok=True)
        sizes = {"rust_total": 0, "sccache": 0, "next": 0, "scratch_marked": 0, "scratch_nested": 61 * gib, "scratch_other": 64 * gib}
        self.mod._write_state(self.ws, sizes)
        state = self.mod._read_state(self.ws)
        self.assertIsNotNone(state)
        self.assertEqual(state["scratch_bytes"], 61 * gib)
        self.assertEqual(state["scratch_other_bytes"], 64 * gib)
        with self.patch_disk(500 * gib):
            with self.assertRaisesRegex(RuntimeError, "disposable scratch"):
                self.mod._check_disk(self.ws, "build")
        sizes["scratch_nested"] = 1 * gib
        self.mod._write_state(self.ws, sizes)
        self.assertEqual(self.check_disk(500 * gib, "build"), "")

    def test_prune_rust_missing_and_fresh_skipped(self):
        result, out, _ = self.capture(self.mod._prune_rust, self.ws, True)
        self.assertEqual(result, (0, False))
        self.assertIn("No Cargo incremental cache", out)
        inc = self.incremental(stale=False)
        result, out, _ = self.capture(self.mod._prune_rust, self.ws, True)
        size, removed = result
        self.assertGreater(size, 0)
        self.assertFalse(removed)
        self.assertTrue(inc.is_dir())
        self.assertIn("not stale", out)

    def test_prune_rust_stale_without_apply_keeps(self):
        inc = self.incremental(stale=True)
        with mock.patch.object(self.mod, "_compiler_active", return_value=False):
            result, out, _ = self.capture(self.mod._prune_rust, self.ws, False)
        size, removed = result
        self.assertGreater(size, 0)
        self.assertFalse(removed)
        self.assertTrue(inc.is_dir())
        self.assertIn("Would remove", out)

    def test_prune_rust_dry_compiler_skips(self):
        inc = self.incremental(stale=True)
        with mock.patch.object(self.mod, "_compiler_active", return_value=True):
            result, out, _ = self.capture(self.mod._prune_rust, self.ws, False)
        self.assertFalse(result[1])
        self.assertTrue(inc.is_dir())
        self.assertIn("Would skip", out)
        self.assertIn("active compiler", out)

    def test_prune_rust_unsafe_tree(self):
        inc = self.incremental(stale=True)
        os.symlink(inc / "f.bin", inc / "link")
        result, out, _ = self.capture(self.mod._prune_rust, self.ws, False)
        self.assertFalse(result[1])
        self.assertTrue(inc.is_dir())
        self.assertIn("Would skip", out)
        self.assertIn("unsafe tree", out)
        with self.assertRaisesRegex(RuntimeError, "unsafe tree"):
            self.mod._prune_rust(self.ws, True)
        self.assertTrue(inc.is_dir())

    def test_prune_rust_stale_apply_removes(self):
        inc = self.incremental(stale=True)
        with mock.patch.object(self.mod, "_compiler_active", return_value=False):
            result, out, _ = self.capture(self.mod._prune_rust, self.ws, True)
        self.assertTrue(result[1])
        self.assertFalse(inc.exists())
        self.assertIn("Removed", out)

    def test_prune_rust_stale_apply_compiler_blocks(self):
        inc = self.incremental(stale=True)
        with mock.patch.object(self.mod, "_compiler_active", return_value=True):
            with self.assertRaisesRegex(RuntimeError, "active compiler"):
                self.mod._prune_rust(self.ws, True)
        self.assertTrue(inc.is_dir())

    def test_processes_fail_closed(self):
        failed = SimpleNamespace(returncode=1, stdout=" 1 cargo check\n", stderr="x")
        with mock.patch.object(self.mod.subprocess, "run", return_value=failed):
            with self.assertRaisesRegex(RuntimeError, "ps failed"):
                self.mod._processes()
        empty = SimpleNamespace(returncode=0, stdout="", stderr="")
        with mock.patch.object(self.mod.subprocess, "run", return_value=empty):
            with self.assertRaisesRegex(RuntimeError, "ps returned none"):
                self.mod._processes()
        with mock.patch.object(self.mod.subprocess, "run", side_effect=OSError("boom")):
            with self.assertRaisesRegex(RuntimeError, "cannot verify"):
                self.mod._processes()
            with self.assertRaisesRegex(RuntimeError, "cannot verify"):
                self.mod._cwd_map()

    def test_open_pids_fail_closed(self):
        bad = SimpleNamespace(returncode=1, stdout="", stderr="lsof error")
        with mock.patch.object(self.mod.subprocess, "run", return_value=bad):
            with self.assertRaisesRegex(RuntimeError, "lsof failed"):
                self.mod._open_pids(self.ws)
        none = SimpleNamespace(returncode=1, stdout="", stderr="")
        with mock.patch.object(self.mod.subprocess, "run", return_value=none):
            self.assertEqual(self.mod._open_pids(self.ws), [])
        ok = SimpleNamespace(returncode=0, stdout="p123\np456\n", stderr="")
        with mock.patch.object(self.mod.subprocess, "run", return_value=ok):
            self.assertEqual(self.mod._open_pids(self.ws), [123, 456])

    def test_compiler_active_cwd_rules(self):
        cases = [
            ({}, [(1, "cargo check")], True),
            ({1: "/tmp"}, [(1, "/usr/bin/cargo check")], False),
            ({1: str(self.ws / "sub")}, [(1, "cargo check")], True),
            ({1: str(self.ws)}, [(1, "cargo-foo run")], False),
            ({1: "/tmp"}, [(1, "cargo check " + str(self.ws))], True),
        ]
        for cwds, procs, expected in cases:
            with self.subTest(cwds=cwds, procs=procs):
                with mock.patch.object(self.mod, "_cwd_map", return_value=cwds), mock.patch.object(self.mod, "_processes", return_value=procs):
                    self.assertEqual(self.mod._compiler_active(self.ws), expected)

    def test_ref_active_cwd_and_token_rules(self):
        cand = self.ws / ".scratch/dev/cand1"
        cases = [
            ([(1, "cand1 serve")], {1: "/tmp"}, [], True),
            ([(1, "unrelated run")], {}, [], True),
            ([(1, "unrelated run")], {1: "/tmp"}, [42], True),
            ([(1, "unrelated run")], {1: "/tmp"}, [], False),
            ([(1, "tool " + str(cand))], {1: "/tmp"}, [], True),
        ]
        for procs, cwds, opens, expected in cases:
            with self.subTest(procs=procs, cwds=cwds, opens=opens):
                with mock.patch.object(self.mod, "_processes", return_value=procs), mock.patch.object(self.mod, "_cwd_map", return_value=cwds), mock.patch.object(self.mod, "_open_pids", return_value=opens):
                    self.assertEqual(self.mod._ref_active(cand), expected)

    def test_prune_dispatch_scopes(self):
        inc = self.incremental(stale=True)
        cand = self.scratch("cand1", old=True)
        with mock.patch.object(self.mod, "_compiler_active", return_value=False), mock.patch.object(self.mod, "_ref_active", return_value=False):
            result, out, _ = self.capture(self.mod._prune, self.ws, "--scratch", False)
            self.assertEqual(result, 0)
            self.assertTrue(inc.is_dir())
            self.assertTrue(cand.is_dir())
            self.assertIn("Would remove", out)
            result, out, _ = self.capture(self.mod._prune, self.ws, "--all", False)
        self.assertEqual(result, 0)
        self.assertTrue(inc.is_dir())
        self.assertTrue(cand.is_dir())
        self.assertIn("Next.js caches are pruned per app", out)

    def test_prune_apply_writes_state(self):
        inc = self.incremental(stale=True)
        cand = self.scratch("cand1", old=True)
        with mock.patch.object(self.mod, "_compiler_active", return_value=False), mock.patch.object(self.mod, "_ref_active", return_value=False):
            result, _, _ = self.capture(self.mod._prune, self.ws, "--all", True)
        self.assertEqual(result, 0)
        self.assertFalse(inc.exists())
        self.assertFalse(cand.exists())
        self.assertIsNotNone(self.mod._read_state(self.ws))

    def test_remove_happy_and_missing_dev_created(self):
        cand = self.scratch("victim", old=True)
        self.mod._remove(self.ws, cand, "scratch", self.mod._identity(cand))
        self.assertFalse(cand.exists())
        self.assertEqual(list((self.ws / ".scratch/dev").iterdir()), [])

    def test_remove_changed_candidate_refused(self):
        cand = self.scratch("cand1", old=True)
        ident = self.mod._identity(cand)
        (cand / "payload.bin").write_text("fresh")
        with self.assertRaisesRegex(RuntimeError, "changed or is unsafe"):
            self.mod._remove(self.ws, cand, "scratch", ident)
        self.assertTrue(cand.is_dir())

    def test_remove_rename_failure_refuses_inplace(self):
        cand = self.scratch("cand1", old=True)
        ident = self.mod._identity(cand)
        boom = OSError(errno.EXDEV, "cross-device link")
        with mock.patch.object(self.mod.os, "rename", side_effect=boom):
            with self.assertRaisesRegex(RuntimeError, "refusing in-place deletion"):
                self.mod._remove(self.ws, cand, "scratch", ident)
        self.assertTrue(cand.is_dir())
        self.assertEqual([p.name for p in (self.ws / ".scratch/dev").iterdir()], ["cand1"])

    def test_remove_unsafe_scratch_refused(self):
        victim = self.ws / "victim"
        victim.mkdir()
        (victim / "f").write_text("x")
        ident = self.mod._identity(victim)
        scratch_root = self.ws / ".scratch"
        scratch_root.mkdir()
        (scratch_root / "dev").write_text("x")
        with self.assertRaisesRegex(RuntimeError, "unsafe scratch directory"):
            self.mod._remove(self.ws, victim, "scratch", ident)
        self.assertTrue(victim.is_dir())
        (scratch_root / "dev").unlink()
        real_dev = self.ws / "real-dev"
        real_dev.mkdir()
        os.symlink(real_dev, scratch_root / "dev")
        with self.assertRaisesRegex(RuntimeError, "unsafe scratch directory"):
            self.mod._remove(self.ws, victim, "scratch", ident)
        self.assertTrue(victim.is_dir())

    def lock_path(self):
        target = self.ws / "target"
        target.mkdir(parents=True, exist_ok=True)
        return target / self.mod.LOCK_NAME

    def test_lock_no_env_creates_holds_and_releases(self):
        with self.mod._queue_lock(self.ws) as fd:
            self.assertIsInstance(fd, int)
            self.assertTrue(self.lock_path().is_file())
            other = os.open(self.lock_path(), os.O_RDWR)
            try:
                with self.assertRaises(OSError):
                    fcntl.flock(other, fcntl.LOCK_EX | fcntl.LOCK_NB)
            finally:
                os.close(other)
        again = os.open(self.lock_path(), os.O_RDWR)
        try:
            fcntl.flock(again, fcntl.LOCK_EX | fcntl.LOCK_NB)
            fcntl.flock(again, fcntl.LOCK_UN)
        finally:
            os.close(again)

    def test_lock_env_invalid_and_missing_fd(self):
        for value in ("abc", "999983", "1.5"):
            with self.subTest(value=value):
                with mock.patch.dict(os.environ, {self.mod.LOCK_ENV: value}):
                    with self.assertRaisesRegex(RuntimeError, "invalid"):
                        with self.mod._queue_lock(self.ws):
                            pass

    def test_lock_env_mismatch_refused(self):
        lock = self.lock_path()
        lock.write_text("")
        other_path = self.ws / "other.lock"
        other_path.write_text("")
        fd = os.open(other_path, os.O_RDWR)
        try:
            with mock.patch.dict(os.environ, {self.mod.LOCK_ENV: str(fd)}):
                with self.assertRaisesRegex(RuntimeError, "does not match"):
                    with self.mod._queue_lock(self.ws):
                        pass
        finally:
            os.close(fd)

    def test_lock_env_matching_unlocked_fd_refused(self):
        lock = self.lock_path()
        fd = os.open(lock, os.O_CREAT | os.O_RDWR, 0o600)
        try:
            with mock.patch.dict(os.environ, {self.mod.LOCK_ENV: str(fd)}):
                with self.assertRaisesRegex(RuntimeError, "is not held"):
                    with self.mod._queue_lock(self.ws):
                        pass
        finally:
            os.close(fd)

    def test_lock_env_matching_fd_yields(self):
        lock = self.lock_path()
        fd = os.open(lock, os.O_CREAT | os.O_RDWR, 0o600)
        try:
            fcntl.flock(fd, fcntl.LOCK_EX)
            with mock.patch.dict(os.environ, {self.mod.LOCK_ENV: str(fd)}):
                with self.mod._queue_lock(self.ws) as yielded:
                    self.assertEqual(yielded, fd)
        finally:
            os.close(fd)

    def test_lock_symlink_target_refused(self):
        real = self.ws / "real-target"
        real.mkdir()
        os.symlink(real, self.ws / "target")
        with self.assertRaisesRegex(RuntimeError, "unsafe target directory"):
            with self.mod._queue_lock(self.ws):
                pass

    def test_next_prune_refusals(self):
        with self.assertRaisesRegex(RuntimeError, "unavailable"):
            self.mod._next_prune(self.ws, "app1", False, 0)
        script = self.ws / "scripts/local/build-cache.ts"
        script.write_text("")
        with mock.patch.object(self.mod.shutil, "which", return_value=None):
            with self.assertRaisesRegex(RuntimeError, "bun is not available"):
                self.mod._next_prune(self.ws, "app1", False, 0)

    def test_env_target_drift_denied(self):
        outside = str(self.ws.parent / "outside-target")
        for env in (
            {"CARGO_TARGET_DIR": outside},
            {"CARGO_BUILD_TARGET_DIR": outside},
            {"SCCACHE_DIR": outside},
            {"SCCACHE_SERVER_UDS": outside},
            {"CARGO_TARGET_DIR": "../outside-target"},
            {"SCCACHE_DIR": str(self.ws)},
        ):
            with self.subTest(env=env):
                self.assert_env_denied(env)

    def test_env_target_allowed(self):
        for env in (
            {},
            {"CARGO_TARGET_DIR": str(self.ws / "target/sub")},
            {"CARGO_TARGET_DIR": "target"},
            {"CARGO_TARGET_DIR": ""},
            {"SCCACHE_DIR": str(self.ws / "target/sccache")},
            {"SCCACHE_SERVER_UDS": str(self.ws / "target/sccache.sock")},
        ):
            with self.subTest(env=env):
                self.assert_env_ok(env)

    def test_env_shared_sccache_and_lane(self):
        shared = self.mod.SHARED_SCCACHE_DIR
        self.assertEqual(str(shared), "/Volumes/NVME/erpx/target/sccache")
        self.assert_env_ok({"SCCACHE_DIR": str(shared)})
        self.assert_env_ok({"SCCACHE_SERVER_UDS": str(shared / "server.sock")})
        self.assert_env_denied({"SCCACHE_DIR": str(shared / "sub")})
        self.assert_env_denied({"SCCACHE_DIR": "/tmp/evil-cache"})
        self.assert_env_denied({"SCCACHE_SERVER_UDS": "/tmp/evil.sock"})
        self.assert_env_ok({"SCCACHE_CACHE_SIZE": "120G"})
        self.assert_env_denied({"SCCACHE_CACHE_SIZE": "121G"})
        for lane in ("writer", "verify", "ui", "test"):
            with self.subTest(lane=lane):
                self.assert_env_ok({"ERPX_BUILD_LANE": lane})
        self.assert_env_ok({"ERPX_BUILD_LANE": "writer", "CARGO_BUILD_JOBS": "7"})
        self.assert_env_ok({"ERPX_BUILD_LANE": "verify", "CARGO_BUILD_JOBS": "3"})
        self.assert_env_denied({"ERPX_BUILD_LANE": "bogus"})
        self.assert_env_denied({"ERPX_BUILD_LANE": "writer", "CARGO_BUILD_JOBS": "8"})
        self.assert_env_denied({"ERPX_BUILD_LANE": "ui", "CARGO_BUILD_JOBS": "5"})

    def test_env_wrapper_and_profile_drift(self):
        denied = [
            {"RUSTC_WRAPPER": "ccache"},
            {"RUSTC_WORKSPACE_WRAPPER": "/usr/bin/clang"},
            {"CARGO_BUILD_RUSTC_WRAPPER": "gcc"},
            {"ERPX_CI_CARGO_PROFILE": "full"},
            {"ERPX_CI_CARGO_PROFILE": "compact-v1", "CARGO_INCREMENTAL": "1"},
            {"ERPX_CI_CARGO_PROFILE": "compact-v1", "CARGO_PROFILE_DEV_DEBUG": "2"},
            {"ERPX_CI_CARGO_PROFILE": "compact-v1", "CARGO_PROFILE_TEST_DEBUG": "1"},
            {"CARGO_INCREMENTAL": "yes"},
            {"CARGO_PROFILE_DEV_DEBUG": "3"},
            {"CARGO_PROFILE_TEST_DEBUG": "bogus"},
            {"CARGO_PROFILE_DEV_INCREMENTAL": "2"},
            {"CARGO_PROFILE_DEV_INCREMENTAL": "1"},
            {"CARGO_PROFILE_TEST_INCREMENTAL": "true"},
            {"CARGO_INCREMENTAL": "true"},
            {"RUSTC_WRAPPER": "sccache -x"},
        ]
        for env in denied:
            with self.subTest(env=env):
                self.assert_env_denied(env)
        allowed = [
            {"RUSTC_WRAPPER": "sccache"},
            {"CARGO_BUILD_RUSTC_WRAPPER": "/usr/lib/sccache"},
            {"ERPX_CI_CARGO_PROFILE": "compact-v1", "CARGO_INCREMENTAL": "0", "CARGO_PROFILE_DEV_DEBUG": "0", "CARGO_PROFILE_TEST_DEBUG": ""},
            {"CARGO_PROFILE_DEV_DEBUG": "2"},
            {"CARGO_PROFILE_TEST_INCREMENTAL": "false"},
        ]
        for env in allowed:
            with self.subTest(env=env):
                self.assert_env_ok(env)

    def test_env_jobs_target_size_toolchain_drift(self):
        denied = [
            {"CARGO_BUILD_JOBS": "0"},
            {"CARGO_BUILD_JOBS": "1025"},
            {"CARGO_BUILD_JOBS": "many"},
            {"CARGO_BUILD_TARGET": "bad triple!"},
            {"SCCACHE_CACHE_SIZE": "121G"},
            {"SCCACHE_CACHE_SIZE": "200G"},
            {"SCCACHE_CACHE_SIZE": "0G"},
            {"SCCACHE_CACHE_SIZE": "bogus"},
            {"RUSTUP_TOOLCHAIN": "9.9.9"},
        ]
        for env in denied:
            with self.subTest(env=env):
                self.assert_env_denied(env)
        allowed = [
            {"CARGO_BUILD_JOBS": "1024"},
            {"CARGO_BUILD_TARGET": "x86_64-unknown-linux-gnu"},
            {"SCCACHE_CACHE_SIZE": "10G"},
            {"SCCACHE_CACHE_SIZE": "120G"},
            {"SCCACHE_CACHE_SIZE": "20G"},
            {"SCCACHE_CACHE_SIZE": "512M"},
            {"RUSTUP_TOOLCHAIN": "1.85.0"},
        ]
        for env in allowed:
            with self.subTest(env=env):
                self.assert_env_ok(env)

    def test_env_rustc_and_sccache_port(self):
        denied = [
            {"RUSTC": "ccache"},
            {"RUSTC": "rustc -x"},
            {"RUSTC": "sccache -x"},
            {"RUSTC": "/usr/bin/clang"},
            {"SCCACHE_SERVER_PORT": "abc"},
            {"SCCACHE_SERVER_PORT": "0"},
            {"SCCACHE_SERVER_PORT": "65536"},
            {"SCCACHE_SERVER_PORT": "-1"},
        ]
        for env in denied:
            with self.subTest(env=env):
                self.assert_env_denied(env)
        allowed = [
            {"RUSTC": "rustc"},
            {"RUSTC": "sccache"},
            {"RUSTC": "/usr/lib/rustc"},
            {"SCCACHE_SERVER_PORT": "1"},
            {"SCCACHE_SERVER_PORT": "1234"},
            {"SCCACHE_SERVER_PORT": "65535"},
        ]
        for env in allowed:
            with self.subTest(env=env):
                self.assert_env_ok(env)

    def test_env_rustflags_drift(self):
        denied = [
            {"RUSTFLAGS": "-Z unstable"},
            {"RUSTFLAGS": "--config a=b"},
            {"RUSTFLAGS": "-C incremental"},
            {"CARGO_ENCODED_RUSTFLAGS": "-Cincremental=true"},
            {"RUSTDOCFLAGS": "--config=x"},
            {"ERPX_CI_CARGO_PROFILE": "compact-v1", "RUSTFLAGS": "-C debuginfo=2"},
            {"ERPX_CI_CARGO_PROFILE": "compact-v1", "RUSTFLAGS": "-g"},
        ]
        for env in denied:
            with self.subTest(env=env):
                self.assert_env_denied(env)
        allowed = [
            {"RUSTFLAGS": "-C debuginfo=0"},
            {"RUSTFLAGS": "-C opt-level=2"},
            {"CARGO_ENCODED_RUSTFLAGS": ""},
        ]
        for env in allowed:
            with self.subTest(env=env):
                self.assert_env_ok(env)

    def check_disk(self, free, sub):
        err = io.StringIO()
        with self.patch_disk(free), contextlib.redirect_stderr(err):
            self.mod._check_disk(self.ws, sub)
        return err.getvalue()

    def test_disk_emergency_denies_all_subcommands(self):
        gib = self.mod.GIB
        for sub in ("check", "build", "test", "clippy"):
            with self.subTest(sub=sub):
                with self.patch_disk(39 * gib):
                    with self.assertRaisesRegex(RuntimeError, "emergency floor"):
                        self.mod._check_disk(self.ws, sub)

    def test_disk_critical_denies_large_only(self):
        gib = self.mod.GIB
        for free_gib, denied_subs in [(40, ("build", "test")), (50, ("build",)), (79, ("build",))]:
            for sub in denied_subs:
                with self.subTest(free_gib=free_gib, sub=sub):
                    with self.patch_disk(free_gib * gib):
                        with self.assertRaisesRegex(RuntimeError, "critical floor"):
                            self.mod._check_disk(self.ws, sub)
        self.state()
        err = self.check_disk(50 * gib, "check")
        self.assertIn("warning floor", err)
        err = self.check_disk(80 * gib, "build")
        self.assertIn("warning floor", err)

    def test_disk_warning_boundary(self):
        gib = self.mod.GIB
        self.state()
        self.assertEqual(self.check_disk(150 * gib, "build"), "")
        self.assertIn("warning floor", self.check_disk(149 * gib, "check"))

    def test_disk_hard_budget_blocks_large_only(self):
        gib = self.mod.GIB
        self.state(rust_bytes=551 * gib)
        with self.patch_disk(500 * gib):
            with self.assertRaisesRegex(RuntimeError, "hard budget"):
                self.mod._check_disk(self.ws, "build")
        self.assertEqual(self.check_disk(500 * gib, "check"), "")
        self.state(scratch_bytes=61 * gib)
        with self.patch_disk(500 * gib):
            with self.assertRaisesRegex(RuntimeError, "disposable scratch"):
                self.mod._check_disk(self.ws, "test")
        self.state(next_bytes=11 * gib)
        with self.patch_disk(500 * gib):
            with self.assertRaisesRegex(RuntimeError, "Next.js caches"):
                self.mod._check_disk(self.ws, "build")

    def test_disk_soft_budget_warns_but_allows(self):
        gib = self.mod.GIB
        self.state(rust_bytes=451 * gib)
        self.assertIn("over the soft budget", self.check_disk(500 * gib, "build"))
        self.state(sccache_bytes=121 * gib)
        err = self.check_disk(500 * gib, "build")
        self.assertIn("sccache", err)
        self.assertIn("soft budget", err)

    def test_disk_stale_and_future_state_ignored(self):
        gib = self.mod.GIB
        self.state(rust_bytes=999 * gib, recorded_at=int(time.time()) - 25 * 3600)
        self.assertIsNone(self.mod._read_state(self.ws))
        with self.patch_disk(500 * gib):
            with self.assertRaisesRegex(RuntimeError, "absent, invalid, or stale"):
                self.mod._check_disk(self.ws, "build")
        self.assertIn("absent, invalid, or stale", self.check_disk(500 * gib, "check"))
        self.state(rust_bytes=999 * gib, recorded_at=int(time.time()) + 3600)
        self.assertIsNone(self.mod._read_state(self.ws))
        with self.patch_disk(500 * gib):
            with self.assertRaisesRegex(RuntimeError, "absent, invalid, or stale"):
                self.mod._check_disk(self.ws, "build")
        self.assertIn("absent, invalid, or stale", self.check_disk(500 * gib, "check"))

    def test_disk_unreadable_denied(self):
        with mock.patch.object(self.mod.shutil, "disk_usage", side_effect=OSError("boom")):
            with self.assertRaisesRegex(RuntimeError, "cannot read free disk"):
                self.mod._check_disk(self.ws, "check")

    def test_read_state_validation(self):
        gib = self.mod.GIB
        self.assertIsNone(self.mod._read_state(self.ws))
        data = self.state(rust_bytes=gib, sccache_bytes=2, scratch_bytes=3, scratch_other_bytes=64 * gib, next_bytes=4)
        self.assertEqual(self.mod._read_state(self.ws), {k: data[k] for k in ("rust_bytes", "sccache_bytes", "scratch_bytes", "scratch_other_bytes", "next_bytes")})
        for kw in ({"rust_bytes": True}, {"rust_bytes": -1}, {"rust_bytes": "1"}, {"recorded_at": "now"}):
            with self.subTest(kw=kw):
                self.state(**kw)
                self.assertIsNone(self.mod._read_state(self.ws))
        self.state()
        target = self.ws / "target"
        path = target / self.mod.STATE_FILE
        raw = path.read_text()
        path.unlink()
        (self.ws / "state-real.json").write_text(raw)
        os.symlink(self.ws / "state-real.json", path)
        self.assertIsNone(self.mod._read_state(self.ws))
        path.unlink()
        path.write_text(raw + " " * 70000)
        self.assertIsNone(self.mod._read_state(self.ws))

    def test_write_read_state_roundtrip(self):
        target = self.ws / "target"
        target.mkdir(parents=True, exist_ok=True)
        sizes = {"rust_total": 111, "sccache": 22, "incremental": 0, "dx": 0, "wasm": 0, "rust": 0, "next": 0, "scratch_marked": 33, "scratch_nested": 7, "scratch_other": 44}
        self.mod._write_state(self.ws, sizes)
        state = self.mod._read_state(self.ws)
        self.assertIsNotNone(state)
        self.assertEqual(state["rust_bytes"], 111)
        self.assertEqual(state["sccache_bytes"], 22)
        self.assertEqual(state["scratch_bytes"], 40)
        self.assertEqual(state["scratch_other_bytes"], 44)

    def test_disk_unmarked_scratch_not_budgeted_but_marked_is(self):
        gib = self.mod.GIB
        self.state(scratch_bytes=1 * gib, scratch_other_bytes=64 * gib)
        self.assertEqual(self.check_disk(500 * gib, "build"), "")
        self.state(scratch_bytes=31 * gib, scratch_other_bytes=64 * gib)
        err = self.check_disk(500 * gib, "build")
        self.assertIn("disposable scratch", err)
        self.assertIn("over the soft budget", err)
        self.state(scratch_bytes=61 * gib, scratch_other_bytes=0)
        with self.patch_disk(500 * gib):
            with self.assertRaisesRegex(RuntimeError, "disposable scratch"):
                self.mod._check_disk(self.ws, "build")

    def test_old_state_without_scratch_other_requires_refresh(self):
        gib = self.mod.GIB
        self.state(scratch_bytes=64 * gib)
        path = self.ws / "target" / self.mod.STATE_FILE
        data = json.loads(path.read_text())
        del data["scratch_other_bytes"]
        path.write_text(json.dumps(data) + "\n")
        self.assertIsNone(self.mod._read_state(self.ws))
        with self.patch_disk(500 * gib):
            with self.assertRaisesRegex(RuntimeError, "absent, invalid, or stale"):
                self.mod._check_disk(self.ws, "build")
        self.assertIn("run cache:report", self.check_disk(500 * gib, "check"))

    def test_guard_build_denials_and_allowed(self):
        gib = self.mod.GIB
        self.state()
        with self.patch_disk(500 * gib):
            self.assertIsNone(self.mod.guard_build(self.ws, ["cargo", "check", "--features", "default", "--locked"]))
            self.assertIsNone(self.mod.guard_build(self.ws, ["cargo", "fmt"]))
            self.assertIsNone(self.mod.guard_build(self.ws, ["echo", "hi"]))
        denied = [
            ["cargo", "+nightly", "check", "--locked"],
            ["cargo", "run"],
            ["cargo", "check", "--locked", "--bogus"],
            ["cargo", "check", "--locked", "--target-dir", str(self.ws.parent / "outside")],
            ["cargo", "check"],
            ["sccache", "rustc", "x"],
            ["rustc", "x"],
            ["cargo", "fmt", "--manifest-path", str(self.ws.parent / "outside" / "Cargo.toml")],
            ["cargo", "metadata", "--target-dir", str(self.ws.parent / "outside")],
        ]
        for argv in denied:
            with self.subTest(argv=argv):
                with self.patch_disk(500 * gib):
                    with self.assertRaisesRegex(RuntimeError, "denied build"):
                        self.mod.guard_build(self.ws, argv)
        with mock.patch.dict(os.environ, {"CARGO_TARGET_DIR": str(self.ws.parent / "outside")}), self.patch_disk(500 * gib):
            with self.assertRaisesRegex(RuntimeError, "denied build"):
                self.mod.guard_build(self.ws, ["cargo", "check"])

    def test_guard_build_subs_require_locked(self):
        gib = self.mod.GIB
        self.state()
        for sub in ("check", "test", "build", "clippy", "rustc", "doc", "bench"):
            with self.subTest(sub=sub):
                with self.patch_disk(500 * gib):
                    with self.assertRaisesRegex(RuntimeError, "requires --locked"):
                        self.mod.guard_build(self.ws, ["cargo", sub])
                    self.assertIsNone(self.mod.guard_build(self.ws, ["cargo", sub, "--locked"]))

    def test_guard_dx_and_sccache_wrapped(self):
        gib = self.mod.GIB
        self.state()
        allowed = [
            ["dx", "build"],
            ["dx", "build", "--output", str(self.ws / "target/out")],
            ["sccache", "cargo", "check", "--locked"],
            ["sccache", "dx", "build"],
        ]
        for argv in allowed:
            with self.subTest(argv=argv):
                with self.patch_disk(500 * gib):
                    self.assertIsNone(self.mod.guard_build(self.ws, argv))
        denied = [
            ["dx", "serve"],
            ["sccache", "dx", "serve"],
            ["dx", "build", "--output", str(self.ws.parent / "outside")],
            ["dx", "build", "--out-dir=" + str(self.ws / "outside")],
        ]
        for argv in denied:
            with self.subTest(argv=argv):
                with self.patch_disk(500 * gib):
                    with self.assertRaises(RuntimeError):
                        self.mod.guard_build(self.ws, argv)

    def test_guard_large_build_needs_fresh_state(self):
        gib = self.mod.GIB
        with self.patch_disk(500 * gib):
            with self.assertRaisesRegex(RuntimeError, "absent, invalid, or stale"):
                self.mod.guard_build(self.ws, ["cargo", "build", "--locked"])
            self.assertIsNone(self.mod.guard_build(self.ws, ["cargo", "check", "--locked"]))

    def test_main_report_and_prune_in_fake_ws(self):
        self.incremental(stale=True)
        cand = self.scratch("cand1", old=True)
        result, out, _ = self.capture(self.mod.main, ["report", "--scratch"])
        self.assertEqual(result, 0)
        self.assertIn("Scratch .scratch/dev (excluding credentials)", out)
        self.assertNotIn("Rust target", out)
        result, out, _ = self.capture(self.mod.main, ["report", "--rust"])
        self.assertEqual(result, 0)
        self.assertIn("Rust target", out)
        self.assertNotIn("Scratch .scratch/dev", out)
        with mock.patch.object(self.mod, "_ref_active", return_value=False):
            result, out, _ = self.capture(self.mod.main, ["prune", "--scratch"])
        self.assertEqual(result, 0)
        self.assertTrue(cand.is_dir())
        self.assertIn("Would remove", out)
        with mock.patch.object(self.mod, "_ref_active", return_value=False):
            result, out, _ = self.capture(self.mod.main, ["prune", "--scratch", "--apply"])
        self.assertEqual(result, 0)
        self.assertFalse(cand.exists())
        self.assertIn("Removed", out)

    def test_main_dry_prune_creates_no_lock(self):
        cand = self.scratch("cand1", old=True)
        with mock.patch.object(self.mod, "_ref_active", return_value=False):
            result, out, _ = self.capture(self.mod.main, ["prune", "--scratch"])
        self.assertEqual(result, 0)
        self.assertTrue(cand.is_dir())
        self.assertIn("Would remove", out)
        self.assertFalse(self.lock_path().exists())

    def test_main_next_prune_refused_without_entrypoint(self):
        err = io.StringIO()
        with contextlib.redirect_stderr(err):
            result = self.mod.main(["next-prune", "app1"])
        self.assertEqual(result, 1)
        self.assertIn("unavailable", err.getvalue())


if __name__ == "__main__":
    unittest.main()
