"""Fail closed on incomplete batches, unchecked timings or unmatched pairs."""
from collections import Counter
from itertools import product
import json

from summary import data, rows

manifest = json.loads((data / "inputs.json").read_text())
manifest["growth"] = json.loads((data / "growth.json").read_text())
workers = (1, 4, 10, 16, 20)
layouts = "DJ"
checks = set()
guarded = set()


def check_key(r):
    return (r["exe"], r["case"], r["w"], r["mode"])


def check_timings(batch, expected_rows, rounds):
    records = list(rows(batch))
    assert len(records) == expected_rows, batch
    counts = Counter()
    for r in records:
        key = check_key(r)
        if r.get("exact"):
            assert r["i"] == -1 and r["limit"] == 0
            checks.add(key)
            if batch in ("guards", "screen"):
                guarded.add(key)
            continue
        assert 0 <= r["i"] < rounds, key
        assert r["bytes"] == manifest[r["case"]][0]
        assert r["VmHWM"] > 0 and r["faults"] > 0 and r["incl_ns"] >= r["ns"] > 0
        assert r["cpu_ns"] > 0
        if r["mode"] != "stream":
            assert r["capacity"] >= r["bytes"]
        if r["mode"] in ("aa1", "aa2"):
            assert (*key[:3], "cold") in checks
        else:
            assert key in checks, key
        counts[key, r["i"]] += 1
    assert set(counts.values()) == {1}
    for key, i in counts:
        n = 4 if batch == "price" and key[1] != "wd256" else rounds
        assert i < n
        assert all((key, j) in counts for j in range(n))
    print(batch, len(records), "records,", len(counts), "timed calls")


for name, n, k in [("price", 128, 6), ("screen", 272, 16), ("guards", 732, 2),
                   ("contract", 56, 6), ("control", 400, 12), ("ownership", 104, 12)]:
    check_timings(name, n, k)
assert guarded == {(tag + layout, case, w, "cold")
                   for tag, layout, case, w in product(("stock", "overlap"), layouts, manifest, workers)}

for batch, expected in [("memory", 380), ("confirm", 200)]:
    records = list(rows(batch))
    assert len(records) == expected
    pairs = Counter()
    for r in records:
        assert r["limit"] > 0 and (r.get("exact") or (r["rc"] and "error" in r))
        key = (r["case"], r["w"], r["limit"], r["exe"][-1], r["i"])
        pairs[key, r["exe"][:-1]] += 1
    assert all(pairs[key, "stock"] == pairs[key, "overlap"] == 1 for key, _ in pairs)
    print(batch, len(records)//2, "matched pairs")

errors = list(rows("errors"))
assert len({(r["case"], r["layout"], r["w"]) for r in errors}) == len(errors) == 120
assert all(r["stock"] == r["overlap"] and r["stock"].startswith("ERROR Invalid(") for r in errors)
assert len((data / "pages.txt").read_text().splitlines()) == 48
print(len(guarded), "byte checks across the public fresh API matrix,", len(errors), "error pairs")
