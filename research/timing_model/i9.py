#!/usr/bin/env python3
"""The i9's timing run: prices, its own frozen forecast, the held-out times and the score, then counters.

    i9.py WORK [--dry | --rehearse]

`just bench-i9-timing` calls it. The forecast is written, and its digest logged, before a held-out
file is timed. `--dry` fetches, builds and checks every output, and times nothing that it keeps.
`--rehearse` goes through every step on any machine, one round each and no hardware events: not evidence.
"""

import argparse
import hashlib
import importlib.util
import json
import os
import random
import shutil
import statistics
import subprocess
import sys
import tempfile
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
RECIPE = "bench-i9-timing"
sys.path.insert(0, str(HERE))
import account  # noqa: E402
import counters  # noqa: E402
import exposure  # noqa: E402
import measure  # noqa: E402
import model  # noqa: E402

sys.path.insert(0, str(HERE / "trace"))
from instrument import SHA256  # noqa: E402

VERSION = measure.CRATE  # (a later release needs its digest and patch counts in trace/instrument.py, and roles in files.json)
FROZEN = f"bench/i9-timing-{VERSION}.frozen"  # (until it exists, only --dry and --rehearse run)
CRATE = f"https://static.crates.io/crates/upigz/upigz-{VERSION}.crate"
USED = measure.names(None)

# 0.1.5's own qualification runner has the machine, health and toolchain checks. They are used, not copied
spec = importlib.util.spec_from_file_location("qual", ROOT / "bench/qual_0_1_5/run.py")
qual = importlib.util.module_from_spec(spec)
spec.loader.exec_module(qual)


def sha256(path):
    return qual.digest(path)


def opened(url):
    """A download. Wikimedia refuses Python's own client name."""
    return urllib.request.urlopen(urllib.request.Request(url, headers={"User-Agent": "bench-fetch/1.0"}), timeout=300)


def fetch(name, cache):
    """One input by its pinned digest: from the cache, this checkout's data branch, or upstream."""
    f, dest = measure.FILES[name], cache / f"{name}.gz"
    if dest.exists() and sha256(dest) == f["gzip_sha256"]:
        return dest
    print("fetch", name, flush=True)
    if name in ("wd-256", "silesia"):
        qual.fetch_corpus(name, cache)
    elif f["source"].startswith("bench-data:"):
        qual.output("git", "fetch", "-q", "origin", "bench-data", cwd=ROOT)
        with dest.open("wb") as out:
            subprocess.run(["git", "show", f"FETCH_HEAD:{f['source'].split(':', 1)[1]}"], stdout=out, check=True, cwd=ROOT)
    else:
        with opened(f["source"]) as r, dest.open("wb") as out:
            shutil.copyfileobj(r, out)
    qual.need(sha256(dest) == f["gzip_sha256"], f"{name}: upstream no longer serves the pinned file")
    return dest


def same_twice(work, files, out, rounds):
    """The published programs against copies of themselves: how far apart two equal things come out."""
    twin = work.parent / "bin-copy"
    shutil.copytree(work, twin)
    cells = [(n, c, t) for n in ("wd-256", "r-src") for c in measure.CONTRACTS for t in measure.WORKERS]
    rng, got = random.Random(20270104), {}
    for _ in range(rounds):
        rng.shuffle(cells)
        for k in cells:
            pair = [work, twin]
            rng.shuffle(pair)
            ns = {w: measure.plain(w, files, *k)[0] for w in pair}
            got.setdefault("/".join(map(str, k)), []).append(ns[twin] / ns[work])
    rows = {k: [statistics.median(v), *model.median_interval(v)] for k, v in got.items()}
    off = [k for k, (_, low, high) in rows.items() if not 0.95 <= low <= high <= 1.05]
    out.write_text(json.dumps({"columns": ["copy over original", "low", "high"], "cells": rows, "outside_5_percent": off}, indent=1) + "\n")
    print("SAME TWICE", len(rows) - len(off), "of", len(rows), "within 5%", flush=True)


def gate():
    """Run only at the signalled commit, from a clean checkout, with every frozen file as reviewed."""
    head = qual.output("git", "rev-parse", "HEAD", cwd=ROOT)
    tag = f"refs/tags/ready/{RECIPE}"
    refs = qual.output("git", "ls-remote", "--tags", "origin", tag, tag + "^{}", f"refs/tags/hold/{RECIPE}", cwd=ROOT)
    tags = {ref: sha for sha, ref in map(str.split, refs.splitlines())}
    qual.need(tags.get(tag + "^{}", tags.get(tag)) == head and not any("/hold/" in k for k in tags), "no ready signal, or held")
    qual.need(not qual.output("git", "status", "--porcelain", "--untracked-files=all", cwd=ROOT), "dirty checkout")
    subprocess.run(["sha256sum", "-c", "--quiet", FROZEN], check=True, cwd=ROOT)


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("out", type=Path)
    ap.add_argument("--dry", action="store_true")
    ap.add_argument("--rehearse", action="store_true")
    a = ap.parse_args()
    out = a.out.resolve()
    head = qual.output("git", "rev-parse", "HEAD", cwd=ROOT)
    (out / "commits.txt").write_text(f"head {head}\n")
    free = a.dry or a.rehearse
    m = qual.machine(out, free)
    first = None
    if not free:
        qual.check_machine(m)
        perf = {k: Path(f"/proc/sys/kernel/{k}").read_text().strip() for k in ("perf_event_paranoid", "nmi_watchdog")}
        (out / "perf.txt").write_text(json.dumps(perf) + "\n")
        qual.need(int(perf["perf_event_paranoid"]) <= 2, f"this user may not count hardware events: {perf}")
        gate()
        first = qual.health()
        qual.check_health([first], preflight=True)

    def healthy(when):
        if first:
            h = qual.health()
            with (out / "health.jsonl").open("a") as f:
                print(json.dumps({"when": when, **h}), file=f)
            qual.need(0 < h["temp_mc"] < 90000 and h["throttles"] == first["throttles"] and h["governors"] == first["governors"],
                      f"{when}: too hot, throttled, or another governor")

    cache = Path(os.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache") / "upigz/timing"
    files, work = cache / "files", out / "bin"
    files.mkdir(parents=True, exist_ok=True)
    work.mkdir()
    for n in USED:
        fetch(n, files)
    crate = cache / f"upigz-{VERSION}.crate"
    if not crate.exists() or sha256(crate) != SHA256[VERSION]:
        with opened(CRATE) as r:
            crate.write_bytes(r.read())
    (out / "inputs.txt").write_text(f"{sha256(crate)}  upigz-{VERSION}.crate\n" + "".join(
        f"{measure.FILES[n]['gzip_sha256']}  {n}.gz\n" for n in USED))
    os.environ["RUSTUP_TOOLCHAIN"] = qual.MACHINE["rust"]
    measure.build(work, crate, counters=True)
    if not m["virtual"]:
        qual.need(counters.siblings(), "processors n and n+10 don't share a core")
        counters.check(work, files)
    for role in ("price", "heldout"):
        measure.verify(work, files, role)
    if a.dry:
        print("DRY: inputs, builds and every output checked. Nothing timed")
        return

    ev = out / "evidence"
    ev.mkdir()
    (ev / "machine.json").write_text(json.dumps({"host": f"{m['host']}: {m['cpu']}", "cpus": m["logical"], "model": m["cpu"],
                                                 "threads_per_core": 2, "kernel": m["kernel"]}) + "\n")
    healthy("before prices")
    measure.probe(work, files, ev / "work.json.gz", None, 0)
    measure.probe(work, files, ev / "probe.json.gz", "price", 3)
    measure.trace(work, files, ev / "trace.json.xz", 1 if a.rehearse else 3, None)
    healthy("after timelines")
    measure.time(work, files, ev / "time-price.json", "price", 1 if a.rehearse else 5, None)
    healthy("after prices")
    same_twice(work, files, out / "same-twice.json", 1 if a.rehearse else 9)
    healthy("after the same build twice")
    model.forecast_command(ev, out / "forecast.json")
    exposure.forecast(ev, out / "exposure-forecast.json", (4, 10, 20), raw=True)
    frozen = "in-run sha256:" + hashlib.sha256((out / "forecast.json").read_bytes()).hexdigest()
    print("FORECAST FROZEN", frozen, flush=True)
    added = sha256(out / "exposure-forecast.json")
    print("ADDED-WORK FORECAST FROZEN in-run sha256:" + added, flush=True)
    measure.time(work, files, out / "time-heldout.json", "heldout", 1 if a.rehearse else 9, None, frozen=frozen)
    healthy("after held-out files")
    qual.need(frozen.endswith(sha256(out / "forecast.json")), "the forecast changed")
    model.score_command(out / "forecast.json", out / "time-heldout.json", out / "score.json")
    exposure.run(work, files, out / "exposure-forecast.json", out / "exposure-runs.json", 1 if a.rehearse else exposure.ROUNDS)
    qual.need(added == sha256(out / "exposure-forecast.json"), "the forecast of added work changed")
    exposure.score(out / "exposure-forecast.json", out / "exposure-runs.json", out / "exposure.json")
    healthy("after added work")
    subprocess.run([sys.executable, HERE / "counters.py", work, files, out / "counters.json.xz", *(["--soft", "--rounds", "1"] if a.rehearse else [])], check=True)
    healthy("after counters")
    (out / "account.json").write_text(json.dumps(account.account(ev), separators=(",", ":")) + "\n")
    verdict = json.loads((out / "score.json").read_text())["verdict"]
    (out / "report.json").write_text(json.dumps({"verdict": "SCORED: stage model " + ("better" if verdict["better"] else "not better"),
                                                 **verdict}) + "\n")
    subprocess.run([sys.executable, HERE / "causes.py", out / "counters.json.xz", out / "account.json", out / "causes.json"], check=True)


if __name__ == "__main__":
    main()
