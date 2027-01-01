"""Price earlier alternatives on matched public-call resource levels, without predicting i9 time."""

import argparse
import gzip
import json
from pathlib import Path
from statistics import median

from screen import CORPORA, need

DATA = Path(__file__).resolve().parent / "data"


def read(name):
    """Read a committed on-branch counter result."""
    return json.loads((DATA / (name + ".json")).read_text())


def compare(trial):
    """Show the service debit which each mechanism would have to recover."""
    run = read("c8-prologue")
    mix = read("c8-mix")
    exp = read("exposure")
    with gzip.open(DATA / (trial + "-grid.jsonl.gz"), "rt") as f:
        h = json.loads(next(f))
        rows = [
            (k, x[1])
            for tag, k, _, who, x in (
                r for r in map(json.loads, f) if isinstance(r, list) and r[0] == "sample"
            )
            if who == "c8"
        ]
    need(h["ids"]["c8"] == run["ids"] == mix["ids"], "pins")
    print(trial, *run["ids"])
    for name in CORPORA:
        q = run[name]
        b = mix[name]
        need(
            q["prefix_cmds"] - q["prefix_only"] == exp[name]["joint"][2]
            and q["from_window"] == exp[name]["joint"][3],
            "coverage",
        )
        moved = (q["seed_copy_bytes"] + q["return_copy_bytes"]) / 1e6
        charge = moved / 55
        pref = exp[name]["median_phase_ms"][0]
        eligible = [pref * q[k] / q["prefix_cmds"] for k in ["initial_cmds", "restart_cmds"]]
        print(
            name,
            "prefix ms, contiguous ms, restarted ms, copies MB, charge ms",
            *(round(v, 4) for v in (pref, *eligible, moved, charge)),
        )
        print(
            "   half recovery after 55 GB/s debit (ms)",
            *(round(v / 2 - charge, 4) for v in eligible),
        )
        n = b["refill_39"][0] / 1e6
        old = b["refill_ordinary_39"]
        new = b["refill_ordinary_32"]
        need(old[0] == new[0], "root calls")
        refill = (old[1] - new[1]) / 1e6
        miss = (old[3] - new[3]) / 1e6
        print("   million matches, avoided refills, proxy misses", n, refill, miss)
        price = refill * 0.8 + miss * 4
        print(
            "   threshold ms, with zero/two/four eliminated instructions at 0.35 ns per four",
            *(round(price + n * k * 0.35, 4) for k in [0, 0.5, 1.0]),
        )
        for contract, t in [("stream", 4), ("stream", 16), ("fresh", 4), ("fresh", 20)]:
            actual = [cpu / 1e6 for key, cpu in rows if key[:3] == [name, contract, t]]
            need(len(actual) == h["pairs"] * 4, "resource coverage")
            cost = median(actual)
            print(
                "  ",
                contract,
                t,
                "CPU ms, 5% target ms, net ns per match after threshold, optimistic CPU fraction",
                round(cost, 3),
                round(cost * 0.05, 3),
                round((cost * 0.05 - price) / n, 3),
                round((price + n * 0.35) / cost, 4),
            )


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("trial")
    compare(p.parse_args().trial)
