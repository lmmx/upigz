"""The overnight i9 qualification of m3a_lin_composed: schedule, runs, checks and verdict.

  python3 -I bench/i9_qual_overnight.py run OUT --bin BIN --corpora DIR --seconds S [--dry]
  python3 -I bench/i9_qual_overnight.py analyse OUT [--dry]    the analysis again, from OUT's files
  python3 -I bench/i9_qual_overnight.py power SCREEN_DIR       the repetition budget, from the first
                                                               attempt's two CSV files

The rule is docs/journal/2026-12-27-i9-qual-overnight-registration.md's. The harness binary, its
timed regions, arms, corpora and chunks are the first attempt's. It is started many times: an
epoch is one pass over both tracks and all four thread counts, and a sample is one arm's mean over
the timed rounds of one epoch in one cell. research/qualification/analyze_qual.py and
bench/i9_qual_verdict.py judge those samples unchanged; an epoch stands where a round stood.
"""

import argparse
import csv
import glob
import json
import math
import os
import random
import re
import signal
import statistics
import subprocess
import sys
import time
from collections import defaultdict

HERE = os.path.dirname(os.path.abspath(__file__))
QUAL = os.path.join(os.path.dirname(HERE), "research", "qualification")
sys.path[:0] = [HERE, QUAL]
sys.dont_write_bytecode = True
import analyze_qual  # noqa: E402
import i9_qual_verdict  # noqa: E402

M3A = ("m3a_lin_composed", "m3a_lin_composed_aa1", "m3a_lin_composed_aa2")
CONTROL = "m0_branchless_composed"
STEADY = ("m1_lin_composed", CONTROL)  # what M3a's variability is set against
ARMS = (*M3A, "m1_lin_composed", CONTROL, "m0_master")
CHUNKS = (("wd-256", 1024), ("wd-64", 1024), ("binary", 256), ("source", 64))
THREADS = (1, 4, 10, 20)
MODES = ("calloc_4k", "madv_hugepage")
TRACKS = ("stream", "fresh")

EPOCHS = 36
TIMED = {1: 4, 4: 12, 10: 36, 20: 36}  # timed rounds an epoch; round 0 is dropped, as before
DRY_EPOCHS, DRY_TIMED = 6, {1: 2, 4: 2, 10: 2, 20: 2}

# The environment (registration, "Validity"): CPUs busy with anything but the harness
OUTSIDE_MEAN, OUTSIDE_HIGH, OUTSIDE_HIGH_SHARE = 1.0, 2.0, 0.10
CLOCK_BAND, CLOCK_SHARE = 0.10, 0.10
QUIET, QUIET_WAIT = 0.5, 1800  # wait before an epoch until outside load is below, at most in all

# M3a's own variability (registration, "The decoder's variability")
TAIL, TAIL_TIMES = 0.10, 2.0
EARLY = 11  # the first attempt timed 11 rounds a start; the same rounds here are judged on their own too

EVENTS = "cycles,instructions,cache-misses,dTLB-load-misses,page-faults,task-clock,context-switches,cpu-migrations"

# The diagnostics: label, thread count, chunk override, one CPU a core
DIAGNOSTICS = (
    ("default-10", 10, None, False),
    ("default-20", 20, None, False),
    ("one-a-core-10", 10, None, True),
    ("quarter-chunks-10", 10, 4, False),
    ("quarter-chunks-20", 20, 4, False),
)
DIAGNOSTIC_PASSES, DIAGNOSTIC_TIMED = 4, 40


# ---- the schedule ----------------------------------------------------------------------------


def arm_order(epoch):
    """The --arms order of an epoch. The harness shuffles it with a fixed seed, so every start
    replays the same shuffles; a Latin square of starting orders in each six epochs then puts
    every arm in every place of every round once. Each block of six relabels the arms."""
    names = list(ARMS)
    random.Random(epoch // 6).shuffle(names)
    first = (0, 1, 5, 2, 4, 3)  # Williams' square: the neighbours differ from row to row too
    return [names[(c + epoch) % 6] for c in first]


def schedule(epochs, timed):
    """Every harness start, in order: (epoch, track, threads, arms, chunks, modes, rounds)."""
    out = []
    for e in range(epochs):
        block = e // 6
        r = block % len(CHUNKS)
        chunks = CHUNKS[r:] + CHUNKS[:r]
        modes = MODES[:: -1 if block % 2 else 1]
        cells = [(tr, t) for tr in TRACKS for t in THREADS]
        random.Random(1000 + e).shuffle(cells)
        out += [(e + 1, tr, t, arm_order(e), chunks, modes, timed[t] + 1) for tr, t in cells]
    return out


# ---- the machine -----------------------------------------------------------------------------


def read(path):
    try:
        with open(path) as f:
            return f.read().strip()
    except OSError:
        return ""


def busy_cpus():
    """Seconds of CPU time used by everything since boot (guest time is inside user's)."""
    v = [int(x) for x in read("/proc/stat").split("\n")[0].split()[1:9]]
    return (sum(v) - v[3] - v[4]) / os.sysconf("SC_CLK_TCK")


def machine():
    temps = {}
    for lab in glob.glob("/sys/class/hwmon/hwmon*/temp*_label"):
        if read(lab).startswith("Package"):
            temps[read(lab)] = int(read(lab.replace("_label", "_input")) or 0) / 1000
    cpu = "/sys/devices/system/cpu/cpu[0-9]*"
    return {
        "time": time.time(),
        "loadavg": read("/proc/loadavg"),
        "package_c": temps,
        "core_throttles": sum(int(read(p) or 0) for p in glob.glob(cpu + "/thermal_throttle/core_throttle_count")),
        "package_throttles": int(read("/sys/devices/system/cpu/cpu0/thermal_throttle/package_throttle_count") or 0),
        "mhz": [int(read(p) or 0) // 1000 for p in sorted(glob.glob(cpu + "/cpufreq/scaling_cur_freq"))],
    }


def one_cpu_a_core():
    seen = {}
    for p in glob.glob("/sys/devices/system/cpu/cpu[0-9]*/topology/thread_siblings_list"):
        cpus = read(p)
        seen[cpus] = min(int(c) for c in re.findall(r"\d+", cpus))
    return sorted(seen.values())


def perf_counts(path):
    """{event: count} of a `perf stat -x,` file; an event perf could not count is left out."""
    out = {}
    for line in read(path).split("\n"):
        f = line.split(",")
        if len(f) > 3 and re.fullmatch(r"[\d.]+", f[0]):
            out[f[2].split(":")[0]] = float(f[0])
    return out


class Runner:
    def __init__(self, out, binary, corpora, seconds, perf):
        self.out, self.bin, self.corpora, self.perf = out, binary, corpora, perf
        self.deadline = time.monotonic() + seconds
        self.waited = 0.0

    def left(self):
        s = self.deadline - time.monotonic()
        if s <= 0:
            raise TimeoutError("the time budget ran out")
        return s

    def quiet(self):
        """Wait for a quiet machine, before an epoch and never after seeing one."""
        while self.waited < QUIET_WAIT:
            b, t = busy_cpus(), time.monotonic()
            time.sleep(2)
            if (busy_cpus() - b) / (time.monotonic() - t) < QUIET:
                return
            time.sleep(8)
            self.waited += 10

    def start(self, name, track, threads, arms, chunks, modes, rounds, cpus=None):
        """One start of the harness: its CSV, its counters and what else the machine did."""
        base = os.path.join(self.out, name)
        cmd = [self.bin, "bench-" + track, "--corpora-dir", self.corpora]
        cmd += ["--manifest", os.path.join(self.out, "corpus_manifest.json")]
        cmd += ["--corpus-chunks", ",".join(f"{c}:{k}" for c, k in chunks)]
        cmd += ["--threads", str(threads), "--rounds", str(rounds), "--arms", ",".join(arms), "--csv", base + ".csv"]
        if track == "fresh":
            cmd += ["--alloc-modes", ",".join(modes)]
        if cpus:
            cmd = ["taskset", "-c", ",".join(map(str, cpus)), *cmd]
        if self.perf:
            cmd = ["perf", "stat", "-x,", "-e", EVENTS, "-o", base + ".perf", "--", *cmd]
        before, busy, t = machine(), busy_cpus(), time.monotonic()
        limit = self.left()
        with open(base + ".log", "w") as log:
            p = subprocess.Popen(cmd, stdout=log, stderr=log, start_new_session=True)
            try:
                while True:
                    pid, status, ru = os.wait4(p.pid, os.WNOHANG)
                    if pid:
                        break
                    if time.monotonic() - t > limit:
                        raise TimeoutError("the time budget ran out during " + name)
                    time.sleep(0.05)
            except BaseException:
                os.killpg(p.pid, 9)
                raise
        p.returncode = os.waitstatus_to_exitcode(status)
        wall = time.monotonic() - t
        own = ru.ru_utime + ru.ru_stime
        rec = {
            "name": name, "track": track, "threads": threads, "arms": arms, "rounds": rounds,
            "wall_s": wall, "own_cpu_s": own, "outside_cpus": max(0.0, (busy_cpus() - busy - own) / wall),
            "before": before, "after": machine(), "perf": perf_counts(base + ".perf") if self.perf else {},
            "exit": p.returncode,
        }  # fmt: skip
        with open(os.path.join(self.out, "starts.jsonl"), "a") as f:
            f.write(json.dumps(rec) + "\n")
        if p.returncode:
            raise RuntimeError(f"{name} exited {p.returncode}: {read(base + '.log')[-400:]}")
        return rec


def run(args):
    out = args.out
    epochs, timed = (DRY_EPOCHS, DRY_TIMED) if args.dry else (EPOCHS, TIMED)
    passes, diag = (1, 2) if args.dry else (DIAGNOSTIC_PASSES, DIAGNOSTIC_TIMED)
    os.mkdir(out)
    r = Runner(out, args.bin, args.corpora, args.seconds, not args.no_perf)
    chunks = ",".join(f"{c}:{k}" for c, k in CHUNKS)
    pre = [sys.executable, os.path.join(QUAL, "preflight.py"), "--corpora-dir", args.corpora]
    pre += ["--repo-root", os.path.dirname(HERE), "--require-keys", ",".join(c + "-gz" for c, _ in CHUNKS)]
    pre += ["--corpus-chunks", chunks, "--alloc-modes", ",".join(MODES), "--skip-tools"]
    pre += ["--pin-generated-out", os.path.join(out, "corpus_manifest.json")]
    pre += ["--json-out", os.path.join(out, "preflight.json")]
    with open(os.path.join(out, "preflight.log"), "w") as log:
        subprocess.run(pre, check=True, timeout=r.left(), stdout=log, stderr=log)
    with open(os.path.join(out, "verify.txt"), "w") as log:
        cmd = [args.bin, "verify", "--corpora-dir", args.corpora]
        cmd += ["--manifest", os.path.join(out, "corpus_manifest.json")]
        subprocess.run(cmd, check=True, timeout=r.left(), stdout=log, stderr=log)
    plan = schedule(epochs, timed)
    for i, (e, track, t, arms, cc, modes, rounds) in enumerate(plan):
        if i % (len(TRACKS) * len(THREADS)) == 0:
            r.quiet()
            print(f"epoch {e} of {epochs}, {r.left():.0f} s left", flush=True)
        r.start(f"e{e:02}-{track}-{t}", track, t, arms, cc, modes, rounds)
    with open(os.path.join(out, "complete.txt"), "w") as f:
        f.write(f"{len(plan)} starts, {r.waited:.0f} s waited for a quiet machine\n")
    # the diagnostics: after the last qualifying start, and never part of the verdict
    try:
        cpus = one_cpu_a_core()
        for n in range(passes):
            order = DIAGNOSTICS[n % len(DIAGNOSTICS) :] + DIAGNOSTICS[: n % len(DIAGNOSTICS)]
            for label, t, split, pinned in order:
                cc = [(c, k // (split or 1)) for c, k in CHUNKS]
                for track in TRACKS:
                    name = f"d{n + 1}-{label}-{track}"
                    r.start(name, track, t, arm_order(n), cc, MODES[:1], diag + 1, cpus if pinned else None)
    except (OSError, RuntimeError, TimeoutError) as err:
        print("diagnostics stopped:", err)
        with open(os.path.join(out, "diagnostics-stopped.txt"), "w") as f:
            f.write(f"{err}\n")


# ---- the analysis ----------------------------------------------------------------------------


def load(path):
    """{(mode, corpus, metric, arm): [ms, round 0 first]} of one start, and its bad rows."""
    cells, bad = defaultdict(list), 0
    with open(path, newline="") as f:
        for i in csv.DictReader(f):
            bad += i["status"] != "0" or i["exact"] != "true" or i["madvise_rc"] != "0"
            cell = cells[i["alloc_mode"], i["corpus"], i["metric"], i["arm"]]
            bad += int(i["round"]) != len(cell)
            cell.append(float(i["ms"]))
    return cells, bad


def quantile(x, q):
    """The q quantile of sorted x, between neighbours."""
    at = q * (len(x) - 1)
    lo = int(at)
    return x[lo] + (x[min(lo + 1, len(x) - 1)] - x[lo]) * (at - lo)


def spread(x):
    """Mean, dispersion and tail of single decodes, in ms."""
    x = sorted(x)
    mean, mid = statistics.fmean(x), quantile(x, 0.5)
    q = {f"p{round(100 * p)}": quantile(x, p) for p in (0.05, 0.25, 0.5, 0.75, 0.9, 0.95, 0.99)}
    return {
        "n": len(x), "mean": mean, "sd": statistics.stdev(x), "cv": statistics.stdev(x) / mean,
        "min": x[0], **q, "max": x[-1], "tail": q["p95"] / mid - 1,
        "over_15pct": sum(v > 1.15 * mid for v in x) / len(x),
    }  # fmt: skip


def environment(starts, counters=True):
    """Why the machine was not fit to measure on (empty: it was), and what it did. A start whose
    clock was not counted is off the clock, unless the run was made without counters (dry)."""
    main = [s for s in starts if s["name"].startswith("e")]
    wall = sum(s["wall_s"] for s in main)
    mean = sum(s["outside_cpus"] * s["wall_s"] for s in main) / wall
    high = sum(s["outside_cpus"] > OUTSIDE_HIGH for s in main) / len(main)
    problems = []
    if mean > OUTSIDE_MEAN:
        problems.append(f"other work used {mean:.2f} CPUs on average")
    if high > OUTSIDE_HIGH_SHARE:
        problems.append(f"other work used over {OUTSIDE_HIGH:g} CPUs in {high:.0%} of the starts")
    clocks, off, n = {}, 0, 0
    for track in TRACKS:
        for t in THREADS:
            p = [s["perf"] for s in main if (s["track"], s["threads"]) == (track, t)]
            g = [i["cycles"] / i["task-clock"] / 1e6 for i in p if "cycles" in i and i.get("task-clock")]
            n += len(p)
            off += len(p) - len(g)
            if g:
                mid = statistics.median(g)
                off += sum(abs(x / mid - 1) > CLOCK_BAND for x in g)
                clocks[f"{track} {t}"] = {"median_ghz": mid, "min_ghz": min(g), "max_ghz": max(g)}
    if counters and off / n > CLOCK_SHARE:
        problems.append(f"the clock was over {CLOCK_BAND:.0%} from its median, or not counted, in {off / n:.0%} of the starts")
    temps = [v for s in main for v in s["after"]["package_c"].values()]
    ends = main[0]["before"], main[-1]["after"]
    return problems, {
        "outside_cpus_mean": mean, "outside_cpus_max": max(s["outside_cpus"] for s in main),
        "starts_over_2_cpus": high, "clock_ghz": clocks, "clock_starts_off": off, "clock_starts": n,
        "package_c_max": max(temps, default=None), "package_c_median": statistics.median(temps) if temps else None,
        "core_throttles": ends[1]["core_throttles"] - ends[0]["core_throttles"],
        "package_throttles": ends[1]["package_throttles"] - ends[0]["package_throttles"],
        "wall_s": wall,
    }  # fmt: skip


def variability(cells):
    """M3a's single decodes against the steadier arms', from {arm: [ms]} (registered rule)."""
    m3a = spread([v for a in M3A for v in cells[a]])
    steady = {a: spread(cells[a])["tail"] for a in STEADY}
    worst = max(steady.values())
    return {
        "m3a_tail": m3a["tail"], "m3a_cv": m3a["cv"], "m3a_over_15pct": m3a["over_15pct"], "steady_tail": worst,
        "variable": m3a["tail"] >= TAIL and m3a["tail"] >= TAIL_TIMES * worst,
    }  # fmt: skip


def analyse(args):
    out = args.out
    epochs, timed = (DRY_EPOCHS, DRY_TIMED) if args.dry else (EPOCHS, TIMED)
    raw = {c["key"]: c["raw_bytes"] for c in json.loads(read(os.path.join(out, "corpus_manifest.json")))["corpora"]}
    rows, bad, first = {t: [] for t in TRACKS}, 0, defaultdict(list)
    singles, early, late, means = (defaultdict(lambda: defaultdict(list)) for _ in range(4))
    for e, track, t, _, _, _, rounds in schedule(epochs, timed):
        cells, b = load(os.path.join(out, f"e{e:02}-{track}-{t}.csv"))
        bad += b
        for (mode, corpus, metric, arm), ms in cells.items():
            bad += len(ms) != rounds
            k = track, mode, corpus, t, metric
            singles[k][arm] += ms[1:]
            early[k][arm] += ms[1 : EARLY + 1]
            late[k][arm] += ms[EARLY + 1 :]
            means[k][arm].append(statistics.fmean(ms[1:]))
            if metric == "call_ms":
                first[track, t, arm].append([v / statistics.median(ms[1:]) for v in ms])
            rows[track].append((e, track, corpus, t, arm, mode, metric, statistics.fmean(ms[1:])))
    summary = {}
    for track in TRACKS:
        path = os.path.join(out, f"samples_{track}.csv")
        with open(path, "w", newline="") as f:
            w = csv.writer(f)
            w.writerow("round track corpus threads arm alloc_mode metric ms status exact madvise_rc".split())
            w.writerows((*x[:7], f"{x[7]:.6f}", 0, "true", 0) for x in rows[track])
        summary[track] = analyze_qual.evaluate(
            analyze_qual.load_rows(analyze_qual.Path(path)), M3A[0], CONTROL, M3A[1], M3A[2],
            expected_track=track, expected_corpora={c for c, _ in CHUNKS}, expected_threads=set(THREADS),
            expected_rounds=epochs, expected_arms=set(ARMS),
            expected_alloc_modes={"stream_bounded"} if track == "stream" else set(MODES),
        )  # fmt: skip
        with open(os.path.join(out, f"summary_{track}.json"), "w") as f:
            json.dump(summary[track], f, indent=1)
    starts = [json.loads(x) for x in read(os.path.join(out, "starts.jsonl")).split("\n")]
    problems, env = environment(starts, counters=not args.dry or any(s["perf"] for s in starts))
    if bad:
        problems.append(f"{bad} rows failed, were the wrong length or were missing")

    figures, unsteady = [], {"early": [], "all": [], "late": []}
    for k, arms in sorted(singles.items()):
        cell = dict(zip(("track", "alloc_mode", "corpus", "threads", "metric"), k, strict=True))
        cell["arms"] = {a: {**spread(x), "gb_s": raw[cell["corpus"]] / statistics.fmean(x) / 1e6} for a, x in arms.items()}
        for a, x in means[k].items():
            # how much starts differ, and how much they would if only single decodes varied
            cell["arms"][a]["start_cv"] = statistics.stdev(x) / statistics.fmean(x)
            cell["arms"][a]["start_cv_expected"] = cell["arms"][a]["cv"] / math.sqrt(timed[cell["threads"]])
        cell["variability"] = {"early": variability(early[k]), "all": variability(arms)}
        if late[k][M3A[0]]:
            cell["variability"]["late"] = variability(late[k])
        for when, v in cell["variability"].items():
            if cell["metric"] == "call_ms" and v["variable"]:
                unsteady[when].append(f"{cell['track']} {cell['alloc_mode']} {cell['corpus']} {cell['threads']}T")
        figures.append(cell)
    ages = {}
    for (track, t, arm), x in first.items():
        ages[f"{track} {t} {arm}"] = [statistics.fmean(r[i] for r in x) for i in range(timed[t] + 1)]
    # nothing that goes wrong in the diagnostics may cost the verdict, and nothing may hide it
    stopped = read(os.path.join(out, "diagnostics-stopped.txt"))
    try:
        diagnostics, readings = diagnose(out, starts)
    except Exception as err:
        diagnostics, readings = [], []
        stopped = f"{stopped} The diagnostics could not be analysed: {err!r}".strip()
    huge = [
        f"{c['corpus']} {c['threads']}T" for c in figures
        if c["alloc_mode"] == "madv_hugepage" and c["metric"] == "call_ms"
        and c["arms"][M3A[0]]["max"] > 1.5 * c["arms"][M3A[0]]["min"]
    ]  # fmt: skip
    result = i9_qual_verdict.outcome(summary["stream"], summary["fresh"])
    if problems:
        result = "INVALID: " + "; ".join(problems) + f" (without that, the tracks alone would read: {result})"
    n = sum(c["metric"] == "call_ms" for c in figures)
    found = unsteady["early"] or unsteady["all"]
    result += f". M3a's own variability: {'PERSISTS' if found else 'not found'}, in {len(unsteady['early'])} of {n} cells "
    result += f"over each start's first {EARLY} timed rounds and {len(unsteady['all'])} of {n} over all of them"
    if stopped:
        result += ". DIAGNOSTICS STOPPED: " + " ".join(stopped.split())
    report = {
        "outcome": result, "environment_problems": problems, "environment": env, "variable_cells": unsteady,
        "madv_hugepage_over_1.5x": huge, "figures": figures, "round_age": ages, "diagnostics": diagnostics,
        "diagnostic_readings": readings, "diagnostics_stopped": stopped,
    }  # fmt: skip
    with open(os.path.join(out, "report.json"), "w") as f:
        json.dump(report, f, indent=1)
    with open(os.path.join(out, "report.md"), "w") as f:
        f.write(markdown(report, summary))
    with open(os.path.join(out, "outcome.txt"), "w") as f:
        f.write(result + "\n")
    print(result)


def diagnose(out, starts):
    """The tail of each arm group under each diagnostic setting, by track and corpus, from the starts
    that ended well; and whether each setting cuts M3a's tail to under half (registered reading)."""
    got = defaultdict(lambda: defaultdict(list))
    for name in (s["name"] for s in starts if s["name"].startswith("d") and s["exit"] == 0):
        label, track = re.fullmatch(r"d\d+-(.*)-(stream|fresh)", name).groups()
        cells, bad = load(os.path.join(out, name + ".csv"))
        if bad:
            raise ValueError(f"{name}: {bad} rows failed or were the wrong length")
        for (_, corpus, metric, arm), ms in cells.items():
            if metric == "call_ms" and len(ms) > 2:
                got[track, corpus, label][arm] += ms[1:]
    rows = []
    for (track, corpus, label), arms in sorted(got.items()):
        if set(M3A + STEADY) <= set(arms):
            mid = statistics.median(v for a in M3A for v in arms[a])
            rows.append({"track": track, "corpus": corpus, "setting": label, "m3a_p50_ms": mid, **variability(arms)})
    tail = {(d["track"], d["corpus"], d["setting"]): d["m3a_tail"] for d in rows}
    readings = []
    for (track, corpus, label), x in tail.items():
        base = tail.get((track, corpus, "default-" + label.rsplit("-", 1)[1]))
        if not label.startswith("default") and base is not None:
            # a cell without the tail to begin with says nothing about its cause
            says = "no tail to explain" if base < TAIL else "supported" if x < base / 2 else "not supported"
            readings.append({"track": track, "corpus": corpus, "setting": label, "default_tail": base, "tail": x, "reads": says})
    return rows, readings


def markdown(rep, summary):
    """The tables a person reads: throughput, ratios, tails, the machine."""
    out = [f"**{rep['outcome']}**", ""]
    ratio = {}
    for track in TRACKS:
        for kind in ("comparisons", "aa_results"):
            for c in summary[track][kind]:
                ratio[kind, track, c["alloc_mode"], c["corpus"], c["threads"], c["metric"]] = c
    for track, metric in (("stream", "call_ms"), ("fresh", "call_ms"), ("fresh", "drop_inc_ms")):
        out += [f"## {track}, {metric}", ""]
        out += ["| corpus | backing | threads | M3a GB/s | M0 GB/s | M1 GB/s | M0 master GB/s | M3a / M0 (95%) | A/A (95%) | M3a p50 / p95 / p99 / max ms | M0 p50 / p95 / p99 / max ms | M3a CV | M0 CV | variable |"]  # fmt: skip
        out += ["|---|---|" + "---:|" * 11 + "---|"]
        for c in rep["figures"]:
            if (c["track"], c["metric"]) != (track, metric):
                continue
            k = (track, c["alloc_mode"], c["corpus"], c["threads"], metric)
            ab, aa = ratio.get(("comparisons", *k)), ratio.get(("aa_results", *k))
            a, b, m1, m0 = (c["arms"][x] for x in (M3A[0], CONTROL, "m1_lin_composed", "m0_master"))
            ci = [f"{x['gm']:.3f} [{x['ci_low']:.3f}, {x['ci_high']:.3f}]" if x else "-" for x in (ab, aa)]
            tails = [" / ".join(f"{x[q]:.1f}" for q in ("p50", "p95", "p99", "max")) for x in (a, b)]
            flag = ", ".join(w for w, v in c["variability"].items() if v["variable"])
            out += [f"| {c['corpus']} | {c['alloc_mode']} | {c['threads']} | {a['gb_s']:.2f} | {b['gb_s']:.2f} | {m1['gb_s']:.2f} | {m0['gb_s']:.2f} | {ci[0]} | {ci[1]}{'' if aa and aa['aa_pass'] else ' FAIL'} | {tails[0]} | {tails[1]} | {a['cv']:.1%} | {b['cv']:.1%} | {flag} |"]  # fmt: skip
        out += [""]
    out += ["`variable` names the rounds of each start in which M3a is variable by the registered rule: "]
    out[-1] += f"early (timed rounds 1 to {EARLY}, as many as the first attempt had), all, or late (the rest)."
    out += ["", "## Between starts: the spread of epoch means, measured / expected from single decodes alone", ""]
    out += ["| track | metric | corpus | backing | threads | " + " | ".join(ARMS) + " |", "|---|---|---|---|" + "---:|" * 7]
    for c in rep["figures"]:
        x = [f"{c['arms'][a]['start_cv']:.1%} / {c['arms'][a]['start_cv_expected']:.1%}" for a in ARMS]
        out += [f"| {c['track']} | {c['metric']} | {c['corpus']} | {c['alloc_mode']} | {c['threads']} | {' | '.join(x)} |"]
    out += [""]
    out += ["## Diagnostics (no part of the verdict): p95 / p50 - 1 of single decodes", ""]
    out += ["| track | corpus | setting | M3a p50 ms | M3a tail | steadier arms' tail |", "|---|---|---|---:|---:|---:|"]
    for d in rep["diagnostics"]:
        out += [f"| {d['track']} | {d['corpus']} | {d['setting']} | {d['m3a_p50_ms']:.2f} | {d['m3a_tail']:.1%} | {d['steady_tail']:.1%} |"]  # fmt: skip
    out += ["", "| track | corpus | setting | default's tail | its tail | the explanation is |", "|---|---|---|---:|---:|---|"]
    for d in rep["diagnostic_readings"]:
        out += [f"| {d['track']} | {d['corpus']} | {d['setting']} | {d['default_tail']:.1%} | {d['tail']:.1%} | {d['reads']} |"]
    if rep["diagnostics_stopped"]:
        out += ["", f"**The diagnostics stopped:** {rep['diagnostics_stopped']}"]
    return "\n".join([*out, "", "## The machine", "", "```", json.dumps(rep["environment"], indent=1), "```", ""])


# ---- the repetition budget -------------------------------------------------------------------


def power(args):
    """How often every A/A cell would pass, from the spread of the first attempt's M3a decodes.

    A cell's 33 timed M3a decodes, slow ones included, give the standard deviation of one decode, and
    an epoch's mean is drawn from its normal limit; `wider` stretches their logs about their mean, and `start` adds a random offset to each arm in each epoch (the
    first attempt was one start, so it can't show how much starts differ)."""
    cells = defaultdict(list)
    for name in ("track_b_stream.csv", "track_a_fresh.csv"):
        with open(os.path.join(args.screen, name), newline="") as f:
            for i in csv.DictReader(f):
                if i["arm"] in M3A and i["metric"] == "call_ms" and i["round"] != "0":
                    cells[i["alloc_mode"], i["corpus"], int(i["threads"])].append(math.log(float(i["ms"])))
    rng, runs = random.Random(1), args.runs
    print(f"{len(cells)} cells, {runs} simulated runs, {EPOCHS} epochs of {TIMED} timed rounds")
    print("wider  start sd  runs with every cell passing  widest half-interval (median run)")
    for wider, start in ((1, 0), (1, 0.02), (1.5, 0.02), (1.5, 0.03), (2, 0.03), (1, 0.04), (1, 0.05)):
        ok, widest = 0, []
        moments = {}
        for k, x in cells.items():
            m = statistics.fmean(x)
            y = [math.exp(wider * (v - m)) for v in x]
            mu = statistics.fmean(y)
            moments[k] = statistics.pstdev(y) / mu / math.sqrt(TIMED[k[2]])
        for _ in range(runs):
            good, half = True, 0
            for sd in moments.values():
                s = math.hypot(sd, start)
                z = [math.exp(rng.gauss(0, s) - rng.gauss(0, s)) for _ in range(EPOCHS)]
                st = analyze_qual.geom_mean_ci(z)
                good &= analyze_qual.check_aa_gate(st)
                half = max(half, math.log(st["ci_high"] / st["ci_low"]) / 2)
            ok += good
            widest.append(half)
        print(f"{wider:5}  {start:8}  {ok / runs:28.1%}  {statistics.median(widest):.1%}")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    p = sub.add_parser("run")
    p.add_argument("out")
    p.add_argument("--bin", required=True)
    p.add_argument("--corpora", required=True)
    p.add_argument("--seconds", type=float, required=True)
    p.add_argument("--dry", action="store_true")
    p.add_argument("--no-perf", action="store_true")
    p = sub.add_parser("analyse")
    p.add_argument("out")
    p.add_argument("--dry", action="store_true")
    p = sub.add_parser("power")
    p.add_argument("screen")
    p.add_argument("--runs", type=int, default=400)
    args = ap.parse_args()
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))  # so that a stopped run stops its harness too
    {"run": run, "analyse": analyse, "power": power}[args.cmd](args)


if __name__ == "__main__":
    main()
