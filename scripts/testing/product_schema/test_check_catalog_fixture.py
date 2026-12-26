import importlib.util
import json
import unittest
from pathlib import Path

CHECK = Path(__file__).resolve().parent / "check_catalog_fixture.py"


def trow(name):
    return {"kind": "table", "source": name, "target": name, "name": name}


def frow(src, dst, name):
    return {"kind": "fk", "source": src, "target": dst, "name": name}


def vrow(src, dst):
    return {"kind": "view", "source": src, "target": dst, "name": src}


ROWS = [
    frow("erpx_probe_child", "erpx_probe_parent", "erpx_probe_child_parent_fk"),
    frow("erpx_probe_external", "erpx_probe_child", "erpx_probe_external_child_fk"),
    trow("erpx_probe_child"),
    trow("erpx_probe_external"),
    trow("erpx_probe_parent"),
    vrow("erpx_probe_matview", "erpx_probe_view"),
    vrow("erpx_probe_view", "erpx_probe_child"),
]


spec = importlib.util.spec_from_file_location("check_catalog_fixture", CHECK)
check_catalog_fixture = importlib.util.module_from_spec(spec)
spec.loader.exec_module(check_catalog_fixture)
verify = check_catalog_fixture.verify


class CheckCatalogFixtureTest(unittest.TestCase):
    def enc(self, rows):
        return "".join(json.dumps(r) + "\n" for r in rows).encode("utf-8")

    def test_valid_seven_any_order(self):
        self.assertTrue(verify(self.enc(ROWS)))
        self.assertTrue(verify(self.enc(list(reversed(ROWS)))))
        self.assertTrue(verify(self.enc(ROWS[3:] + ROWS[:3])))

    def test_truncated_reject(self):
        raw = self.enc(ROWS)
        self.assertFalse(verify(b""))
        self.assertFalse(verify(raw[:-8]))
        self.assertFalse(verify(self.enc(ROWS[:6])))
        lines = raw.decode("utf-8").splitlines()
        lines[0] = lines[0][:-6]
        self.assertFalse(verify(("\n".join(lines) + "\n").encode("utf-8")))

    def test_missing_edge_reject(self):
        for i in range(len(ROWS)):
            with self.subTest(missing=ROWS[i]):
                self.assertFalse(verify(self.enc(ROWS[:i] + ROWS[i + 1:])))

    def test_extra_reject(self):
        self.assertFalse(verify(self.enc(ROWS + [trow("erpx_probe_extra")])))
        self.assertFalse(
            verify(
                self.enc(
                    ROWS
                    + [
                        frow(
                            "erpx_probe_external",
                            "erpx_probe_parent",
                            "erpx_probe_external_parent_fk",
                        )
                    ]
                )
            )
        )
        self.assertFalse(verify(self.enc(ROWS + [vrow("erpx_probe_matview", "erpx_probe_child")])))

    def test_duplicate_reject(self):
        self.assertFalse(verify(self.enc(ROWS + [ROWS[0]])))
        self.assertFalse(verify(self.enc(ROWS + [ROWS[-1]])))
        swapped = ROWS[:]
        swapped[-1] = ROWS[0]
        self.assertFalse(verify(self.enc(swapped)))

    def test_malformed_reject(self):
        lines = self.enc(ROWS).decode("utf-8").splitlines()
        cases = [
            "not json",
            lines[0][:-4],
            '["kind", "fk"]',
            "42",
            "",
            "{",
            json.dumps({"kind": "fk", "source": "erpx_probe_child", "target": "erpx_probe_parent"}),
            json.dumps({**frow("erpx_probe_child", "erpx_probe_parent", "erpx_probe_child_parent_fk"), "extra": "x"}),
            json.dumps({"kind": "index", "source": "erpx_probe_child", "target": "erpx_probe_child", "name": "erpx_probe_child"}),
            json.dumps(trow("Erpx_Probe_Parent")),
            json.dumps(trow("public.erpx_probe_parent")),
            json.dumps({"kind": "table", "source": "erpx_probe_parent", "target": "erpx_probe_child", "name": "erpx_probe_parent"}),
            json.dumps({"kind": "view", "source": "erpx_probe_view", "target": "erpx_probe_child", "name": "erpx_probe_other"}),
            json.dumps({"kind": "fk", "source": "erpx_probe_child", "target": "erpx_probe_parent", "name": ""}),
        ]
        for case in cases:
            with self.subTest(case=case):
                ls = lines[:]
                ls[0] = case
                self.assertFalse(verify(("\n".join(ls) + "\n").encode("utf-8")))
        self.assertFalse(verify(self.enc(ROWS).replace(b"erpx_probe_child", b"\xff\xfe_child", 1)))

    def test_duplicate_keys_reject(self):
        lines = self.enc(ROWS).decode("utf-8").splitlines()
        cases = [
            '{"kind": "fk", "kind": "fk", "source": "erpx_probe_child", "target": "erpx_probe_parent", "name": "erpx_probe_child_parent_fk"}',
            '{"kind": "fk", "source": "erpx_probe_wrong", "source": "erpx_probe_child", "target": "erpx_probe_parent", "name": "erpx_probe_child_parent_fk"}',
            '{"kind": "fk", "source": "erpx_probe_child", "target": "erpx_probe_parent", "name": "erpx_probe_wrong_fk", "name": "erpx_probe_child_parent_fk"}',
        ]
        for case in cases:
            with self.subTest(case=case):
                ls = lines[:]
                ls[0] = case
                self.assertFalse(verify(("\n".join(ls) + "\n").encode("utf-8")))


if __name__ == "__main__":
    unittest.main()
