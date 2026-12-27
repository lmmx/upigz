#!/usr/bin/env python3
"""Independent Comet Lake-S i9-10900K TAGE/Skylake-PHR/ITTAGE branch calibration.

Uses the transferred Genson v2.2 branch-predictor & ELF static site machinery
(`lmmx/polars-genson@2ce636d`) on unmodified frozen upigz binaries strictly over
CALIBRATION-ONLY corpora (`source-small.tar.gz`, `cal_wd-2.json.gz`).

STRICT INDEPENDENCE:
  - ZERO Genson Haswell VM hardware prices used (only published Skylake/Comet Lake-S
    architectural priors; physical i9 penalties calibrated via `core_branch_probe_i9.json`).
  - ZERO refit on physical i9 receipts `832366c2` or `269128ff`.
  - Triple zero-leakage guard (`assert_calibration_only_v3`) across v1, v2, and v3 splits.

Outputs:
  - research/perf_interface/evidence/tage_branch_calibration_i9.json
  - research/perf_interface/evidence/tage_branch_calibration_i9.md
"""
from __future__ import annotations

import concurrent.futures
import json
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from price_model_v3 import (
    REF_MASTER_SAFE,
    REF_W3,
    REF_W5,
    REF_W6,
    assert_calibration_only_v3,
    sha256_file,
)

EV = ROOT / "evidence"
CORP = Path("/home/antigravity/upigz-perf-corpora")
DISTILLATE = ROOT / "distillate" / "target" / "release" / "upigz_distillate"
OUT_JSON = EV / "tage_branch_calibration_i9.json"
OUT_MD = EV / "tage_branch_calibration_i9.md"

# Published Intel Skylake / Comet Lake-S (i9-10900K) architectural priors
# (Agner Fog / Intel Optimization Manual; NOT Genson Haswell VM prices!)
SKYLAKE_ARCH_PRIORS = {
    "microarch": "Intel Comet Lake-S (Skylake derivative, i9-10900K)",
    "source": "Published Skylake/Comet Lake-S architectural bounds (zero Genson VM prices, zero i9 refit)",
    "cond_mispredict_cyc": {"low": 19.0, "central": 16.0, "high": 14.0},
    "ind_mispredict_cyc": {"low": 21.0, "central": 18.0, "high": 16.0},
    "fe_uop_width_fused": 4.0,
    "fe_taken_branch_cyc": 0.5,
    "skl150_lsd_note": "LSD disabled on Skylake/Comet Lake-S microcode (SKL150); use 4-wide fused DSB/MITE model.",
    "physical_recalibration_formula": {
        "cond_penalty_cyc": "(hw_cyc_per_iter(br_prng50) - base_cyc(br_prng50)) / hsw_cond_miss_per_iter(br_prng50)",
        "ind_penalty_cyc": "(hw_cyc_per_iter(ind_prng8) - base_cyc(ind_prng8)) / ittage_ind_miss_per_iter(ind_prng8)",
        "source_file_when_run": "core_branch_probe_i9.json (from i9_calibration/run_i9_cal.sh Step 1b)",
    },
}


def run_lackey_branch_sim(binary: Path, cmd_args: list[str], sym: str | None = None, timeout_s: float = 120.0) -> dict:
    p1 = subprocess.Popen(
        ["valgrind", "--vex-guest-chase=no", "--tool=lackey", "--trace-mem=yes", str(binary)] + cmd_args,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
    )
    bs_cmd = [str(DISTILLATE), "branch-sim", "--binary", str(binary)]
    if sym:
        bs_cmd += ["--sym", sym]
    p2 = subprocess.Popen(bs_cmd, stdin=p1.stderr, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    assert p1.stderr is not None
    p1.stderr.close()
    try:
        out, err = p2.communicate(timeout=timeout_s)
        p1.wait(timeout=30)
    except subprocess.TimeoutExpired:
        p1.kill()
        p2.kill()
        raise
    if p2.returncode != 0:
        raise RuntimeError(f"branch-sim failed rc={p2.returncode}: {err[:400]}")
    for line in reversed(out.strip().splitlines()):
        if line.startswith("{"):
            return json.loads(line)
    raise RuntimeError(f"no JSON output from branch-sim: {out[:200]} {err[:200]}")


def summarize_ratios(d: dict) -> dict:
    cond_e = max(1, d["cond_exec"])
    ind_e = max(0, d["ind_exec"])
    insns = max(1, d["insns_in_text"])
    toy_tot = d["toy_cond_miss"] + d["toy_ind_miss"]
    hsw_tot = d["hsw_cond_miss"] + d["ittage_ind_miss"] + d["rsb_ret_miss"]
    tage_tot = d["tage_cond_miss"] + d["ittage_ind_miss"] + d["rsb_ret_miss"]
    return {
        "slide_ready": d["slide_ready"],
        "slide_source": d.get("slide_source"),
        "pie_slide": d.get("pie_slide"),
        "insns_in_text": d["insns_in_text"],
        "insns_ext": d.get("insns_ext", 0),
        "cond_exec": d["cond_exec"],
        "ind_exec": ind_e,
        "call_exec": d["call_exec"],
        "ret_exec": d["ret_exec"],
        "hsw_cond_miss": d["hsw_cond_miss"],
        "tage_cond_miss": d["tage_cond_miss"],
        "toy_cond_miss": d["toy_cond_miss"],
        "ittage_ind_miss": d["ittage_ind_miss"],
        "toy_ind_miss": d["toy_ind_miss"],
        "rsb_ret_miss": d["rsb_ret_miss"],
        "fused_pairs": d["fused_pairs"],
        "total_taken": d["total_taken"],
        "hsw_cond_rate_pct": round(100.0 * d["hsw_cond_miss"] / cond_e, 3),
        "tage_cond_rate_pct": round(100.0 * d["tage_cond_miss"] / cond_e, 3),
        "toy_cond_rate_pct": round(100.0 * d["toy_cond_miss"] / cond_e, 3),
        "skylake_phr_over_toy": round(hsw_tot / max(1, toy_tot), 4),
        "tage_over_toy": round(tage_tot / max(1, toy_tot), 4),
        "fused_per_insn": round(d["fused_pairs"] / insns, 4),
        "taken_per_insn": round(d["total_taken"] / insns, 4),
        "ind_share_of_hsw_miss": round(d["ittage_ind_miss"] / max(1, hsw_tot), 4),
    }


def main() -> int:
    split_v1 = json.loads((ROOT / "corpus_split.json").read_text())
    split_v2 = json.loads((ROOT / "corpus_split_v2.json").read_text())
    split_v3 = json.loads((ROOT / "corpus_split_v3.json").read_text())

    cal_corpora = [("source-small", 65536), ("cal_wd-2", 131072)]
    names = [c for c, _ in cal_corpora]
    gz_shas = {n: sha256_file(CORP / split_v1["corpora"][n]["filename"]) for n in names}
    raw_shas = {n: split_v1["corpora"][n]["raw_sha256"] for n in names if split_v1["corpora"][n].get("raw_sha256")}
    assert_calibration_only_v3(names, split_v1, split_v2, split_v3, gz_shas, raw_shas)

    # 1. Verify predictor archetypes on upigz_distillate core-branch-probe
    print("=== Phase 1: Verifying TAGE / Skylake-186b-PHR / ITTAGE predictor archetypes ===")
    archetypes = [
        ("br_periodic16", "probe_cond_loop", 20000),
        ("br_prng50", "probe_cond_loop", 20000),
        ("ind_fsm16", "probe_ind_loop", 20000),
        ("ind_prng8", "probe_ind_loop", 20000),
        ("loop_periodic8", "probe_short_loop_scan", 20000),
    ]
    def run_arch(spec):
        k, sym, iters = spec
        d = run_lackey_branch_sim(DISTILLATE, ["core-branch-probe", "--only", k, "--iters", str(iters)], sym=sym, timeout_s=90.0)
        return k, summarize_ratios(d)

    with concurrent.futures.ThreadPoolExecutor(max_workers=4) as ex:
        arch_res = dict(ex.map(run_arch, archetypes))
    for k, r in arch_res.items():
        print(
            f"  [arch] {k:16s} slide={r['slide_source']:14s} hsw={r['hsw_cond_rate_pct']:5.2f}% "
            f"tage={r['tage_cond_rate_pct']:5.2f}% toy={r['toy_cond_rate_pct']:5.2f}% "
            f"itt={r['ittage_ind_miss']:5d} toy_ind={r['toy_ind_miss']:5d}"
        )

    # 2. Measure unmodified frozen upigz decoders on calibration-only corpora
    print("=== Phase 2: Tracing unmodified frozen upigz decoders (calibration-only) ===")
    arm_specs = [
        ("master_fast_u8", REF_MASTER_SAFE, lambda p, cb: ["zcat", str(p), "1", "1024"]),
        ("w3_m3a_lin_composed", REF_W3, lambda p, cb: ["cg", "stream", "m3a_lin_composed", str(p), str(cb), "1"]),
        ("w3_m0_branchless_composed", REF_W3, lambda p, cb: ["cg", "stream", "m0_branchless_composed", str(p), str(cb), "1"]),
        ("w5_direct_1t", REF_W5, lambda p, cb: ["cg", "stream", "w5_direct_1t", str(p), str(cb), "1"]),
        ("w5_highthread", REF_W5, lambda p, cb: ["cg", "stream", "w5_highthread", str(p), str(cb), "1"]),
        ("w6_stream_ht", REF_W6, lambda p, cb: ["cg", "stream", "w6_stream_ht", str(p), str(cb), "1"]),
        ("w6_fresh_w3_swar", REF_W6, lambda p, cb: ["cg", "fresh", "w6_fresh_w3_swar", str(p), str(cb), "1"]),
    ]

    jobs = []
    for cname, cb in cal_corpora:
        path = CORP / split_v1["corpora"][cname]["filename"]
        for fam, binary, mk_args in arm_specs:
            jobs.append((cname, cb, fam, binary, mk_args(path, cb)))

    def run_dec(job):
        cname, cb, fam, binary, args = job
        t0 = time.monotonic()
        raw = run_lackey_branch_sim(binary, args, sym=None, timeout_s=240.0)
        sr = summarize_ratios(raw)
        sr["elapsed_s"] = round(time.monotonic() - t0, 2)
        sr["corpus"] = cname
        sr["chunk_bytes"] = cb
        sr["arm_family"] = fam
        return sr

    with concurrent.futures.ThreadPoolExecutor(max_workers=4) as ex:
        dec_rows = list(ex.map(run_dec, jobs))

    for r in dec_rows:
        assert r["slide_ready"] and r["insns_in_text"] > 0, f"PIE auto-slide failed for {r}"
        print(
            f"  [dec] {r['corpus']:12s} {r['arm_family']:26s} "
            f"hsw/toy={r['skylake_phr_over_toy']:.3f} tage/toy={r['tage_over_toy']:.3f} "
            f"fused={r['fused_per_insn']:.3f} taken={r['taken_per_insn']:.3f} ({r['elapsed_s']:.1f}s)"
        )

    # Aggregate per-arm-family ratios across calibration corpora (geometric/arithmetic mean)
    by_fam: dict[str, dict] = {}
    for fam, _, _ in arm_specs:
        sub = [r for r in dec_rows if r["arm_family"] == fam]
        mean_hsw_toy = sum(r["skylake_phr_over_toy"] for r in sub) / len(sub)
        mean_tage_toy = sum(r["tage_over_toy"] for r in sub) / len(sub)
        mean_fused = sum(r["fused_per_insn"] for r in sub) / len(sub)
        mean_taken = sum(r["taken_per_insn"] for r in sub) / len(sub)
        mean_ind_share = sum(r["ind_share_of_hsw_miss"] for r in sub) / len(sub)
        by_fam[fam] = {
            "skylake_phr_over_toy": round(mean_hsw_toy, 4),
            "tage_over_toy": round(mean_tage_toy, 4),
            "fused_per_insn": round(mean_fused, 4),
            "taken_per_insn": round(mean_taken, 4),
            "ind_share_of_hsw_miss": round(mean_ind_share, 4),
            "n_cal_corpora": len(sub),
            "per_corpus": {r["corpus"]: r for r in sub},
        }

    # Inherit ratios for sibling families not directly traced at t=1
    inherited = {
        "w5_highthread_fresh": "w5_highthread",
        "w5_highthread_barrier": "w5_highthread",
        "w5_split_direct_2t": "w5_direct_1t",
        "w5_split_direct_2t_barrier": "w5_direct_1t",
        "w5_decoupled_spsc_2t": "w5_direct_1t",
        "w3_fast_bce_direct": "w5_direct_1t",
        "w3_m3a_lin_base": "w3_m3a_lin_composed",
        "w3_m1_lin_composed": "w3_m3a_lin_composed",
        "w3_m0_master": "w3_m0_branchless_composed",
    }
    for child, parent in inherited.items():
        by_fam[child] = {
            "skylake_phr_over_toy": by_fam[parent]["skylake_phr_over_toy"],
            "tage_over_toy": by_fam[parent]["tage_over_toy"],
            "fused_per_insn": by_fam[parent]["fused_per_insn"],
            "taken_per_insn": by_fam[parent]["taken_per_insn"],
            "ind_share_of_hsw_miss": by_fam[parent]["ind_share_of_hsw_miss"],
            "inherited_from": parent,
        }

    payload = {
        "schema": "upigz-tage-branch-calibration-i9-v1",
        "source_commit_genson": "2ce636d135f2f4e8dfb42c176644155af364873b",
        "genson_vm_prices_used": False,
        "calibration_only": True,
        "validation_v1_touched": False,
        "validation_v2_touched": False,
        "validation_v3_touched": False,
        "refit_on_832366c2": False,
        "refit_on_269128ff": False,
        "calibration_corpora": names,
        "skylake_arch_priors": SKYLAKE_ARCH_PRIORS,
        "archetype_verification": arch_res,
        "arm_family_ratios": by_fam,
        "raw_decoder_traces": dec_rows,
    }
    OUT_JSON.write_text(json.dumps(payload, indent=2) + "\n")

    md = [
        "# Independent Comet Lake-S i9-10900K TAGE / Skylake-PHR / ITTAGE Calibration",
        "",
        "- **Transferred machinery:** `lmmx/polars-genson@2ce636d135f2f4e8dfb42c176644155af364873b` (`branch.rs`, `branch_trace.rs`, single-thread `core_branch_probe.rs`).",
        "- **Strict independence:** `genson_vm_prices_used=false`, `refit_on_832366c2=false`, `refit_on_269128ff=false`, calibration-only (`source-small`, `cal_wd-2`).",
        "- **Skylake/Comet Lake-S architectural priors:** `cond_mispredict_cyc={low:19.0, central:16.0, high:14.0}`, `ind_mispredict_cyc={low:21.0, central:18.0, high:16.0}`, `fe_uop_width_fused=4.0`, `fe_taken_branch_cyc=0.5` (SKL150 LSD note).",
        "",
        "## 1. Predictor Archetype Verification (`upigz_distillate core-branch-probe` -> `branch-sim`)",
        "",
        "| Kernel | Slide | HSW/SKL PHR cond% | TAGE cond% | Toy cond% | ITTAGE ind miss | Toy ind miss |",
        "|---|---|---:|---:|---:|---:|---:|",
    ]
    for k, r in arch_res.items():
        md.append(
            f"| `{k}` | `{r['slide_source']}` | {r['hsw_cond_rate_pct']:.2f}% | {r['tage_cond_rate_pct']:.2f}% | "
            f"{r['toy_cond_rate_pct']:.2f}% | {r['ittage_ind_miss']} | {r['toy_ind_miss']} |"
        )
    md += [
        "",
        "## 2. Unmodified Frozen upigz Decoders (Calibration-Only)",
        "",
        "| Corpus | Arm Family | `skylake_phr / toy` | `tage / toy` | `fused / insn` | `taken / insn` | `ind share` |",
        "|---|---|---:|---:|---:|---:|---:|",
    ]
    for r in dec_rows:
        md.append(
            f"| `{r['corpus']}` | `{r['arm_family']}` | {r['skylake_phr_over_toy']:.3f} | {r['tage_over_toy']:.3f} | "
            f"{r['fused_per_insn']:.3f} | {r['taken_per_insn']:.3f} | {r['ind_share_of_hsw_miss']:.3f} |"
        )
    md.append("")
    OUT_MD.write_text("\n".join(md))
    print(f"Saved {OUT_JSON} and {OUT_MD}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
