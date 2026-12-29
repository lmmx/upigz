"""Replay structural results. No use of interrupted physical samples."""

from collections import Counter, defaultdict
from pathlib import Path
from statistics import median
import json
from screen import cases

d = Path("data/final")
meta = json.loads((d / "meta.json").read_text())
assert meta["grid"] == cases(["next", "po", "control"])
rows = defaultdict(list)
for line in (d / "raw.jsonl").read_text().splitlines():
    r = json.loads(line)
    if r["arm"].split(":")[0] in ("pages", "fill", "alloc"):
        continue
    rows[r["corpus"], r["arm"]].append(r)
assert set(rows) == {(k, a) for k, v in meta["grid"].items() for a in v}
for (k, a), v in rows.items():
    assert [r["rep"] for r in v] == list(range(-1, meta["reps"]))
    assert [r["parity"] for r in v] == [True] + [False] * meta["reps"]
    if a.startswith("next:"):
        assert all(r["spills"] == 0 and r["chunks"] >= 2 for r in v)
for f in (d / "cuts").glob("*.json"):
    x = json.loads(f.read_text())
    assert x["exact"] and x["cmd_bytes"] % 4 == 0
    if x["arm"] == "next":
        y = json.loads((f.parent / f.name.replace("-next-", "-po-")).read_text())
        for m in ["bytes", "chunks", "literals", "cmd_bytes", "compressed", "binary"]:
            assert x[m] == y[m]
assert len(list((d / "cuts").glob("*.json"))) == 48
print("file arm Ir/B Dw/B Bcm/B faults excess peak_KiB CPU_ms API_ms drop_ms")
for f in sorted((d / "whole").glob("*.json")):
    x = json.loads(f.read_text())
    assert x["binary"] == meta["binary"] and x["exact"]["parity"]
    a = x["observed"]["arm"]
    k = f.name.removesuffix("-" + a.replace(":", "-") + ".json")
    calls = rows[k, a][1:]
    n = calls[0]["n"]
    med = lambda key: median(r[key] for r in calls)
    flag = "*" if a.startswith("po:") and x["observed"]["front"] != calls[0]["front"] else ""
    print(
        k,
        a + flag,
        *[round(x[m] / n, 4) for m in ("Ir", "Dw", "Bcm")],
        med("life_fault"),
        med("life_fault") - (n + 4095) // 4096,
        med("peak_kib"),
        round(med("life_us_cpu") / 1000, 2),
        round(med("api_ns") / 1e6, 2),
        round(med("drop_ns") / 1e6, 2),
    )
assert len(list((d / "whole").glob("*.json"))) == 23
