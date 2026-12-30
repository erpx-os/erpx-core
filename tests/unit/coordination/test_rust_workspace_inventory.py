import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
SCRIPT = ROOT / "scripts/testing/rust_workspace_inventory.py"
TMP = ROOT / ".scratch/dev/coordination/drain23/testmap62/testtmp"


class Inventory(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        TMP.mkdir(parents=True, exist_ok=True)

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory(dir=TMP)
        self.addCleanup(self.tmp.cleanup)
        self.ws = Path(self.tmp.name).resolve() / "ws"
        self.ws.mkdir(parents=True)

    def w(self, rel, text=""):
        p = self.ws / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(text)
        return p

    def skeleton(self, members, wsdeps="", patch="", extra=""):
        self.w("Cargo.toml", f'[workspace]\nmembers={members}\nresolver="2"\n{extra}' + wsdeps + patch)
        self.w("Cargo.lock")
        self.w("rust-toolchain.toml")
        (self.ws / "platform/contracts").mkdir(parents=True, exist_ok=True)
        (self.ws / "migrations/postgres").mkdir(parents=True, exist_ok=True)
        (self.ws / "apps/launcher/src").mkdir(parents=True, exist_ok=True)
        self.w("apps/launcher/src/main.rs", "fn main() {}\n")

    def crate(self, rel, name, files=None, extra="", pkg="", edition="2021"):
        self.w(
            f"{rel}/Cargo.toml",
            f'[package]\nname="{name}"\nversion="0.1.0"\nedition="{edition}"\n{pkg}{extra}',
        )
        for path, text in (files or {}).items():
            self.w(f"{rel}/{path}", text)

    def cli(self, *args):
        return subprocess.run(
            [sys.executable, str(SCRIPT), *args], capture_output=True, text=True
        )

    def inv(self, *args):
        if "--lenient" not in args:
            args = (*args, "--lenient")
        r = self.cli(str(self.ws), *args)
        self.assertEqual(r.returncode, 0, r.stderr)
        return json.loads(r.stdout)

    def member(self, data, path):
        found = [m for m in data["members"] if m["path"] == path]
        self.assertEqual(len(found), 1, path)
        return found[0]

    def kinds(self, data, member=None):
        return {
            g["kind"]
            for g in data["unresolved"]
            if member is None or g.get("member") == member
        }

    def exports(self, member, kind=None):
        return {
            e["name"]
            for e in member["public_exports"]
            if kind is None or e["kind"] == kind
        }

    def pos(self):
        self.skeleton(
            '["modules/foo/server","products/foo/ui","platform/composition","platform/shared/server","apps/launcher"]',
            wsdeps='[workspace.dependencies]\nshared-server={path="platform/shared/server", features=["ws-feat"], optional=true}\n',
            patch='[patch.crates-io]\nserde={path="platform/shared/server"}\n',
        )
        lib = (
            "pub mod public_mod;\nmod private_mod;\n"
            "pub use crate::public_mod::PublicTrait;\n"
            "pub use crate::public_mod::Other as OtherAlias;\n"
            "pub use crate::public_mod::{Third, Fourth as FourthAlias, self};\n"
            "use crate::public_mod::PrivateUse;\n"
            "pub trait RootTrait {}\n"
            '#[cfg(feature = "x")]\npub trait FeatureGated {}\n'
            "pub(in crate::public_mod) trait InPub {}\n"
        )
        self.crate(
            "modules/foo/server",
            "foo-server",
            files={
                "src/lib.rs": lib,
                "src/public_mod.rs": "pub trait PublicTrait {}\npub trait Other {}\npub trait Third {}\npub trait Fourth {}\n",
                "src/private_mod.rs": "pub trait PrivateModTrait {}\n",
                "src/main.rs": "fn main() {}\n",
                "src/bin/tool.rs": "fn main() {}\n",
                "src/domain/wf1/mod.rs": "",
                "src/application/commands/wf1/mod.rs": "",
                "src/adapters/http/wf1/mod.rs": "",
                "src/public/wf1/mod.rs": "",
            },
            extra=(
                '[[bin]]\nname="tool"\npath="src/bin/tool.rs"\n'
                "[dependencies]\n"
                'serde={version="1"}\n'
                'shared-server={workspace=true, features=["extra"]}\n'
                'renamed-ui={package="foo-ui", path="../../../products/foo/ui"}\n'
                "[target.'cfg(unix)'.dependencies]\n"
                'libc="0.2"\n'
                "[dev-dependencies]\n"
                'foo-ui={path="../../../products/foo/ui"}\n'
                "[build-dependencies]\n"
                "shared-server={workspace=true}\n"
            ),
        )
        self.crate(
            "products/foo/ui",
            "foo-ui",
            files={"src/lib.rs": "pub mod pages;\n", "src/pages/wf1/mod.rs": ""},
            extra='[dependencies]\nfoo-server={path="../../../modules/foo/server", features=["b","a"]}\n',
        )
        self.crate(
            "platform/composition",
            "composition",
            files={"src/lib.rs": "pub mod products;\n", "src/products/a/mod.rs": ""},
        )
        self.crate(
            "platform/shared/server",
            "shared-server",
            files={
                "src/lib.rs": "pub trait Shared {}\n",
                "src/domain/wf1/mod.rs": "",
            },
        )
        self.crate(
            "apps/launcher",
            "launcher",
            files={"src/main.rs": "pub mod products;\n", "src/products/a/mod.rs": ""},
        )
        return self.ws

    def test_help_and_bad_roots(self):
        r = self.cli("--help")
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn("--lenient", r.stdout)
        self.assertIn("--metadata", r.stdout)
        for root in (self.ws / "missing", self.ws):
            r = self.cli(str(root))
            self.assertEqual(r.returncode, 2)
            self.assertEqual(r.stdout, "")
            self.assertTrue(r.stderr.strip())

    def test_pos_strict_lenient_and_summary(self):
        self.pos()
        strict = self.cli(str(self.ws))
        self.assertEqual(strict.returncode, 0, strict.stderr)
        data = json.loads(strict.stdout)
        lenient = self.inv()
        self.assertEqual(lenient["unresolved"], [])
        self.assertEqual(data["schema"], "rust-workspace-inventory/v1")
        self.assertEqual(data["workspace_root"], ".")
        self.assertIn("not guessed", data["scope"]["exports"])
        self.assertIn("non-test cfg/feature gates not evaluated", data["scope"]["exports"])
        self.assertIn("cfg(test) items excluded", data["scope"]["exports"])
        s = data["summary"]
        self.assertEqual((s["members"], s["packages"], s["owners"]), (5, 5, 5))
        self.assertEqual(
            s["owner_keys"],
            [
                "app:apps/launcher",
                "module:foo",
                "platform:platform/composition",
                "platform:platform/shared",
                "product:foo",
            ],
        )
        self.assertEqual(s["unverifiable_serialized"], 2)
        self.assertEqual(
            [x["kind"] for x in data["unverifiable_serialized"]],
            ["git_mutations", "github_mutations"],
        )
        self.assertEqual(len(data["serialized_shared_paths"]), 7)
        self.assertTrue(all(x["exists"] for x in data["serialized_shared_paths"]))
        by_path = {x["path"]: x for x in data["serialized_shared_paths"]}
        self.assertEqual(
            by_path["Cargo.toml"]["kinds"],
            ["module_registration", "root_cargo_manifest", "shared_dependency_versions"],
        )
        foo = self.member(data, "modules/foo/server")
        self.assertEqual(
            {(b["layer"], b["workflow"]) for b in foo["workflow_boundaries"]},
            {
                ("domain", "wf1"),
                ("application/commands", "wf1"),
                ("adapters/http", "wf1"),
                ("public", "wf1"),
            },
        )
        self.assertEqual(foo["reachable_rs_files"], 5)
        self.assertLessEqual(foo["reachable_rs_files"], foo["rs_files"])
        for path, layer in (
            ("products/foo/ui", "pages"),
            ("platform/composition", "products"),
            ("apps/launcher", "products"),
            ("platform/shared/server", "domain"),
        ):
            m = self.member(data, path)
            self.assertIn((layer, "wf1" if layer != "products" else "a"), [(b["layer"], b["workflow"]) for b in m["workflow_boundaries"]])
            self.assertFalse(m["unresolved"], path)

    def test_pos_exports_alias_grouped_private(self):
        self.pos()
        foo = self.member(self.inv(), "modules/foo/server")
        self.assertEqual(
            self.exports(foo, "use"),
            {
                "crate::public_mod::PublicTrait",
                "OtherAlias",
                "crate::public_mod::Third",
                "FourthAlias",
                "crate::public_mod",
            },
        )
        self.assertEqual(self.exports(foo, "mod"), {"public_mod"})
        self.assertIn("RootTrait", self.exports(foo, "trait"))
        for absent in ("PrivateUse", "InPub", "PrivateModTrait"):
            self.assertNotIn(absent, self.exports(foo))

    def test_pos_dependencies_and_reverse(self):
        self.pos()
        data = self.inv()
        foo = self.member(data, "modules/foo/server")
        deps = {(d["name"], d["kind"]): d for d in foo["dependencies"]}
        renamed = deps[("renamed-ui", "dependencies")]
        self.assertEqual(
            (renamed["package"], renamed["resolved_package"], renamed["external"]),
            ("foo-ui", "foo-ui", False),
        )
        shared = deps[("shared-server", "dependencies")]
        self.assertEqual(shared["features"], ["extra", "ws-feat"])
        self.assertTrue(shared["workspace"])
        self.assertTrue(shared["optional"])
        self.assertEqual(shared["resolved_package"], "shared-server")
        build = deps[("shared-server", "build-dependencies")]
        self.assertEqual(build["features"], ["ws-feat"])
        libc = deps[("libc", "dependencies")]
        self.assertEqual((libc["target"], libc["external"], libc["unresolved"]), ("cfg(unix)", True, False))
        serde = deps[("serde", "dependencies")]
        self.assertEqual(
            (serde["patched"], serde["resolved_package"], serde["external"]),
            (True, "shared-server", False),
        )
        self.assertEqual(deps[("foo-ui", "dev-dependencies")]["resolved_package"], "foo-ui")
        ui = self.member(data, "products/foo/ui")
        self.assertEqual(ui["dependencies"][0]["features"], ["a", "b"])
        self.assertEqual(ui["dependencies"][0]["resolved_package"], "foo-server")
        self.assertEqual(
            [(c["path"], c["kind"]) for c in foo["reverse_callers"]],
            [("products/foo/ui", "dependencies")],
        )
        shared_m = self.member(data, "platform/shared/server")
        self.assertEqual(len(shared_m["reverse_callers"]), 2)
        self.assertTrue(
            all(
                c["path"] == "modules/foo/server" and c["kind"] == "dependencies"
                for c in shared_m["reverse_callers"]
            )
        )
        self.assertEqual(
            [(c["path"], c["kind"]) for c in ui["reverse_callers"]],
            [("modules/foo/server", "dependencies")],
        )

    def test_exports_false_positives(self):
        self.skeleton('["modules/foo/server"]')
        lib = r"""pub mod public_mod;
mod private_mod;
pub use crate::public_mod::PublicTrait;
const Q: char = '"';
pub trait AfterCharQuote {}
const E: char = '\'';
pub trait AfterEscapedChar {}
const R: &str = r#"pub trait FakeRaw {}"#;
pub trait AfterRaw {}
const BR: &[u8] = br#"pub trait FakeByteRaw {}"#;
pub trait AfterByteRaw {}
const S: &str = "pub trait FakeStr {}";
pub trait AfterStr {}
const BS: &[u8] = b"pub trait FakeByteStr {}";
pub trait AfterByteStr {}
// pub trait FakeComment {}
/* pub trait FakeBlock {} */
/* outer /* inner pub trait FakeNestedComment {} */ still */
#[cfg(test)]
mod tests_inline { pub trait TestOnlyTrait {} }
#[cfg(test)] pub trait TestOnlyRoot {}
#[cfg(test)]
pub use crate::public_mod::PublicTrait as TestOnlyUse;
#[cfg(any(test, feature = "x"))]
pub trait TestOrFeature {}
pub struct RealStruct { pub field: i32 }
pub(crate) struct CrateOnly {}
pub(in crate::public_mod) trait InOnly {}
mod private_inline { pub trait PrivateInlineTrait {} }
pub mod inline_pub { pub trait NestedTrait {} }
fn lifetime<'a>(x: &'a str) -> &'a str { x }
pub trait AfterLifetime {}
const B: u8 = b'"';
pub trait AfterByteChar {}
pub const REAL_CONST: i32 = 1;
pub async fn real_async() {}
pub unsafe fn real_unsafe() {}
"""
        self.crate(
            "modules/foo/server",
            "foo-server",
            files={
                "src/lib.rs": lib,
                "src/public_mod.rs": "pub trait PublicTrait {}\n",
                "src/private_mod.rs": "pub trait PrivateModTrait {}\n",
                "src/domain/wf1/mod.rs": "pub trait DomainTrait {}\n",
            },
        )
        foo = self.member(self.inv(), "modules/foo/server")
        names = self.exports(foo)
        good = {
            "AfterCharQuote",
            "AfterEscapedChar",
            "AfterRaw",
            "AfterByteRaw",
            "AfterStr",
            "AfterByteStr",
            "AfterLifetime",
            "AfterByteChar",
            "RealStruct",
            "REAL_CONST",
            "real_async",
            "real_unsafe",
            "public_mod",
            "crate::public_mod::PublicTrait",
        }
        bad = {
            "FakeRaw",
            "FakeByteRaw",
            "FakeStr",
            "FakeByteStr",
            "FakeComment",
            "FakeBlock",
            "FakeNestedComment",
            "TestOnlyTrait",
            "TestOnlyRoot",
            "TestOnlyUse",
            "TestOrFeature",
            "PrivateInlineTrait",
            "NestedTrait",
            "CrateOnly",
            "InOnly",
            "PrivateModTrait",
            "DomainTrait",
        }
        self.assertEqual(bad & names, set())
        self.assertEqual(good - names, set())
        m = {e["name"]: e["kind"] for e in foo["public_exports"]}
        self.assertEqual(m["real_async"], "fn")
        self.assertEqual(m["RealStruct"], "struct")

    def test_reachable_mod_files_and_cfg_test(self):
        self.skeleton('["modules/foo/server"]')
        self.crate(
            "modules/foo/server",
            "foo-server",
            files={
                "src/lib.rs": "pub mod a;\nmod b;\npub mod c;\n#[cfg(test)]\nmod tests { pub trait T {} }\n",
                "src/a.rs": "pub mod inner;\n",
                "src/a/inner.rs": "",
                "src/b.rs": "",
                "src/c/mod.rs": "",
                "src/domain/wf1/mod.rs": "",
            },
        )
        foo = self.member(self.inv(), "modules/foo/server")
        self.assertEqual(foo["reachable_rs_files"], 5)
        self.assertLessEqual(foo["reachable_rs_files"], foo["rs_files"])

    def test_dependencies_negative_paths(self):
        self.skeleton(
            '["modules/foo/server"]',
            wsdeps='[workspace.dependencies]\nbad-ws-path={path="platform/contracts"}\n',
        )
        self.crate(
            "modules/foo/server",
            "foo-server",
            files={"src/lib.rs": "", "src/domain/wf1/mod.rs": ""},
            extra=(
                "[dependencies]\n"
                'missing-path={path="missing-dir"}\n'
                'not-member={path="../../../platform/contracts"}\n'
                'outside={path="../../../../outside"}\n'
                "undefined-ws={workspace=true}\n"
                "bad-ws-path={workspace=true}\n"
                'foo-server="1"\n'
            ),
        )
        data = self.inv()
        self.assertEqual(self.cli(str(self.ws)).returncode, 1)
        self.assertEqual(self.inv()["summary"]["unresolved"], data["summary"]["unresolved"])
        self.assertLessEqual(
            {
                "dependency_path_missing",
                "dependency_path_not_workspace_member",
                "dependency_path_outside_workspace",
                "workspace_dependency_missing",
                "workspace_dependency_path_not_member",
            },
            self.kinds(data, "modules/foo/server"),
        )
        foo = self.member(data, "modules/foo/server")
        by_name = {d["name"]: d for d in foo["dependencies"]}
        for name in ("missing-path", "not-member", "outside", "undefined-ws", "bad-ws-path"):
            self.assertTrue(by_name[name]["unresolved"], name)
        own = by_name["foo-server"]
        self.assertEqual(
            (own["external"], own["name_matches_member"], own["unresolved"]),
            (True, True, False),
        )
        self.assertTrue(foo["unresolved"])

    def test_crate_roots_autodiscovery_explicit_and_missing(self):
        self.skeleton(
            '["modules/foo/server","platform/shared/server","platform/composition","apps/launcher"]'
        )
        self.crate(
            "modules/foo/server",
            "foo-server",
            files={
                "src/lib.rs": "",
                "src/main.rs": "fn main() {}\n",
                "src/bin/tool.rs": "fn main() {}\n",
                "src/bin/extra.rs": "fn main() {}\n",
                "src/bin/sub/main.rs": "fn main() {}\n",
                "src/domain/wf1/mod.rs": "",
            },
            extra='[[bin]]\nname="tool"\npath="src/bin/tool.rs"\n',
        )
        self.crate(
            "platform/shared/server",
            "shared-server",
            files={
                "src/custom.rs": "",
                "src/main.rs": "fn main() {}\n",
                "src/domain/wf1/mod.rs": "",
            },
            extra='[lib]\npath="src/custom.rs"\n',
        )
        self.crate(
            "platform/composition",
            "composition",
            files={
                "src/lib.rs": "",
                "src/bin/named/main.rs": "fn main() {}\n",
                "src/products/a/mod.rs": "",
            },
            extra='[[bin]]\nname="named"\n[[bin]]\nname="ghost"\n',
        )
        self.crate(
            "apps/launcher",
            "launcher",
            files={"src/main.rs": "fn main() {}\n", "src/products/a/mod.rs": ""},
        )
        data = self.inv()
        foo = self.member(data, "modules/foo/server")
        for root in (
            "modules/foo/server/src/lib.rs",
            "modules/foo/server/src/main.rs",
            "modules/foo/server/src/bin/tool.rs",
            "modules/foo/server/src/bin/extra.rs",
            "modules/foo/server/src/bin/sub/main.rs",
        ):
            self.assertIn(root, foo["crate_roots"])
        shared = self.member(data, "platform/shared/server")
        self.assertIn("platform/shared/server/src/custom.rs", shared["crate_roots"])
        self.assertIn("platform/shared/server/src/main.rs", shared["crate_roots"])
        comp = self.member(data, "platform/composition")
        self.assertIn("platform/composition/src/bin/named/main.rs", comp["crate_roots"])
        missing = [
            g for g in data["unresolved"] if g["kind"] == "crate_root_explicit_missing"
        ]
        self.assertEqual(len(missing), 1)
        self.assertEqual(missing[0]["member"], "platform/composition")
        self.assertTrue(missing[0]["path"].endswith("src/bin/ghost/main.rs"))
        self.assertEqual(self.cli(str(self.ws)).returncode, 1)

    def test_crate_roots_missing_lib_and_outside(self):
        self.skeleton('["platform/aaa/server","platform/bbb/server","platform/ccc/server"]')
        self.crate(
            "platform/aaa/server",
            "aaa",
            files={"src/domain/wf1/mod.rs": ""},
            extra='[lib]\npath="src/missing_lib.rs"\n',
        )
        self.crate(
            "platform/bbb/server",
            "bbb",
            files={"src/domain/wf1/mod.rs": ""},
            extra='[lib]\npath="../../outside.rs"\n',
        )
        self.crate(
            "platform/ccc/server",
            "ccc",
            files={"src/domain/wf1/mod.rs": ""},
            extra='[lib]\npath="../shared.rs"\n',
        )
        data = self.inv()
        self.assertIn(
            "crate_root_explicit_missing", self.kinds(data, "platform/aaa/server")
        )
        self.assertEqual(
            self.member(data, "platform/aaa/server")["crate_roots"], []
        )
        for rel in ("platform/bbb/server", "platform/ccc/server"):
            self.assertIn("crate_root_outside_workspace", self.kinds(data, rel))
            self.assertEqual(self.member(data, rel)["crate_roots"], [])

    def test_autobins_false_and_2015(self):
        self.skeleton('["platform/aaa/server","platform/bbb/server"]')
        self.crate(
            "platform/aaa/server",
            "aaa",
            files={
                "src/lib.rs": "",
                "src/main.rs": "fn main() {}\n",
                "src/bin/tool.rs": "fn main() {}\n",
                "src/bin/extra.rs": "fn main() {}\n",
                "src/domain/wf1/mod.rs": "",
            },
            extra='[[bin]]\nname="tool"\npath="src/bin/tool.rs"\n',
            pkg="autobins=false\n",
        )
        self.crate(
            "platform/bbb/server",
            "bbb",
            edition="2015",
            files={
                "src/lib.rs": "",
                "src/main.rs": "fn main() {}\n",
                "src/bin/extra.rs": "fn main() {}\n",
                "src/domain/wf1/mod.rs": "",
            },
        )
        data = self.inv()
        aaa = self.member(data, "platform/aaa/server")
        self.assertEqual(
            aaa["crate_roots"],
            ["platform/aaa/server/src/bin/tool.rs", "platform/aaa/server/src/lib.rs"],
        )
        bbb = self.member(data, "platform/bbb/server")
        self.assertEqual(bbb["crate_roots"], ["platform/bbb/server/src/lib.rs"])

    def test_boundaries_flat_beside_workflows(self):
        self.skeleton(
            '["modules/foo/server","products/foo/ui","platform/composition","apps/launcher"]'
        )
        self.crate(
            "modules/foo/server",
            "foo-server",
            files={
                "src/lib.rs": "",
                "src/domain/wf1/mod.rs": "",
                "src/domain/loose.rs": "",
                "src/adapters/http/wf1/mod.rs": "",
                "src/adapters/loose.rs": "",
                "src/application/commands/wf1/mod.rs": "",
                "src/top_loose.rs": "",
            },
        )
        self.crate(
            "products/foo/ui",
            "foo-ui",
            files={"src/lib.rs": "", "src/pages/loose.rs": ""},
        )
        self.crate(
            "platform/composition",
            "composition",
            files={"src/lib.rs": "", "src/products/loose.rs": ""},
        )
        self.crate(
            "apps/launcher",
            "launcher",
            files={"src/main.rs": "fn main() {}\n", "src/products/a/mod.rs": ""},
        )
        data = self.inv()
        foo = self.member(data, "modules/foo/server")
        self.assertEqual(
            {(b["layer"], b["workflow"]) for b in foo["workflow_boundaries"]},
            {("domain", "wf1"), ("adapters/http", "wf1"), ("application/commands", "wf1")},
        )
        flat_gaps = {
            (g["path"], tuple(g.get("files", ())))
            for g in data["unresolved"]
            if g["kind"] == "layer_flat_files_beside_workflows" and g.get("member") == "modules/foo/server"
        }
        self.assertIn(
            ("modules/foo/server/src/domain", ("modules/foo/server/src/domain/loose.rs",)),
            flat_gaps,
        )
        self.assertIn(
            ("modules/foo/server/src/adapters", ("modules/foo/server/src/adapters/loose.rs",)),
            flat_gaps,
        )
        self.assertIn("modules/foo/server/src/top_loose.rs", foo["flat_layers"])
        ui = self.member(data, "products/foo/ui")
        self.assertEqual(ui["workflow_boundaries"], [])
        self.assertIn("products/foo/ui/src/pages", ui["flat_layers"])
        self.assertIn("no_workflow_boundaries", self.kinds(data, "products/foo/ui"))
        comp = self.member(data, "platform/composition")
        self.assertEqual(comp["workflow_boundaries"], [])
        self.assertNotIn("no_workflow_boundaries", self.kinds(data, "platform/composition"))
        launcher = self.member(data, "apps/launcher")
        self.assertEqual(
            [(b["layer"], b["workflow"]) for b in launcher["workflow_boundaries"]],
            [("products", "a")],
        )
        self.assertEqual(self.cli(str(self.ws)).returncode, 1)

    def test_feature_candidates_follow_reachable_operations_and_keep_transition_paths(self):
        self.skeleton('["modules/finance/server", "products/finance/ui", "products/commercial/ui-dioxus"]')
        self.crate("modules/finance/server", "finance-server", files={
            "src/lib.rs": "mod invoices;\nmod payments;\nmod domain;\n",
            "src/invoices/mod.rs": "mod create;\nmod rules;\nmod approve;\n",
            "src/invoices/create/mod.rs": "mod command;\nmod validation;\n",
            "src/invoices/create/command.rs": "fn create() -> i32 { 1 }",
            "src/invoices/create/validation.rs": "fn valid(x: i32) -> bool { x > 0 }",
            "src/invoices/approve.rs": "fn approve(x: bool) -> bool { x }",
            "src/invoices/rules.rs": "struct Invoice;",
            "src/invoices/unregistered.rs": "fn ghost() -> bool { true }",
            "src/payments.rs": "pub fn refund() -> bool { true }",
            "src/domain/mod.rs": "mod legacy;\n",
            "src/domain/legacy/mod.rs": "pub fn retained() -> bool { true }",
        })
        for product, ui in (("finance", "ui"), ("commercial", "ui-dioxus")):
            self.crate(f"products/{product}/{ui}", f"{product}-ui", files={
                "src/lib.rs": "mod invoices;\nmod routes;\n",
                "src/routes.rs": "fn register() -> i32 { 1 }",
                "src/invoices/mod.rs": "mod create;\nmod port;\n",
                "src/invoices/create/mod.rs": "pub fn create() -> bool { true }",
                "src/invoices/port.rs": "pub trait InvoicePort {}",
            })
        data = self.inv()
        self.assertEqual(data["summary"]["feature_candidates"], 4)
        self.assertIn("No entry certifies", data["scope"]["workflow_boundaries"])
        backend = self.member(data, "modules/finance/server")
        bounds = {(b["layer"], b["workflow"]): b for b in backend["workflow_boundaries"]}
        self.assertEqual(set(bounds), {("domain", "legacy"), ("feature", "invoices"), ("feature", "payments")})
        invoices = bounds["feature", "invoices"]
        self.assertEqual(invoices["operations"], ["approve", "create", "valid"])
        self.assertEqual(invoices["rs_files"], 6)
        self.assertNotIn("modules/finance/server/src/invoices/unregistered.rs", invoices["files"])
        payments = bounds["feature", "payments"]
        self.assertEqual(payments["path"], "modules/finance/server/src/payments.rs")
        self.assertNotIn(payments["path"], backend["flat_layers"])
        for path in ("products/finance/ui", "products/commercial/ui-dioxus"):
            ui = self.member(data, path)
            self.assertEqual(len(ui["workflow_boundaries"]), 1)
            feature = ui["workflow_boundaries"][0]
            self.assertEqual((feature["layer"], feature["workflow"], feature["operations"]),
                             ("feature", "invoices", ["create"]))
            self.assertFalse(ui["unresolved"])

    def test_infrastructure_placeholders_reexports_and_test_only_modules_have_no_feature_credit(self):
        self.skeleton('["modules/finance/server"]')
        self.crate("modules/finance/server", "finance-server", files={
            "src/lib.rs": "mod shared;\nmod empty;\nmod facade;\nmod ignored;\nmod stub;\nmod test_only;\n#[cfg(test)]\nmod fixture;\n",
            "src/shared/mod.rs": "pub fn helper() -> bool { true }",
            "src/empty/mod.rs": "",
            "src/facade.rs": "pub use crate::shared::helper;",
            "src/ignored.rs": 'const TEXT: &str = "fn pretend() { true }";',
            "src/stub.rs": "fn fake() { todo!() }\nfn nothing() {}",
            "src/fixture.rs": "fn fixture() -> bool { true }",
            "src/test_only.rs": "#[test]\nfn only() { assert!(true); }\n#[cfg(test)]\nfn helper() -> bool { true }",
            "src/unregistered/create.rs": "pub fn create() -> bool { true }",
        })
        data = self.inv()
        self.assertEqual(data["summary"]["feature_candidates"], 0)
        self.assertIn("no_workflow_boundaries", self.kinds(data, "modules/finance/server"))

    def test_member_expansion_glob_exclude_duplicate_invalid(self):
        self.skeleton(
            '["modules/*/server","modules/foo/server","../outside","modules/nope/*","platform/composition","apps/launcher"]',
            extra='exclude=["modules/bar/server"]\ndefault-members=["platform/composition"]\n',
        )
        for rel, name in (
            ("modules/foo/server", "foo-server"),
            ("modules/bar/server", "bar-server"),
        ):
            self.crate(rel, name, files={"src/lib.rs": "", "src/domain/wf1/mod.rs": ""})
        self.crate(
            "platform/composition",
            "composition",
            files={"src/lib.rs": "", "src/products/a/mod.rs": ""},
        )
        self.crate(
            "apps/launcher",
            "launcher",
            files={"src/main.rs": "fn main() {}\n", "src/products/a/mod.rs": ""},
        )
        data = self.inv()
        paths = [m["path"] for m in data["members"]]
        self.assertEqual(paths.count("modules/foo/server"), 1)
        self.assertNotIn("modules/bar/server", paths)
        kinds = self.kinds(data)
        self.assertLessEqual(
            {"duplicate_member_entry", "member_path_invalid", "member_glob_no_match", "disk_crate_not_in_workspace"},
            kinds,
        )
        self.assertIn(
            "modules/bar/server",
            [g.get("path") for g in data["unresolved"] if g["kind"] == "disk_crate_not_in_workspace"],
        )
        self.assertIn("../outside", [g.get("path") for g in data["unresolved"] if g["kind"] == "member_path_invalid"])
        self.assertIn(
            "default_members_present", {n["kind"] for n in data["notices"]}
        )

    def test_manifest_missing_duplicate_name_nested_and_disk_owner(self):
        self.skeleton('["modules/foo/server","modules/missing/server","modules/bar/server","modules/baz/server","tools/tool"]')
        self.crate(
            "modules/foo/server",
            "foo-server",
            files={"src/lib.rs": "", "src/domain/wf1/mod.rs": ""},
        )
        self.crate(
            "modules/bar/server",
            "foo-server",
            files={"src/lib.rs": "", "src/domain/wf1/mod.rs": ""},
        )
        self.crate(
            "modules/baz/server",
            "baz-server",
            files={"src/lib.rs": "", "src/domain/wf1/mod.rs": ""},
            extra="[workspace]\n",
        )
        self.crate(
            "tools/tool",
            "tool",
            files={"src/lib.rs": "", "src/domain/wf1/mod.rs": ""},
        )
        self.crate(
            "modules/extra/server",
            "extra-server",
            files={"src/lib.rs": "", "src/domain/wf1/mod.rs": ""},
        )
        data = self.inv()
        self.assertIn("member_manifest_missing", self.kinds(data))
        self.assertIn("duplicate_package_name", self.kinds(data))
        self.assertIn("nested_workspace_member", self.kinds(data))
        self.assertIn("disk_crate_not_in_workspace", self.kinds(data))
        self.assertIn("modules/extra/server", [g.get("path") for g in data["unresolved"] if g["kind"] == "disk_crate_not_in_workspace"])
        self.assertIn("owner_unresolved", self.kinds(data, "tools/tool"))
        tool = self.member(data, "tools/tool")
        self.assertEqual((tool["owner"], tool["owner_kind"], tool["owner_key"]), (None, None, None))
        self.assertTrue(tool["unresolved"])
        self.assertEqual(data["summary"]["packages"], len({m["package"] for m in data["members"]}))

    def test_serialized_missing_and_crate_root_missing(self):
        self.w('Cargo.toml', '[workspace]\nmembers=["modules/foo/server"]\nresolver="2"\n')
        self.crate(
            "modules/foo/server",
            "foo-server",
            files={"src/domain/wf1/mod.rs": ""},
        )
        data = self.inv()
        self.assertEqual(self.cli(str(self.ws)).returncode, 1)
        missing = {
            g["path"]
            for g in data["unresolved"]
            if g["kind"] == "serialized_path_missing"
        }
        self.assertLessEqual(
            {"Cargo.lock", "rust-toolchain.toml", "platform/contracts", "platform/composition", "migrations/postgres", "apps/launcher/src/main.rs"},
            missing,
        )
        self.assertIn("crate_root_missing", self.kinds(data, "modules/foo/server"))
        foo = self.member(data, "modules/foo/server")
        self.assertEqual(foo["crate_roots"], [])
        self.assertTrue(foo["unresolved"])

    def meta(self, members, extra=None, omit=(), drop_members=False):
        pkgs = [
            {
                "id": m["package"],
                "name": m["package"],
                "manifest_path": str(self.ws / m["manifest"]),
            }
            for m in members
            if m["path"] not in omit
        ]
        ids = [p["id"] for p in pkgs]
        if extra:
            pkgs.append(extra)
            ids.append(extra["id"])
        doc = {
            "workspace_root": str(self.ws),
            "packages": pkgs,
            "workspace_members": [] if drop_members else ids,
        }
        p = self.ws.parent / "metadata.json"
        p.write_text(json.dumps(doc))
        return p

    def test_metadata_valid_invalid_missing_and_mismatch(self):
        self.pos()
        base = self.inv()
        members = base["members"]
        good = self.meta(members)
        r = self.cli(str(self.ws), "--metadata", str(good))
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(json.loads(r.stdout)["unresolved"], [])
        bad = self.ws.parent / "bad.json"
        bad.write_text("{nope")
        for path in (bad, self.ws.parent / "absent.json"):
            data = self.inv("--metadata", str(path))
            self.assertIn("metadata_invalid", self.kinds(data))
            r = self.cli(str(self.ws), "--metadata", str(path))
            self.assertEqual(r.returncode, 1)
        subset = self.meta(members, omit={"apps/launcher"})
        data = self.inv("--metadata", str(subset))
        self.assertIn("static_member_not_in_metadata", self.kinds(data))
        self.assertIn(
            "apps/launcher",
            [g.get("path") for g in data["unresolved"] if g["kind"] == "static_member_not_in_metadata"],
        )
        self.w("platform/contracts/Cargo.toml", '[package]\nname="extra"\nversion="0.1.0"\n')
        extra = {
            "id": "extra-pkg",
            "name": "extra-pkg",
            "manifest_path": str(self.ws / "platform/contracts/Cargo.toml"),
        }
        superset = self.meta(members, extra=extra)
        data = self.inv("--metadata", str(superset))
        self.assertIn("metadata_member_not_in_static_workspace", self.kinds(data))
        empty = self.meta(members, drop_members=True)
        data = self.inv("--metadata", str(empty))
        self.assertIn("metadata_workspace_members_missing", self.kinds(data))


if __name__ == "__main__":
    unittest.main()
