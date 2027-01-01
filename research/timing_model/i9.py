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
import shutil
import subprocess
import sys
import tempfile
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
VERSION = "0.1.5"  # (a later release needs its digest and patch counts in trace/instrument.py first)
RECIPE = "bench-i9-timing"
FROZEN = f"bench/i9-timing-{VERSION}.frozen"  # (until it exists, only --dry and --rehearse run)
CRATE = f"https://static.crates.io/crates/upigz/upigz-{VERSION}.crate"
sys.path.insert(0, str(HERE))
import account  # noqa: E402
import measure  # noqa: E402
import model  # noqa: E402

sys.path.insert(0, str(HERE / "trace"))
from instrument import SHA256  # noqa: E402

# Revision 2's roles. Revision 1 missed badly on kafka-jars, so it now sets prices, and
# other jars take its place. The VM rehearsal scored them once, so they are new to the i9 alone
measure.FILES["kafka-jars"]["role"] = "price"
measure.FILES["maven-jars"]["role"] = "heldout"

# 0.1.5's own qualification runner has the machine, health and toolchain checks. They are used, not copied
spec = importlib.util.spec_from_file_location("qual", ROOT / "bench/qual_0_1_5/run.py")
qual = importlib.util.module_from_spec(spec)
spec.loader.exec_module(qual)


def sha256(path):
    return qual.digest(path)


def fetch(name, cache):
    """One input by its pinned digest: from the cache, this checkout's data branch, or upstream."""
    f, dest = measure.FILES[name], cache / f"{name}.gz"
    if dest.exists() and sha256(dest) == f["gzip_sha256"]:
        return dest
    if name in ("wd-256", "silesia"):
        qual.fetch_corpus(name, cache)
    elif f["source"].startswith("bench-data:"):
        qual.output("git", "fetch", "-q", "origin", "bench-data", cwd=ROOT)
        with dest.open("wb") as out:
            subprocess.run(["git", "show", f"FETCH_HEAD:{f['source'].split(':', 1)[1]}"], stdout=out, check=True, cwd=ROOT)
    else:
        with urllib.request.urlopen(f["source"], timeout=300) as r, dest.open("wb") as out:
            shutil.copyfileobj(r, out)
    qual.need(sha256(dest) == f["gzip_sha256"], f"{name}: upstream no longer serves the pinned file")
    return dest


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
    for n in measure.FILES:
        fetch(n, files)
    crate = cache / f"upigz-{VERSION}.crate"
    if not crate.exists() or sha256(crate) != SHA256[VERSION]:
        with urllib.request.urlopen(CRATE, timeout=120) as r:
            crate.write_bytes(r.read())
    (out / "inputs.txt").write_text(f"{sha256(crate)}  upigz-{VERSION}.crate\n" + "".join(
        f"{f['gzip_sha256']}  {n}.gz\n" for n, f in measure.FILES.items()))
    os.environ["RUSTUP_TOOLCHAIN"] = qual.MACHINE["rust"]
    measure.build(work, crate, counters=True)
    for role in ("price", "heldout"):
        measure.verify(work, files, role)
    if a.dry:
        import counters
        qual.need(counters.siblings() or m["virtual"], "processors n and n+10 don't share a core")
        print("DRY: inputs, builds and every output checked. Nothing timed")
        return

    ev = out / "evidence"
    ev.mkdir()
    (ev / "machine.json").write_text(json.dumps({"host": f"{m['host']}: {m['cpu']}", "cpus": m["logical"], "model": m["cpu"],
                                                 "threads_per_core": 2, "kernel": m["kernel"]}) + "\n")
    healthy("before prices")
    measure.probe(work, files, ev / "work.json.gz", None, 0)
    measure.probe(work, files, ev / "probe.json.gz", "price", 3)
    measure.trace(work, files, ev / "trace.json.xz", 1 if a.rehearse else 5, None)
    healthy("after timelines")
    measure.time(work, files, ev / "time-price.json", "price", 1 if a.rehearse else 7, None)
    healthy("after prices")
    model.forecast_command(ev, out / "forecast.json")
    frozen = "in-run sha256:" + hashlib.sha256((out / "forecast.json").read_bytes()).hexdigest()
    print("FORECAST FROZEN", frozen, flush=True)
    measure.time(work, files, out / "time-heldout.json", "heldout", 1 if a.rehearse else 9, None, frozen=frozen)
    healthy("after held-out files")
    qual.need(frozen.endswith(sha256(out / "forecast.json")), "the forecast changed")
    model.score_command(out / "forecast.json", out / "time-heldout.json", out / "score.json")
    subprocess.run([sys.executable, HERE / "counters.py", work, files, out / "counters.json.xz", *(["--soft", "--rounds", "1"] if a.rehearse else [])], check=True)
    healthy("after counters")
    (out / "account.json").write_text(json.dumps(account.account(ev), separators=(",", ":")) + "\n")
    verdict = json.loads((out / "score.json").read_text())["verdict"]
    (out / "report.json").write_text(json.dumps({"verdict": "SCORED: stage model " + ("better" if verdict["better"] else "not better"),
                                                 **verdict}) + "\n")


if __name__ == "__main__":
    main()
