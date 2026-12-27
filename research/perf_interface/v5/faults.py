"""Price overlapping 2 MiB first writes from a decoder-free race between two CPUs."""
from __future__ import annotations

import argparse
import itertools
import subprocess
import tempfile
from collections import defaultdict
from pathlib import Path
from statistics import fmean, median

from .calibrate import host
from .inputs import EVIDENCE, ROOT, read, sha, write
from .observe import need

DELAYS = (0, 16, 32, 48, 64, 80, 96, 128, 160, 192, 256, 384, 512)
WORKERS = (1, 2, 3, 4)
REPS = 7
EXTENTS = 32
CAL = EVIDENCE/"calibration"


def collect(out, cpus):
    machine = host()
    reference = read(CAL/"calibration.json")["host"]
    need(machine["cpu"] == reference["cpu"] and "EPYC" in machine["cpu"] and
         machine["cpu_max"] == reference["cpu_max"], "expected analysis VM")
    need(len(set(cpus)) == 4, "need four different vCPUs")
    out.mkdir(parents=True)
    src = ROOT/"v5/faults.c"
    flags = ["-O3", "-march=x86-64-v3", "-pthread", "-Wall", "-Wextra", "-Werror"]
    with tempfile.TemporaryDirectory() as d:
        binary = Path(d)/"probe"
        subprocess.run(["gcc", *flags, src, "-o", binary], check=True)
        build = dict(cpus=cpus, machine=machine, gcc=subprocess.check_output(["gcc", "-dumpfullversion"],
                      text=True).strip(), flags=flags, exe_sha256=sha(binary.read_bytes()), source=sha(src.read_bytes()))
        path = out/"faults.tsv"
        with path.open("xb") as f:
            subprocess.run([binary, *map(str, cpus)], stdout=f, check=True)
        write(out/"faults_build.json", dict(build, sha256=sha(path.read_bytes())))
        print(collision(out))


def samples(directory):
    path = directory/"faults.tsv"
    build = read(directory/"faults_build.json")
    need(sha(path.read_bytes()) == build["sha256"] and sha((ROOT/"v5/faults.c").read_bytes()) == build["source"],
         "fault probe or samples changed")
    rows = defaultdict(dict)
    for line in path.read_text().splitlines():
        r, n, shared, delay, step, j, kib, dt, ns, faults = map(int, line.split())
        k = n, shared, delay, r, step
        need(ns > 0 and faults >= 0 and 0 <= j < n and j not in rows[k], "invalid page trial")
        rows[k][j] = kib, dt, ns, faults
    groups = [(n, 0, 0) for n in WORKERS] + [(n, 1, v) for n in WORKERS[1:] for v in DELAYS]
    keys = set((*g, r, i) for g, r, i in itertools.product(groups, range(REPS), range(EXTENTS)))
    need(set(rows) == keys, "incomplete fault grid")
    excluded = set()
    clean = defaultdict(list)
    for k, samples in rows.items():
        n, shared, delay, r, step = k
        need(len(samples) == n and len({v[0] for v in samples.values()}) == 1, "broken group")
        # Do not mix fallback or partial allocations with full huge pages.
        if samples[0][0] != 2048*EXTENTS*(1 if shared else n):
            excluded.add(k[:-1])
            continue
        clean[n, shared, delay].append(sorted((dt, t, f) for _, dt, t, f in samples.values()))
    need(all(len(clean[g]) >= 4*EXTENTS for g in groups), "insufficient full-THP groups")
    return clean, len(excluded)


def probability(xs, ys, x):
    if x <= xs[0]:
        return ys[0]
    for i in range(1, len(xs)):
        if x <= xs[i]:
            return ys[i-1]+(ys[i]-ys[i-1])*(x-xs[i-1])/(xs[i]-xs[i-1])
    return 0.


def collision(directory=CAL):
    """No wall label or decoder invocation. Reserve 3 and 4 contenders as probe checks."""
    clean, excluded = samples(directory)
    independent = [median(t for group in clean[n, 0, 0] for _, t, _ in group) for n in WORKERS]
    time = independent[0]
    ratios, gaps, probabilities = [], [], []
    for delay in DELAYS:
        pairs = clean[2, 1, delay]
        gaps.append(median((b[0]-a[0])/time for a, b in pairs))
        probabilities.append(fmean(b[2] > 0 for _, b in pairs))
        # Concurrent independent mappings supply the reference charge.
        ratios.extend(b[1]/independent[1] for _, b in pairs if b[2] > 0)
    need(all(x < y for x, y in zip(gaps, gaps[1:])) and ratios, "incomplete delay curve")
    checks = {}
    for n in (3, 4):
        obs, pred, errors = [], [], []
        for delay in DELAYS:
            field = clean[n, 1, delay]
            hits = fmean(sum(x[2] > 0 for x in row[1:]) for row in field)
            estimate = fmean(sum(probability(gaps, probabilities, (x[0]-row[0][0])/time)
                                 for x in row[1:]) for row in field)
            obs.append(hits)
            pred.append(estimate)
            errors.append(abs(hits-estimate)/(n-1))
        checks[str(n)] = dict(observed_extra_faults=obs, predicted_extra_faults=pred,
                              mean_absolute_probability_error=fmean(errors))
    return dict(delay_us=list(DELAYS), solo_ns=time, independent_ns=independent,
                gap_fraction=gaps, probability=probabilities, relative_cost=median(ratios),
                excluded_mappings=excluded, checks=checks)


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("out", type=Path)
    p.add_argument("--cpus", type=int, nargs=4, default=[0, 1, 2, 4])
    a = p.parse_args()
    collect(a.out, a.cpus)
