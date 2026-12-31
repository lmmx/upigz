"""The registered replay on the i9-10900K: one attempt. `i9.py WORK --dry` stops after the exactness checks.
`i9.py --inputs` only fetches the three files into the cache, and exits 1 if one can't be had exactly.

The programs are the ones that ran on the research VM, built there by build.sh and packed in i9-bins.tar.xz,
so nothing is compiled here. A later release replaces upigz's own two, which refresh.sh built, from
upigz-VERSION.tar.xz. Every rival stays the same file. The machine, placement, temperature and ready-tag
rules are bench/scaling's own.
"""

import argparse
import json
import os
import shutil
import socket
import subprocess
import sys
import tarfile
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE.parent), str(HERE.parent / "scaling")]
import conform  # noqa: E402
import measure  # noqa: E402
import run as scaling  # noqa: E402
import wikidata_corpus  # noqa: E402
from contracts import FILES, arms, need  # noqa: E402
from protocol import SERIES  # noqa: E402

ROOT = HERE.parents[1]
I9 = json.loads((HERE / "i9.json").read_text())
VERSION = I9["release"]["version"]
RECIPE = "bench-i9-compete-" + VERSION.replace(".", "-")
MIRROR = (
    "https://dumps.wikimedia.your.org/wikidatawiki/entities/20261116/wikidata-20261116-all.json.gz"
)
SILESIA = "https://sun.aei.polsl.pl/~sdeor/corpus/silesia.zip"


def gate(head):
    """The commit is the tagged one, nothing holds it, and every frozen file is as reviewed."""
    tag = f"refs/tags/ready/{RECIPE}"
    refs = scaling.output(
        "git", "ls-remote", "--tags", "origin", tag, tag + "^{}", f"refs/tags/hold/{RECIPE}"
    )
    tags = {ref: sha for sha, ref in map(str.split, refs.splitlines())}
    need(tags.get(tag + "^{}", tags.get(tag)) == head, "no ready signal at this commit")
    need(not any("/hold/" in k for k in tags), "held")
    need(
        not scaling.output("git", "status", "--porcelain", "--untracked-files=all"),
        "dirty checkout",
    )


def programs(dest):
    with tarfile.open(HERE / "i9-bins.tar.xz") as tar:
        tar.extractall(dest, filter="data")
    with tarfile.open(HERE / f"upigz-{VERSION}.tar.xz") as tar:
        for name in tar.getnames():
            (dest / name).unlink()  # the packed 0.1.0
        tar.extractall(dest, filter="data")
    got = {p.name: measure.digest(p) for p in dest.iterdir()}
    need(got == I9["bins"], "the packed programs are not the registered ones")
    need(scaling.output(dest / "upigz", "-V") == f"upigz {VERSION}", "another upigz")


def first(name, *places):
    """A copy already on the machine, if it is the registered file."""
    pin = FILES[name]
    for p in places:
        if (
            p.exists()
            and p.stat().st_size == pin["gzip_bytes"]
            and measure.digest(p) == pin["gzip_sha256"]
        ):
            return p
    return None


def large(dest, cache):
    """wd-race, from the first place that has it: the race's own directory, parts on the bench-data
    branch, or a rebuild from the dated dump. Wikimedia deletes old dumps, so a mirror is tried too."""
    found = first("wd-race", ROOT / "target/i9-race/corpus/wd-race.json.gz")
    if found:
        shutil.copyfile(found, dest)
        return
    scaling.output("git", "fetch", "-q", "origin", "bench-data")
    names = scaling.output("git", "ls-tree", "--name-only", "FETCH_HEAD").split()
    parts = sorted(n for n in names if n.startswith("wd-race.json.gz."))
    if parts:
        with dest.open("wb") as f:
            for n in parts:
                subprocess.run(["git", "show", f"FETCH_HEAD:{n}"], stdout=f, check=True)
        if first("wd-race", dest):
            return
    for url in (wikidata_corpus.URL, MIRROR):
        wikidata_corpus.URL = url
        try:
            wikidata_corpus.build(str(cache / "wikidata"))
            break
        except (Exception, SystemExit) as e:
            print(f"{url}: {e!r}", flush=True)
    shutil.copyfile(cache / "wikidata/wd-race.json.gz", dest)


def fetch(name, cache, bins):
    dest = cache / f"{name}.gz"
    if first(name, dest):
        return
    dest.unlink(missing_ok=True)
    if name == "wd-256":
        found = first(name, ROOT / "target/i9-qual/corpus/wd-256.json.gz")
        if found:
            shutil.copyfile(found, dest)
        else:
            scaling.output("git", "fetch", "-q", "origin", "bench-data")
            with dest.open("wb") as f:
                subprocess.run(["git", "show", "FETCH_HEAD:wd-256.json.gz"], stdout=f, check=True)
    elif name == "wd-race":
        large(dest, cache)
    else:
        with tempfile.TemporaryDirectory(dir=cache) as d:
            subprocess.run(
                ["bash", HERE / "silesia.sh", SILESIA, d, dest, bins / "gzip"], check=True
            )
    need(first(name, dest), f"{name} is not the registered file")


def corpora(cache, bins):
    """The files that can be had exactly. Without wd-256 nothing runs; either other file is then left out
    whole, before any timing, and recorded. None is ever replaced."""
    missing = {}
    for name in dict.fromkeys(step["file"] for step in I9["plan"]):
        try:
            fetch(name, cache, bins)
        except (Exception, SystemExit) as e:
            if name == "wd-256":
                raise
            missing[name] = repr(e)
            print(f"LEFT OUT: {name}: {e!r}", flush=True)
    return missing


def exact(work, plan, bins, cache):
    """Every arm that will be timed, at every worker count, against the registered digest. Never in parallel."""
    with (work / "checks.jsonl").open("x") as log, tempfile.TemporaryDirectory(dir=cache) as d:
        for step in plan:
            pin = FILES[step["file"]]
            for arm in planned(step):
                status, dest, err = conform.run(bins, cache / f"{step['file']}.gz", arm, Path(d))
                # A timed command that says anything ends the attempt, so it is refused here first.
                good = status == 0 and not err and measure.digest(dest) == pin["decoded_sha256"]
                dest.unlink()
                print(json.dumps([step["file"], *arm, good, err]), file=log, flush=True)
                need(good, f"{arm} on {step['file']} is not exact: {status} {err}")


def planned(step):
    return [
        a
        for c in step["contract"].split(",")
        for a in arms(c, step["file"], step["threads"], step["roster"])
    ]


def steady(records):
    """bench/scaling's temperature, governor and quota gate on each record, and no new throttling."""
    for r in records:
        scaling.check_health([r], preflight=True)
        need(
            r["throttles"] == records[0]["throttles"] and r["governors"] == records[0]["governors"],
            "throttled",
        )


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("work", type=Path, nargs="?")
    parser.add_argument("--dry", action="store_true")
    parser.add_argument("--inputs", action="store_true")
    args = parser.parse_args()
    socket.setdefaulttimeout(60)  # a server that goes silent mustn't use up the attempt
    base = Path(os.environ.get("XDG_CACHE_HOME", ""))
    cache = (base if base.is_absolute() else Path.home() / ".cache") / "upigz/compete"
    cache.mkdir(parents=True, exist_ok=True)
    if args.inputs:
        with tempfile.TemporaryDirectory(prefix="bins-", dir=cache) as tmp:
            programs(Path(tmp))
            missing = corpora(cache, Path(tmp))
        print("MISSING" if missing else "READY", *(missing or [cache]))
        sys.exit(bool(missing))
    work = args.work.resolve()
    head = scaling.output("git", "rev-parse", "HEAD")
    machine = scaling.machine(work, args.dry)
    (work / "identity.json").write_text(
        json.dumps({"head": head, "plan": I9, "machine": machine, "dry": args.dry}, indent=1)
    )
    # What bench/submit.sh names in the public post.
    (work / "commits.txt").write_text(f"head {head}\n")
    (work / "inputs.txt").write_text(
        "".join(f"{p['gzip_sha256']}  {n}.gz\n" for n, p in FILES.items())
    )
    frozen = f"bench/i9-compete-{VERSION}.frozen"
    subprocess.run(["sha256sum", "-c", "--quiet", frozen], check=True, cwd=ROOT)
    if not args.dry:
        scaling.check_machine(machine, SERIES)
        gate(head)
        steady([scaling.health()])
    with tempfile.TemporaryDirectory(prefix="bins-", dir=cache) as tmp:
        bins = Path(tmp)
        programs(bins)
        missing = corpora(cache, bins)
        (work / "left-out.json").write_text(json.dumps(missing, indent=1) + "\n")
        plan = [step for step in I9["plan"] if step["file"] not in missing]
        exact(work, plan, bins, cache)
        if args.dry:
            print("DRY: every arm is exact; nothing was timed")
            return
        runs = []
        with (work / "health.jsonl").open("x") as stats:
            records = []

            def watch():
                records.append(scaling.health())
                print(json.dumps(records[-1]), file=stats, flush=True)
                steady([records[0], records[-1]])

            watch()
            for step in plan:
                out = work / f"{step['file']}-{step['contract'].split(',')[0]}.jsonl"
                measure.measure(
                    bins, cache, out, step, step["threads"], RECIPE, step["roster"], watch
                )
                runs.append(out)
        steady(records)
    report = [measure.read(p) for p in runs]
    measure.table(report)
    (work / "report.json").write_text(json.dumps(report, indent=1) + "\n")
    cells = {f"{r['file']} {c}": ok for r in report for c, ok in r["valid"].items()}
    print("CELLS", json.dumps(cells))
    (work / "cells.json").write_text(json.dumps(cells, indent=1) + "\n")
    names = sorted(p.name for p in work.iterdir() if p.name not in ("console.log", "SHA256SUMS"))
    (work / "SHA256SUMS").write_text("".join(f"{measure.digest(work / n)}  {n}\n" for n in names))


if __name__ == "__main__":
    main()
