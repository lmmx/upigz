#!/usr/bin/env python3
"""Minimal non-overlapping 22-cell physical qualification grid & precision budget
for `pay_once_fresh` on the i9-10900K, anchored to valid W3 receipt `269128ff`.

Reuses `bench/physical/{panels,power,score}.py` verbatim from the frozen
`ready/bench-i9-w6` tree (`15649f7f`) with zero duplicated CI/simulation code.

Usage:
  python3 -I pay_once_budget.py [--write plan_frozen.json] [--runs 2000]
"""

import argparse
import gzip
import hashlib
import json
import math
import os
import statistics
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
REPO_ROOT = os.path.dirname(os.path.dirname(os.path.dirname(HERE)))
sys.path.insert(0, os.path.join(REPO_ROOT, "bench", "physical"))
sys.dont_write_bytecode = True
import panels  # noqa: E402
import power as base  # noqa: E402
import score  # noqa: E402

CAND = "pay_once_fresh"
M3A = "w3_m3a_lin_composed"
SPLIT2 = "w5_split_direct_2t"
DIRECT1 = "w5_direct_1t"

# Planning stretch & floors (matching W6/W5 physical registration methodology)
WIDER = {"fresh_ht": 1.5, "fresh_2t": 1.5, "fresh_mm": 1.5}
FLOOR = {"fresh_ht": 0.05, "fresh_2t": 0.05, "fresh_mm": 0.06}
MIN_BATCHES = 4  # 96 rounds = 16 balanced cycles minimum per cell (matches #30 floor)
MISS = 0.02  # familywise probability that any A/A interval misses [0.95, 1.05]
BUDGET_SECONDS = 8 * 3600  # 8h recipe cap; verify plan sits well under 3.5h
SEED = 2026122702

# Nearest corpus/thread mapping inside receipt 269128ff (oneshot calloc_4k)
LIKE = {
    "heldout-docs": "binary",
    "mm-lead2b-wd64": "wd-64",
    "mm-10x-wd": "wd-64",
    "mm-bgzf-64k": "binary",
}
THREAD_LIKE = {2: 4}

# Process start + read + hash overhead estimates (ms), matching w6_budget.py
START_MS = {
    "wd-256": 190,
    "wd-64": 150,
    "binary": 135,
    "source": 130,
    "heldout-docs": 145,
    "mm-lead2b-wd64": 150,
    "mm-10x-wd": 150,
    "mm-bgzf-64k": 135,
}

# Conservative runtime multipliers vs M3a's 269128ff api_ms (for wall-time budget ONLY,
# never used as performance claims or verdict thresholds)
TIME_MULT = {
    "wd-256": {"cand": 0.90, "ctrl": 1.00},
    "wd-64": {"cand": 0.90, "ctrl": 1.00},
    "binary": {"cand": 0.90, "ctrl": 1.00},
    "source": {"cand": 1.00, "ctrl": 1.00},
    "heldout-docs": {"cand": 2.20, "ctrl": 2.50},
    "mm-lead2b-wd64": {"cand": 1.00, "ctrl": 2.10},
    "mm-10x-wd": {"cand": 0.30, "ctrl": 4.70},
    "mm-bgzf-64k": {"cand": 0.25, "ctrl": 0.60},  # vs repaired w5_direct_1t
}

CORPORA_FILES = {
    "wd-256": ("wd-256.json.gz", 1024, True),
    "wd-64": ("wd-64.json.gz", 1024, True),
    "binary": ("binary.tar.gz", 256, False),
    "source": ("source.tar.gz", 64, False),
    "heldout-docs": ("heldout-docs.tar.gz", 1024, False),
    "mm-lead2b-wd64": ("mm-lead2b-wd64.gz", 1024, False),
    "mm-10x-wd": ("mm-10x-wd.gz", 1024, False),
    "mm-bgzf-64k": ("mm-bgzf-64k.gz", 1024, False),
}

# 832366c2 overnight quarter-chunk diagnostic ratio for wd-64 256K (t=10/20)
QUARTER_CTRL_NOTE = {
    ("wd-64", 10, 256): 0.06,  # quarter-chunks tail ~6.0%; floor covers
    ("wd-64", 20, 256): 0.05,
}


def grid():
    """Minimal 22-cell non-overlapping grid: (decision, corpus, threads, cand_cb, ctrl, ctrl_t, ctrl_cb)."""
    out = []
    # Decision 1: fresh_ht (14 cells) — ZERO streaming, ZERO stored-block W6 overlap
    for t in (4, 10, 20):
        out.append(("fresh_ht", "wd-256", t, 1024, M3A, t, 1024))
    for t in (4, 10, 20):
        out.append(("fresh_ht", "wd-64", t, 1024, M3A, t, 1024))
    # Explicit quarter-chunk W3 tail controls on wd-64 t=10/20
    for t in (10, 20):
        out.append(("fresh_ht", "wd-64", t, 1024, M3A, t, 256))
    for t in (4, 10, 20):
        out.append(("fresh_ht", "binary", t, 256, M3A, t, 256))
    for t in (4, 10):
        out.append(("fresh_ht", "heldout-docs", t, 1024, M3A, t, 1024))
    out.append(("fresh_ht", "source", 4, 64, M3A, 4, 64))

    # Decision 2: fresh_2t (3 cells) — pay_once vs repaired W5 split_direct_2t AND W3 m3a_lin_composed
    out.append(("fresh_2t", "wd-64", 2, 1024, SPLIT2, 2, 1024))
    out.append(("fresh_2t", "wd-64", 2, 1024, M3A, 2, 1024))
    out.append(("fresh_2t", "wd-256", 2, 1024, SPLIT2, 2, 1024))

    # Decision 3: fresh_mm (5 cells) — multi-member pay-once (not covered by #30, W5, or W6)
    for t in (4, 10):
        out.append(("fresh_mm", "mm-lead2b-wd64", t, 1024, M3A, t, 1024))
    for t in (4, 10):
        out.append(("fresh_mm", "mm-10x-wd", t, 1024, M3A, t, 1024))
    # Strongest non-O(M^2) control for BGZF single-block members is repaired w5_direct_1t
    out.append(("fresh_mm", "mm-bgzf-64k", 4, 1024, DIRECT1, 1, 1024))
    return out


def observed_269128ff(run_dir):
    """{(corpus, threads): (widest M3a log-sd across D/J and api/drop_inc, mean api_ms)}."""
    ms = {}
    for s in score.lines(os.path.join(run_dir, "samples.jsonl")):
        if not s["panel"].startswith("oneshot-calloc_4k-"):
            continue
        if s["arm"].startswith("ctrl"):
            continue
        rest = s["panel"].removeprefix("oneshot-calloc_4k-")
        corpus, threads = rest.rsplit("-", 1)
        key = (corpus, int(threads))
        for metric in ("api", "drop_inc"):
            ms.setdefault(key, {}).setdefault((s["arm"], metric), []).extend(
                score.times([s], metric)
            )
    out = {}
    for k, arms in ms.items():
        widest = max(statistics.stdev([math.log(x) for x in v]) for v in arms.values())
        mean_api = statistics.fmean(arms[("cand-D", "api")])
        out[k] = (widest, mean_api)
    return out


def hash_corpora(corpora_dir):
    meta = {}
    for key, (fname, cb_kib, primary) in CORPORA_FILES.items():
        p = os.path.join(corpora_dir, fname)
        gz = open(p, "rb").read()
        raw = gzip.decompress(gz)
        meta[key] = {
            "file": fname,
            "gz_bytes": len(gz),
            "gz_sha256": hashlib.sha256(gz).hexdigest(),
            "raw_bytes": len(raw),
            "raw_sha256": hashlib.sha256(raw).hexdigest(),
            "default_chunk_kib": cb_kib,
            "primary": primary,
        }
    return meta


def mde_ratio(sd_sample, n_rounds, alpha=0.05, power=0.80):
    """Approximate minimum detectable geometric-mean speedup (1 - exp(-mde)) at 95% CI, 80% power."""
    cycles = n_rounds // panels.CYCLE
    # Paired log difference variance of one cycle mean: (2 * sd^2) / 6 rounds = sd^2 / 3 per layout
    # Across 2 pooled layouts: sd_pooled_cycle = sd / sqrt(6)
    se_cycle = sd_sample / math.sqrt(6.0 * cycles)
    t_a = score.t_at(cycles - 1, alpha / 2.0)
    z_b = 0.84162  # Phi^{-1}(0.80)
    delta_log = (t_a + z_b) * se_cycle
    return 1.0 - math.exp(-delta_log), delta_log


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--run", required=True, help="path to extracted 269128ff run/ directory")
    ap.add_argument(
        "--corpora",
        default=os.path.join(REPO_ROOT, "target", "i9-qual", "corpus"),
        help="directory holding the 8 qualification .gz corpora",
    )
    ap.add_argument("--write", default=None)
    ap.add_argument("--runs", type=int, default=400)
    args = ap.parse_args()

    seen = observed_269128ff(args.run)
    cells = grid()
    # Familywise A/A gate across 2 layouts * 2 metrics (api & drop_inc) = 4 intervals/cell
    # Match w6_budget.py: budget over 2 layouts * 2 metrics = 4 * len(cells)
    n_aa_intervals = len(panels.LAYOUTS) * 2 * len(cells)
    alpha_per = MISS / n_aa_intervals

    plan_panels = []
    sim_spec = []
    total_rounds = 0
    total_seconds = 0.0
    table_rows = []

    print(
        "| # | decision | corpus | t | cand_cb | control | near_sd | plan_sd | batches | rounds | cycles | MDE_80 | est_min |\n"
        "|---:|---|---|---:|---:|---|---:|---:|---:|---:|---:|---:|---:|"
    )
    for idx, (route, corpus, t, cand_cb, ctrl, ctrl_t, ctrl_cb) in enumerate(cells, 1):
        like_c = LIKE.get(corpus, corpus)
        like_t = THREAD_LIKE.get(t, t)
        near_sd, ref_ms = seen[(like_c, like_t)]
        if (corpus, t, ctrl_cb) in QUARTER_CTRL_NOTE:
            near_sd = max(near_sd, QUARTER_CTRL_NOTE[(corpus, t, ctrl_cb)])
        plan_sd = max(FLOOR[route], WIDER[route] * near_sd)

        n_rounds = max(MIN_BATCHES * 24, base.rounds_for(plan_sd, alpha_per, 24))
        batches = n_rounds // 24
        cycles = n_rounds // panels.CYCLE
        tm = TIME_MULT[corpus]
        mean_dec_ms = (2.0 * ref_ms * tm["cand"] + ref_ms * tm["ctrl"]) / 3.0
        # 6 processes per round + 1 discarded round per batch + 2.5 s inter-batch pause
        est_s = (n_rounds + batches) * panels.CYCLE * (START_MS[corpus] + mean_dec_ms) / 1000.0 + 2.5 * batches
        mde_frac, mde_log = mde_ratio(plan_sd, n_rounds)
        total_rounds += n_rounds
        total_seconds += est_s
        sim_spec.extend([(plan_sd, n_rounds)] * 2)  # api and drop_inc

        p_obj = {
            "route": route,
            "mode": "oneshot",
            "how": "calloc_4k",
            "corpus": corpus,
            "threads": t,
            "cand": f"{CAND}:{t}:{cand_cb}",
            "ctrl": f"{ctrl}:{ctrl_t}:{ctrl_cb}",
            "batches": batches,
            "rounds": n_rounds,
            "cycles": cycles,
            "nearest_269128ff_cell": f"{like_c}:{like_t}",
            "nearest_sd": round(near_sd, 5),
            "planned_sd": round(plan_sd, 5),
            "mde_80pct_pooled": round(mde_frac, 4),
            "est_minutes": round(est_s / 60.0, 2),
        }
        plan_panels.append(p_obj)
        table_rows.append(p_obj)
        print(
            f"| {idx} | {route} | {corpus} | {t} | {cand_cb}K | {ctrl}:{ctrl_t}:{ctrl_cb}K "
            f"| {near_sd:.1%} | {plan_sd:.1%} | {batches} | {n_rounds} | {cycles} "
            f"| {mde_frac:.1%} | {est_s/60.0:.1f} |"
        )

    est_hours = total_seconds / 3600.0
    print(
        f"\nTOTAL: {len(cells)} cells, {n_aa_intervals} A/A intervals "
        f"(alpha_per={alpha_per:.6f}), {total_rounds} rounds, "
        f"{total_rounds * panels.CYCLE} timed processes, est {est_hours:.2f} hours"
    )

    stress_rows = []
    print(
        f"\nMonte Carlo stress test ({args.runs} simulated runs, seed=default):\n"
        "| spread_mult | batch_shared | copy_drift | all_aa_pass |\n"
        "|---:|---:|---:|---:|"
    )
    for mult, shared, drift in (
        (0.8, 0.0, 0.0),
        (1.0, 0.0, 0.0),
        (1.0, 0.02, 0.0),
        (1.0, 0.05, 0.0),
        (1.0, 0.0, 0.01),
        (1.0, 0.0, 0.02),
        (1.15, 0.0, 0.0),
        (1.25, 0.0, 0.0),
        (1.5, 0.0, 0.0),
    ):
        ok = base.simulate([(mult * sd, n) for sd, n in sim_spec], args.runs, shared, drift)
        stress_rows.append(
            {
                "spread_mult": mult,
                "batch_shared_sd": shared,
                "copy_drift_sd": drift,
                "all_aa_pass_rate": round(ok, 4),
            }
        )
        print(f"| {mult:g}x | {shared:.0%} | {drift:.0%} | {ok:.1%} |")

    if args.write:
        out = {
            "schema": "upigz-pay-once-qualification-plan-v1",
            "status": "FROZEN_PRE_PHYSICAL_DATA_NOT_QUEUED_NOT_DISPATCHED",
            "question": (
                "On the i9-10900K with unrestricted threads and fresh calloc_4k output, "
                "does pay_once_fresh beat the strongest qualified W3/W5 controls (including "
                "quarter-chunk W3 on wd-64 t=10/20) separately on api, drop_inc, minflt, "
                "VmHWM, and p95/p50 tail, without overlapping bench-i9-w6 or bench-i9-w5?"
            ),
            "anchor_receipt": "269128ff8ae104b124a3a3f95a8ef0bd325a778e",
            "anchor_receipt_tarball_sha256": "e6d4211c82f41ce98888ceb7feb024452567195262de4670c747b8ff332007fb",
            "w3_tree": "8214dcd680ab678a146ca40c05cb01e6cdfd2cc3",
            "w5_repaired_tree": "2489e911ca014cb21ed9cf23f42ccc74ce19f220",
            "w6_running_tree": "e01e3cb34bc0a8c3971bcacab17685fa069718ba",
            "seed": SEED,
            "rounds_per_batch": 24,
            "prespin_ms": 100,
            "wait_seconds": 3600,
            "budget_seconds": BUDGET_SECONDS,
            "aa_miss_target_familywise": MISS,
            "aa_intervals_total": n_aa_intervals,
            "total_cells": len(cells),
            "total_rounds": total_rounds,
            "total_timed_processes": total_rounds * panels.CYCLE,
            "est_hours": round(est_hours, 2),
            "corpora": hash_corpora(args.corpora),
            "panels": plan_panels,
            "monte_carlo_stress": stress_rows,
        }
        with open(args.write, "w") as f:
            json.dump(out, f, indent=2)
            f.write("\n")
        print(f"\nWrote {args.write}")


if __name__ == "__main__":
    main()
