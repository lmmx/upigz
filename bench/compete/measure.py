"""Times every arm of one file, in mirrored rounds, and reads the result back.

measure.py measure BIN CORPUS OUT.jsonl --file wd-256 --threads 1,2,4 --pairs 6 [--contracts cli,fresh]
measure.py report OUT.jsonl... --out REPORT.json
"""

import argparse
import hashlib
import json
import os
import platform
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from contracts import (
    CONTRACTS,
    FILES,
    SIDE,
    aa_holds,
    arms,
    command,
    interval,
    need,
    rounds,
    verdict,
)  # noqa: E402

ENV = {"LC_ALL": "C", "PATH": "/usr/bin:/bin"}
ALL = (*CONTRACTS, *SIDE)


def digest(path):
    with open(path, "rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def sample(bins, path, arm, size, err):
    """(ns, CPU ns, peak RSS in KiB). A driver times its own call; a command is timed from launch to exit."""
    cmd = command(bins, path, arm)
    out = subprocess.run(
        [str(bins / "launch"), "/dev/null", str(err), *cmd],
        stdout=subprocess.PIPE,
        check=True,
        timeout=300,
        env=ENV,
        text=True,
    ).stdout
    status, wall, cpu_us, rss = map(int, out.split())
    said = err.read_text()
    need(status == 0, f"{cmd} exited {status}: {said[-300:]}")
    if arm[0] == "cli" or arm[0] in SIDE:
        need(not said, f"{cmd} said {said[-300:]!r}")
        return wall, cpu_us * 1000, rss
    n, ns, cpu = map(int, said.split())
    need(n == size and 0 < ns <= wall, f"{cmd}: bad result {said!r}")
    # (lean-zip has no API arm, so every driver reports its own CPU time)
    return ns, cpu, rss


def measure(bins, corpus, out, step, threads, tag, roster=None, watch=None):
    """One step ({file, contract, pairs, batch}) into one new file. `watch` runs after every sample."""
    file, contracts = step["file"], step["contract"]
    pin = FILES[file]
    gz = corpus / f"{file}.gz"
    need(digest(gz) == pin["gzip_sha256"], "wrong input")
    active = [arm for c in contracts.split(",") for arm in arms(c, file, threads, roster)]
    used = sorted({command(bins, gz, arm)[0] for arm in active})
    err = out.with_suffix(".stderr")
    with out.open("x") as log:
        head = {
            "file": file,
            "threads": threads,
            "pairs": step["pairs"],
            "batch": step.get("batch", 1),
            "tag": tag,
            "contracts": contracts,
            "roster": roster,
            "bins": {Path(p).name: digest(p) for p in used},
            "host": platform.node(),
            "kernel": platform.release(),
            "cpus": len(os.sched_getaffinity(0)),
            "start": time.time(),
        }
        print(json.dumps(head), file=log, flush=True)
        for r, arm in rounds(f"{tag}/{file}", active, step["pairs"]):
            ns, cpu, rss = sample(bins, gz, arm, pin["decoded_bytes"], err)
            print(json.dumps([r, *arm, ns, cpu, rss]), file=log, flush=True)
            if watch:
                watch()
    err.unlink()
    need(digest(gz) == pin["gzip_sha256"], "the input changed")


def read(path):
    """The report of one run. Any missing, extra or reordered row refuses the whole run."""
    lines = path.read_text().splitlines()
    head, rows = json.loads(lines[0]), [json.loads(x) for x in lines[1:]]
    file, threads = head["file"], head["threads"]
    size = FILES[file]["decoded_bytes"]
    contracts = head["contracts"].split(",")
    active = [arm for c in contracts for arm in arms(c, file, threads, head.get("roster"))]
    batch = head.get("batch", 1)
    expected = [[r, *arm] for r, arm in rounds(f"{head['tag']}/{file}", active, head["pairs"])]
    need([r[:4] for r in rows] == expected, f"{path}: incomplete or out of order")
    got = {arm: [] for arm in active}
    for r in rows:
        if r[0]:
            got[tuple(r[1:4])].append(r[4:])
    out = []
    for c in contracts:
        mine = [arm for arm in active if arm[0] == c]
        # Each rival meets upigz at the same requested worker count; a one-thread rival, at one.
        rivals = [arm for arm in mine if arm[1] not in ("upigz", "duplicate")]
        for arm in mine:
            ns = [x[0] for x in got[arm]]
            point = {
                "contract": c,
                "arm": arm[1],
                "workers": arm[2],
                "gbps": interval([size / x for x in ns], 1, batch),
                "seconds": interval([x / 1e9 for x in ns], 1, batch)[0],
                "cpus": sum(x[1] for x in got[arm]) / sum(ns),
                "rss_mib": max(x[2] for x in got[arm]) / 1024,
            }
            base = got.get(("cli" if c in SIDE else c, "upigz", arm[2]))
            if arm in rivals and base:
                ratio = interval([x / y[0] for x, y in zip(ns, base)], len(rivals), batch)
                point.update(upigz_over=ratio, verdict=verdict(ratio))
            # The time of the same program's row in the verified table over this row's.
            if c in SIDE:
                own = got["cli", arm[1].removesuffix("-generic"), arm[2]]
                point["speedup_over_own"] = interval([y[0] / x for x, y in zip(ns, own)], 1, batch)
            if arm[1] == "duplicate":
                point["aa"] = interval([y[0] / x for x, y in zip(ns, base)], 1, batch)
            out.append(point)
    # A contract whose upigz doesn't match its own duplicate keeps its throughputs and loses its verdicts.
    valid = {p["contract"]: aa_holds(p["aa"]) for p in out if "aa" in p}
    valid.update({c: valid["cli"] for c in contracts if c in SIDE})
    for p in out:
        if "verdict" in p and not valid[p["contract"]]:
            p["verdict"] = "withheld"
    return {
        **{
            k: head[k]
            for k in ("file", "threads", "pairs", "tag", "host", "kernel", "cpus", "bins")
        },
        "valid": valid,
        "points": out,
    }


def table(report):
    for r in report:
        print(f"\n{r['file']} on {r['host']}: {r['pairs']} mirrored pairs")
        for p in r["points"]:
            tail = ""
            if "aa" in p:
                tail = "A/A {:.3f} [{:.3f}, {:.3f}]".format(*p["aa"])
            elif "verdict" in p:
                tail = "upigz/it {:.3f} [{:.3f}, {:.3f}] {}".format(*p["upigz_over"], p["verdict"])
            if "speedup_over_own" in p:
                tail += "  own build/check x{:.3f} [{:.3f}, {:.3f}]".format(*p["speedup_over_own"])
            print(
                f"{p['contract']:10} {p['arm']:15} {p['workers']:3} {p['gbps'][0]:7.3f} GB/s {p['seconds']:7.3f} s "
                f"{p['cpus']:5.2f} CPUs {p['rss_mib']:7.0f} MiB  {tail}"
            )


def main():
    parser = argparse.ArgumentParser()
    sub = parser.add_subparsers(dest="do", required=True)
    m = sub.add_parser("measure")
    for name in ("bins", "corpus", "out"):
        m.add_argument(name, type=lambda p: Path(p).resolve())
    m.add_argument("--file", choices=FILES, required=True)
    m.add_argument("--threads", type=lambda s: [int(x) for x in s.split(",")], required=True)
    m.add_argument("--pairs", type=int, required=True)
    m.add_argument("--contracts", default=",".join(ALL))
    m.add_argument("--tag", default="compete-v1")
    r = sub.add_parser("report")
    r.add_argument("runs", type=Path, nargs="+")
    r.add_argument("--out", type=Path)
    a = parser.parse_args()
    if a.do == "measure":
        step = {"file": a.file, "contract": a.contracts, "pairs": a.pairs}
        return measure(a.bins, a.corpus, a.out, step, a.threads, a.tag)
    report = [read(p) for p in a.runs]
    table(report)
    if a.out:
        a.out.write_text(json.dumps(report, indent=1) + "\n")


if __name__ == "__main__":
    main()
