import contextlib
import copy
import importlib.util
import io
import json
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
WS = "/ws"
SPEC = importlib.util.spec_from_file_location(
    "rust_product_boundaries", ROOT / "scripts/testing/rust_product_boundaries.py"
)
GUARD = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(GUARD)


def dep(name, path=None, kind=None, rename=None, target=None, source=None):
    return {
        "name": name,
        "path": path,
        "kind": kind,
        "rename": rename,
        "target": target,
        "source": source,
        "optional": False,
    }


def pkg(name, rel, deps=(), targets=()):
    return {
        "id": f"path+file://{WS}/{rel}#erpx@{name}",
        "name": name,
        "manifest_path": f"{WS}/{rel}/Cargo.toml",
        "dependencies": list(deps),
        "targets": list(targets),
    }


def tgt(name, kind):
    return {"name": name, "kind": [kind]}


def meta(pkgs):
    return {
        "workspace_root": WS,
        "workspace_members": [p["id"] for p in pkgs],
        "packages": list(pkgs),
    }


def base(alpha_deps=()):
    return meta(
        [
            pkg(
                "erpx-alpha-product-ui",
                "products/alpha/ui",
                alpha_deps,
            ),
            pkg("erpx-alpha-helper", "products/alpha/helper"),
            pkg("erpx-beta-product-ui", "products/beta/ui-dioxus"),
            pkg("erpx-client", "platform/client"),
            pkg("erpx-platform-composition", "platform/composition"),
            pkg("erpx-launcher", "apps/launcher"),
            pkg("erpx-finance-server", "modules/finance/server"),
            pkg("erpx-other-server", "modules/other/server"),
        ]
    )


BETA = f"{WS}/products/beta/ui-dioxus"
CLIENT = f"{WS}/platform/client"


def put(root, rel, text):
    path = Path(root) / rel
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")
    return path


def mkcrate(root, name, rel, files):
    put(root, f"{rel}/Cargo.toml", f'[package]\nname = "{name}"\n')
    for suffix, text in files.items():
        put(root, f"{rel}/{suffix}", text)
    return {
        "id": f"path+file://{root}/{rel}#erpx@{name}",
        "name": name,
        "manifest_path": str(Path(root) / rel / "Cargo.toml"),
        "dependencies": [],
    }


def mkmeta(root, pkgs):
    return {
        "workspace_root": str(root),
        "workspace_members": [p["id"] for p in pkgs],
        "packages": list(pkgs),
    }


def trait_src(name):
    return "pub trait " + name + " {\n    fn go(&self);\n}\n"


def impl_src(trait, typ, qual=None):
    head = f"{qual}::{trait}" if qual else trait
    return f"impl {head} for {typ} {{}}\n"


def mock_src(trait, typ):
    return "#[cfg(test)]\nmod tests {\n    " + impl_src(trait, typ) + "}\n"


def run_inv(root, meta):
    path = put(root, "meta.json", json.dumps(meta))
    out, err = io.StringIO(), io.StringIO()
    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
        code = GUARD.main([str(root), "--metadata", str(path), "--inventory"])
    return code, (json.loads(out.getvalue()) if out.getvalue().strip() else None), err.getvalue()


class Boundaries(unittest.TestCase):
    def test_plain_cross_product_is_flagged(self):
        got = GUARD.hits(base([dep("erpx-beta-product-ui", BETA)]))
        self.assertEqual(len(got), 1)
        self.assertEqual(got[0].src, "products/alpha/ui/Cargo.toml")
        self.assertEqual(got[0].dst, "products/beta/ui-dioxus/Cargo.toml")
        self.assertEqual(got[0].dep, "erpx-beta-product-ui")
        self.assertEqual(got[0].dst_name, "erpx-beta-product-ui")

    def test_renamed_cross_product_is_flagged_by_path(self):
        got = GUARD.hits(
            base([dep("erpx-beta-product-ui", BETA, rename="beta_alias")])
        )
        self.assertEqual(len(got), 1)
        self.assertEqual(got[0].rename, "beta_alias")
        self.assertIn("renamed as 'beta_alias'", GUARD.fmt(got[0]))
        self.assertIn("products/alpha/ui/Cargo.toml", GUARD.fmt(got[0]))
        self.assertIn("products/beta/ui-dioxus/Cargo.toml", GUARD.fmt(got[0]))

    def test_target_specific_cross_product_is_flagged(self):
        got = GUARD.hits(
            base(
                [
                    dep(
                        "erpx-beta-product-ui",
                        BETA,
                        target='cfg(target_arch = "wasm32")',
                    )
                ]
            )
        )
        self.assertEqual(len(got), 1)
        self.assertIn('cfg(target_arch = "wasm32")', GUARD.fmt(got[0]))

    def test_dev_and_build_cross_product_are_not_production(self):
        got = GUARD.hits(
            base(
                [
                    dep("erpx-beta-product-ui", BETA, kind="dev"),
                    dep("erpx-beta-product-ui", BETA, kind="build"),
                ]
            )
        )
        self.assertEqual(got, [])

    def test_platform_same_product_and_external_are_allowed(self):
        got = GUARD.hits(
            base(
                [
                    dep("erpx-client", CLIENT),
                    dep("erpx-alpha-helper", f"{WS}/products/alpha/helper"),
                    dep(
                        "serde",
                        source="registry+https://github.com/rust-lang/crates.io-index",
                    ),
                ]
            )
        )
        self.assertEqual(got, [])

    def test_composition_application_and_module_sources_are_allowed(self):
        got = meta(
            [
                pkg("erpx-platform-composition", "platform/composition", [dep("erpx-beta-product-ui", BETA)]),
                pkg("erpx-launcher", "apps/launcher", [dep("erpx-beta-product-ui", BETA)]),
                pkg("erpx-finance-server", "modules/finance/server", [dep("erpx-other-server", f"{WS}/modules/other/server"), dep("erpx-beta-product-ui", BETA)]),
                pkg("erpx-beta-product-ui", "products/beta/ui-dioxus"),
                pkg("erpx-other-server", "modules/other/server"),
            ]
        )
        self.assertEqual(GUARD.hits(got), [])

    def test_unresolved_product_path_is_still_flagged(self):
        got = GUARD.hits(
            meta(
                [
                    pkg(
                        "erpx-alpha-product-ui",
                        "products/alpha/ui",
                        [dep("erpx-beta-product-ui", BETA)],
                    )
                ]
            )
        )
        self.assertEqual(len(got), 1)
        self.assertEqual(got[0].dst, "products/beta/ui-dioxus/Cargo.toml")

    def test_multiple_hits_are_sorted(self):
        got = GUARD.hits(
            base(
                [
                    dep("erpx-beta-product-ui", BETA, target="cfg(windows)"),
                    dep("erpx-beta-product-ui", BETA, rename="z_alias"),
                    dep("erpx-beta-product-ui", BETA),
                ]
            )
        )
        self.assertEqual(len(got), 3)
        keys = [(h.src, h.dst, h.dep, h.rename or "", h.cfg or "") for h in got]
        self.assertEqual(keys, sorted(keys))

    def test_cli_metadata_exit_codes(self):
        bad = base([dep("erpx-beta-product-ui", BETA)])
        good = base([dep("erpx-client", CLIENT)])
        with tempfile.TemporaryDirectory() as tmp:
            for payload, code in [(bad, 1), (good, 0)]:
                path = Path(tmp) / "meta.json"
                path.write_text(json.dumps(payload), encoding="utf-8")
                out, err = io.StringIO(), io.StringIO()
                with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
                    got = GUARD.main([WS, "--metadata", str(path)])
                self.assertEqual(got, code)
                if code:
                    self.assertIn("cross-product-production-dependency", err.getvalue())
                    self.assertIn("products/beta/ui-dioxus/Cargo.toml", err.getvalue())
                else:
                    self.assertIn("Rust product boundaries passed", out.getvalue())

    def test_inventory_multiple_implementations_distinct_owners_and_mocks(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            alpha = mkcrate(
                root,
                "erpx-alpha-product-ui",
                "products/alpha/ui",
                {
                    "src/port.rs": trait_src("AlphaPort"),
                    "src/prod.rs": impl_src("AlphaPort", "HttpAlpha") + impl_src("AlphaPort", "BridgeAlpha"),
                    "src/stub.rs": mock_src("AlphaPort", "FakeAlpha"),
                    "tests/fake.rs": impl_src("AlphaPort", "ExternalFake"),
                },
            )
            beta = mkcrate(
                root,
                "erpx-beta-product-ui",
                "products/beta/ui",
                {
                    "src/port.rs": trait_src("AlphaPort") + impl_src("AlphaPort", "HttpAlpha"),
                },
            )
            comp = mkcrate(
                root,
                "erpx-platform-composition",
                "platform/composition",
                {"src/lib.rs": impl_src("AlphaPort", "PlatformAlpha", "erpx_alpha_product_ui")},
            )
            meta = mkmeta(root, [alpha, beta, comp])
            inv = GUARD.inventory(meta)
            self.assertEqual(inv["gaps"], [])
            self.assertEqual(inv["violations"], [])
            self.assertEqual(inv["duplicates"], {"trait_definitions": [], "production_adapters": []})
            self.assertEqual([p["product"] for p in inv["products"]], ["alpha", "beta"])
            self.assertEqual(len(inv["ports"]), 1)
            port = inv["ports"][0]
            self.assertEqual(port["trait"], "AlphaPort")
            self.assertEqual(port["products"], ["alpha", "beta"])
            self.assertEqual(
                {d["crate"] for d in port["definitions"]},
                {"products/alpha/ui", "products/beta/ui"},
            )
            self.assertEqual(
                {(a["package"], a["type"]) for a in port["production_adapters"]},
                {
                    ("erpx-alpha-product-ui", "HttpAlpha"),
                    ("erpx-alpha-product-ui", "BridgeAlpha"),
                    ("erpx-beta-product-ui", "HttpAlpha"),
                    ("erpx-platform-composition", "PlatformAlpha"),
                },
            )
            self.assertGreater(len(port["production_adapters"]), 1)
            self.assertGreater(len({d["crate"] for d in port["definitions"]}), 1)
            self.assertEqual(
                {a["type"] for a in port["test_doubles"]},
                {"FakeAlpha", "ExternalFake"},
            )
            self.assertEqual(inv["summary"]["production_adapters"], len(port["production_adapters"]))
            self.assertEqual(inv["summary"]["test_doubles"], len(port["test_doubles"]))
            code, parsed, err = run_inv(root, meta)
            self.assertEqual(code, 0, err)
            self.assertEqual(parsed, inv)

    def test_inventory_missing_adapter_is_gap_not_satisfied_by_mocks(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            gamma = mkcrate(
                root,
                "erpx-gamma-product-ui",
                "products/gamma/ui",
                {
                    "src/port.rs": trait_src("GammaPort"),
                    "src/stub.rs": mock_src("GammaPort", "FakeGamma"),
                    "tests/fake.rs": impl_src("GammaPort", "ExternalGamma"),
                },
            )
            meta = mkmeta(root, [gamma])
            inv = GUARD.inventory(meta)
            self.assertEqual(
                inv["gaps"],
                [{"kind": "port_trait_without_production_adapter", "trait": "GammaPort", "products": ["gamma"]}],
            )
            port = inv["ports"][0]
            self.assertEqual(port["production_adapters"], [])
            self.assertEqual({a["type"] for a in port["test_doubles"]}, {"FakeGamma", "ExternalGamma"})
            code, parsed, err = run_inv(root, meta)
            self.assertEqual(code, 1)
            self.assertEqual(parsed["gaps"], inv["gaps"])
            self.assertIn("inventory failed", err)
            self.assertIn("1 gap(s)", err)

    def test_inventory_same_owner_duplicates_are_gated(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            delta = mkcrate(
                root,
                "erpx-delta-product-ui",
                "products/delta/ui",
                {
                    "src/port.rs": trait_src("DeltaPort") + impl_src("DeltaPort", "SameDelta"),
                    "src/other.rs": trait_src("DeltaPort") + impl_src("DeltaPort", "SameDelta"),
                },
            )
            meta = mkmeta(root, [delta])
            inv = GUARD.inventory(meta)
            self.assertEqual(inv["gaps"], [])
            traits = inv["duplicates"]["trait_definitions"]
            self.assertEqual(len(traits), 1)
            self.assertEqual(traits[0]["trait"], "DeltaPort")
            self.assertEqual(traits[0]["crate"], "products/delta/ui")
            self.assertEqual(len(traits[0]["definitions"]), 2)
            adapters = inv["duplicates"]["production_adapters"]
            self.assertEqual(len(adapters), 1)
            self.assertEqual(adapters[0]["trait"], "DeltaPort")
            self.assertEqual(adapters[0]["crate"], "products/delta/ui")
            self.assertEqual(adapters[0]["type"], "SameDelta")
            self.assertEqual(len(adapters[0]["adapters"]), 2)
            code, parsed, err = run_inv(root, meta)
            self.assertEqual(code, 1)
            self.assertEqual(parsed["duplicates"], inv["duplicates"])
            self.assertIn("1 duplicate trait definition(s)", err)
            self.assertIn("1 duplicate production adapter(s)", err)

    def test_inventory_cross_product_violation_is_gated(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            beta = mkcrate(
                root,
                "erpx-beta-product-ui",
                "products/beta/ui",
                {"src/port.rs": trait_src("BetaPort") + impl_src("BetaPort", "HttpBeta")},
            )
            alpha = mkcrate(
                root,
                "erpx-alpha-product-ui",
                "products/alpha/ui",
                {"src/port.rs": trait_src("AlphaPort") + impl_src("AlphaPort", "HttpAlpha")},
            )
            alpha["dependencies"] = [dep("erpx-beta-product-ui", str(root / "products/beta/ui"))]
            meta = mkmeta(root, [alpha, beta])
            inv = GUARD.inventory(meta)
            self.assertEqual(inv["gaps"], [])
            self.assertEqual(len(inv["violations"]), 1)
            self.assertEqual(inv["violations"][0]["src"], "products/alpha/ui/Cargo.toml")
            self.assertEqual(inv["violations"][0]["dst"], "products/beta/ui/Cargo.toml")
            code, parsed, err = run_inv(root, meta)
            self.assertEqual(code, 1)
            self.assertIn("1 violation(s)", err)

    def test_structural_invalid_metadata_is_rejected(self):
        def bad(fn):
            meta = copy.deepcopy(base())
            fn(meta)
            return meta

        cases = [
            ("notdict", []),
            ("noroot", bad(lambda m: m.pop("workspace_root"))),
            ("badroot", bad(lambda m: m.update(workspace_root=123))),
            ("nopkgs", bad(lambda m: m.pop("packages"))),
            ("emptypkgs", bad(lambda m: m.update(packages=[]))),
            ("pkgsnotlist", bad(lambda m: m.update(packages={}))),
            ("pkgnotdict", bad(lambda m: m.update(packages=["x"]))),
            ("noname", bad(lambda m: m["packages"][0].pop("name"))),
            ("noid", bad(lambda m: m["packages"][0].pop("id"))),
            ("nomanifest", bad(lambda m: m["packages"][0].pop("manifest_path"))),
            ("emptyname", bad(lambda m: m["packages"][0].update(name=""))),
            ("dupid", bad(lambda m: m["packages"].append(copy.deepcopy(m["packages"][0])))),
            (
                "dupmembername",
                bad(
                    lambda m: (
                        m["packages"].append(pkg("erpx-alpha-product-ui", "products/alpha/other")),
                        m["workspace_members"].append(m["packages"][-1]["id"]),
                    )
                ),
            ),
            (
                "dupdir",
                bad(
                    lambda m: (
                        m["packages"].append(pkg("erpx-copy", "products/alpha/ui")),
                        m["workspace_members"].append(m["packages"][-1]["id"]),
                    )
                ),
            ),
            ("dangling", bad(lambda m: m["workspace_members"].append("path+file:///ws/nope#erpx@nope"))),
            ("dupmember", bad(lambda m: m["workspace_members"].append(m["workspace_members"][0]))),
            ("membersnotlist", bad(lambda m: m.update(workspace_members="x"))),
            ("depsnotlist", bad(lambda m: m["packages"][0].update(dependencies="x"))),
            ("depnotdict", bad(lambda m: m["packages"][0].update(dependencies=["x"]))),
            ("deponame", bad(lambda m: m["packages"][0].update(dependencies=[{"path": BETA}]))),
            ("deppathint", bad(lambda m: m["packages"][0].update(dependencies=[dep("x", path=123)]))),
        ]
        for label, meta in cases:
            with self.subTest(label=label):
                with self.assertRaises(ValueError):
                    GUARD.scan(meta)
                with self.assertRaises(ValueError):
                    GUARD.inventory(meta)
        self.assertIsNone(GUARD.check(base()))
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "meta.json"
            path.write_text("[]", encoding="utf-8")
            for extra in ([], ["--inventory"]):
                out, err = io.StringIO(), io.StringIO()
                with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
                    code = GUARD.main([WS, "--metadata", str(path), *extra])
                self.assertEqual(code, 2)
                self.assertIn("metadata must be an object", err.getvalue())

    def test_duplicate_workspace_binary_explicit_and_inferred_are_rejected(self):
        cases = [
            (
                "explicit",
                "erpx-edge",
                meta(
                    [
                        pkg("erpx-alpha-product-ui", "products/alpha/ui", targets=[tgt("erpx-edge", "bin")]),
                        pkg("erpx-beta-product-ui", "products/beta/ui-dioxus", targets=[tgt("erpx-edge", "bin")]),
                    ]
                ),
                ["erpx-alpha-product-ui", "erpx-beta-product-ui"],
            ),
            (
                "inferred",
                "erpx-finance",
                meta(
                    [
                        pkg("erpx-finance", "products/finance/ui", targets=[tgt("erpx-finance", "bin")]),
                        pkg("erpx-finance-server", "modules/finance/server", targets=[tgt("erpx-finance", "bin")]),
                    ]
                ),
                ["erpx-finance", "erpx-finance-server"],
            ),
        ]
        for label, bname, payload, names in cases:
            with self.subTest(label=label):
                for fn in (GUARD.check, GUARD.scan, GUARD.inventory):
                    with self.assertRaises(ValueError) as ctx:
                        fn(payload)
                    msg = str(ctx.exception)
                    self.assertIn(f"duplicate workspace binary name {bname}", msg)
                    for name in names:
                        self.assertIn(name, msg)

    def test_binary_name_shared_with_test_or_lib_is_allowed(self):
        payload = meta(
            [
                pkg("erpx-alpha-product-ui", "products/alpha/ui", targets=[tgt("erpx-edge", "bin")]),
                pkg("erpx-beta-product-ui", "products/beta/ui-dioxus", targets=[tgt("erpx-edge", "lib")]),
                pkg("erpx-client", "platform/client", targets=[tgt("erpx-edge", "test")]),
            ]
        )
        self.assertIsNone(GUARD.check(payload))
        self.assertEqual(GUARD.hits(payload), [])

    def test_nonmember_package_binary_collision_is_allowed(self):
        payload = meta(
            [
                pkg("erpx-alpha-product-ui", "products/alpha/ui", targets=[tgt("erpx-edge", "bin")]),
                pkg("erpx-outsider", "outside/erpx-outsider", targets=[tgt("erpx-edge", "bin")]),
            ]
        )
        payload["workspace_members"] = payload["workspace_members"][:1]
        self.assertIsNone(GUARD.check(payload))
        self.assertEqual(GUARD.hits(payload), [])

    def test_real_workspace_inventory(self):
        meta = GUARD.load(ROOT)
        inv = GUARD.inventory(meta)
        self.assertEqual(inv["violations"], [])
        self.assertEqual(inv["gaps"], [])
        self.assertEqual(inv["duplicates"]["trait_definitions"], [])
        self.assertEqual(inv["duplicates"]["production_adapters"], [])
        ports = inv["ports"]
        self.assertTrue(ports)
        self.assertEqual([p["trait"] for p in ports], sorted(p["trait"] for p in ports))
        self.assertEqual([p["product"] for p in inv["products"]], sorted(p["product"] for p in inv["products"]))
        for port in ports:
            self.assertTrue(port["definitions"])
            self.assertTrue(port["production_adapters"])
            prod = {(a["type"], a["file"], a["line"]) for a in port["production_adapters"]}
            doubles = {(a["type"], a["file"], a["line"]) for a in port["test_doubles"]}
            self.assertFalse(prod & doubles)
        summary = inv["summary"]
        self.assertEqual(summary["workspace_packages"], len(GUARD.members(meta)))
        self.assertEqual(summary["products"], len(inv["products"]))
        self.assertEqual(summary["ports"], len(ports))
        self.assertEqual(summary["production_adapters"], sum(len(p["production_adapters"]) for p in ports))
        self.assertEqual(summary["test_doubles"], sum(len(p["test_doubles"]) for p in ports))
        self.assertEqual(summary["gaps"], len(inv["gaps"]))
        self.assertEqual(summary["violations"], len(inv["violations"]))
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "meta.json"
            path.write_text(json.dumps(meta), encoding="utf-8")
            out, err = io.StringIO(), io.StringIO()
            with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
                code = GUARD.main([str(ROOT), "--metadata", str(path), "--inventory"])
            self.assertEqual(code, 0, err.getvalue())
            self.assertEqual(json.loads(out.getvalue()), inv)


if __name__ == "__main__":
    unittest.main()
