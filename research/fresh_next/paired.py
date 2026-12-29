"""Fresh-process paired resource screen. No consumer in either measured call."""

from collections import defaultdict
import gzip
import json
from pathlib import Path
import random
from statistics import median
import subprocess
import sys
import tempfile

from screen import cases, plan, root, sha


def check(ok, why):
    """Reject any missing row or change in experimental conditions."""
    if not ok:
        raise ValueError(why)


def pair(dest, candidates, repetitions=10):
    """Screen two executables with parity first and reversed order on adjacent pairs."""
    dest.mkdir()
    names = list(candidates)
    check(len(names) == 2 and repetitions % 2 == 0, "pair balance")
    pins = {k: sha(p.read_bytes()) for k, p in candidates.items()}
    check(len(set(pins.values())) == 2, "identical executables")
    rng = random.Random(3711020)
    grid = [
        (k, a)
        for k, arms in cases(["next"]).items()
        for a in arms
        if int(a.split(":")[1]) >= 10 and k in ("wd-64", "wd-256", "binary", "heldout-docs")
    ]
    meta = dict(binaries=pins, repetitions=repetitions, grid=grid, seed=3711020)
    (dest / "meta.json").write_text(json.dumps(meta, indent=2) + "\n")
    with tempfile.TemporaryDirectory() as tmp, (dest / "raw.jsonl").open("x") as out:
        refs = {}
        for k, _ in grid:
            if k in refs:
                continue
            c = plan["corpora"][k]
            data = (root / c["file"]).read_bytes()
            raw = gzip.decompress(data)
            check(
                sha(data) == c["gz_sha256"]
                and sha(raw) == c["raw_sha256"]
                and len(raw) == c["raw_bytes"],
                "corpus drift",
            )
            refs[k] = Path(tmp) / k
            refs[k].write_bytes(raw)
            del data, raw
        for rep in range(-1, repetitions):
            jobs = grid[:]
            rng.shuffle(jobs)
            if rep % 2 == 0:
                reverse = {key: rng.choice((False, True)) for key in jobs}
            for k, a in jobs:
                c = plan["corpora"][k]
                flip = rep >= 0 and reverse[k, a] != bool(rep % 2)
                for j, name in enumerate(names[::-1] if flip else names):
                    q = subprocess.run(
                        [
                            candidates[name],
                            root / c["file"],
                            a,
                            refs[k] if rep < 0 else "-",
                            str(c["raw_bytes"]),
                        ],
                        text=True,
                        capture_output=True,
                        check=True,
                        timeout=90,
                    )
                    r = json.loads(q.stdout)
                    check(
                        not q.stderr
                        and r["arm"] == a
                        and r["parity"] == (rep < 0)
                        and r["n"] == c["raw_bytes"],
                        "process",
                    )
                    check(
                        r["members"] == 1
                        and r["path"] == "single_scope_pay_once"
                        and r["chunks"] >= 2
                        and r["spills"] == 0,
                        "route",
                    )
                    print(
                        json.dumps(dict(corpus=k, name=name, position=j, rep=rep, **r)),
                        file=out,
                        flush=True,
                    )
            print(rep, flush=True)
    check(pins == {k: sha(p.read_bytes()) for k, p in candidates.items()}, "executable drift")


def report(dest):
    """Summarize each build separately after verifying balance."""
    meta = json.loads((dest / "meta.json").read_text())
    groups = defaultdict(list)
    for line in (dest / "raw.jsonl").read_text().splitlines():
        r = json.loads(line)
        groups[r["corpus"], r["arm"], r["name"]].append(r)
    check(len(groups) == 2 * len(meta["grid"]), "panel count")
    print("file arm build excess_faults peak_KiB cpu_ms API_ms drop_ms slots reserved token_bytes")
    for k, a in meta["grid"]:
        for name in meta["binaries"]:
            all_rows = groups[k, a, name]
            check([r["rep"] for r in all_rows] == list(range(-1, meta["repetitions"])), "sequence")
            check(
                [r["parity"] for r in all_rows] == [True] + [False] * meta["repetitions"], "parity"
            )
            rows = all_rows[1:]
            check(sum(r["position"] for r in rows) * 2 == len(rows), "unbalanced pair")

            def med(key):
                return median(r[key] for r in rows)

            print(
                k,
                a,
                name,
                med("life_fault") - (med("n") + 4095) // 4096,
                med("peak_kib"),
                round(med("life_us_cpu") / 1000, 2),
                round(med("api_ns") / 1e6, 2),
                round(med("drop_ns") / 1e6, 2),
                med("slots"),
                med("reserved"),
                med("payload"),
            )


if __name__ == "__main__":
    dest = Path(sys.argv[1])
    if len(sys.argv) > 2:
        pair(dest, {k: Path(v) for k, v in (s.split("=", 1) for s in sys.argv[2:])})
    report(dest)
