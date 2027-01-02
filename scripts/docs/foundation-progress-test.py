from importlib.util import module_from_spec, spec_from_file_location
from pathlib import Path

path = Path(__file__).resolve().with_name("foundation-progress.py")
spec = spec_from_file_location("fp", path)
m = module_from_spec(spec)
spec.loader.exec_module(m)

HIST = {
    "M00": (5, 6),
    "P00": (4, 4),
    "P01": (6, 6),
    "P02": (8, 8),
    "P03": (1, 5),
    "P04": (1, 4),
    "P05": (18, 90),
    "P05-EXIT-NEXT": (0, 5),
    "P06": (0, 5),
    "P07": (0, 4),
    "P08": (0, 4),
}


def tasks(spec_counts):
    out = []
    for g, (done, total) in spec_counts.items():
        if g == "P05-EXIT-NEXT":
            pre = "P05-EXIT-NEXT-T"
        elif g == "P05":
            pre = "P05-P"
        else:
            pre = f"{g}-T"
        for i in range(1, total + 1):
            if i <= done:
                status = "done"
            elif g == "M00":
                status = "waived"
            else:
                status = "planned"
            out.append({"id": f"{pre}{i}", "status": status})
    return out


hist = tasks(HIST)
counts = m.tally(hist)
r = m.calc(counts)
assert sum(m.WEIGHTS.values()) == 100
assert counts["P05"]["total"] == 90
assert counts["P05-EXIT-NEXT"]["total"] == 5
assert r["groups"]["M00"]["waived"] == 1
assert r["groups"]["M00"]["remaining"] == 1
assert r["overall"] == {"numerator": 26.6667, "denominator": 100, "pct": 26.67}
assert r["normalized"] == {"numerator": 20.5, "denominator": 93, "pct": 22.04}
assert r["raw"] == {"numerator": 34, "denominator": 131, "pct": 25.95}

empty = m.calc(m.tally([]))
assert empty["overall"]["denominator"] == 0
assert empty["overall"]["pct"] is None
assert empty["normalized"]["pct"] is None
assert empty["raw"]["pct"] is None
assert empty["groups"]["P03"]["pct"] is None
assert m.pct(None) == "UNKNOWN"

review = m.calc(m.tally([{"id": "P01-T1", "status": "review"}]))
assert review["groups"]["P01"]["done"] == 0
assert review["overall"]["denominator"] == 3
assert review["overall"]["pct"] == 0.0

print(
    f"PASS hist-009e6d813656 raw {r['raw']['numerator']}/{r['raw']['denominator']} "
    f"{r['raw']['pct']:.2f}% normalized {r['normalized']['numerator']}/{r['normalized']['denominator']} "
    f"{r['normalized']['pct']:.2f}% overall {r['overall']['numerator']}/{r['overall']['denominator']} "
    f"{r['overall']['pct']:.2f}% unknown-ok"
)
