import contextlib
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


def pkg(name, rel, deps=()):
    return {
        "id": f"path+file://{WS}/{rel}#erpx@{name}",
        "name": name,
        "manifest_path": f"{WS}/{rel}/Cargo.toml",
        "dependencies": list(deps),
    }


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

    def test_real_workspace_inventory(self):
        found, count, prod = GUARD.scan(GUARD.load(ROOT))
        self.assertGreaterEqual(count, 50)
        self.assertGreater(prod, 0)
        self.assertEqual(found, [])


if __name__ == "__main__":
    unittest.main()
