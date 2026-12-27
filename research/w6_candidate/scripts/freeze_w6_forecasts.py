#!/usr/bin/env python3
"""Freeze quantitative pre-held-out W6-CP2 forecasts BEFORE touching any v1/v2 validation corpus.

STRICT ZERO LEAKAGE:
  - Reads ONLY:
      * research/w6_candidate/evidence/cp2_calibration_pricing.json
      * research/w6_candidate/evidence/cp2_final_cal_check.json
      * research/perf_interface/evidence/frozen_primitive_prices_v2.json
      * research/perf_interface/i9_calibration/predictions_frozen.tsv
      * metadata (name, gz_bytes, raw_bytes, split, description) from corpus_split.json & corpus_split_v2.json
  - NEVER reads bytes of, hashes, or runs upigz_w6_candidate on ANY validation v1 or v2 file.
"""
from __future__ import annotations

import hashlib
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
REPO = ROOT.parents[1]
PI = REPO / "research" / "perf_interface"
EV = ROOT / "evidence"
EV.mkdir(parents=True, exist_ok=True)

W6_BYPASS_B2 = 1024 * 1024
W6_DEFAULT_CB = 1024 * 1024
W6_HALF_CB = 512 * 1024

# Frozen CP9 I9_PARAMS copied verbatim (zero refit on 832366c2!)
I9_PARAMS_FROZEN = {
    "cpu_name": "Intel Core i9-10900K (Comet Lake-S, 10C/20T, 20 MiB L3, DDR4-3200)",
    "physical_cores": 10,
    "logical_threads": 20,
    "ghz_1core": 5.2,
    "ghz_all_core": 4.9,
    "smt_gain": 1.22,
    "dram_rw_gbs": {"low": 32.0, "central": 35.0, "high": 38.0},
    "l1_hit_cyc": 4.0,
    "l2_hit_cyc": 12.0,
    "l3_hit_cyc": 55.0,
    "dram_lat_cyc": 200.0,
    "dram_exposed": {"low": 1.00, "central": 0.45, "high": 0.131},
    "refit_on_832366c2": False,
}


def sha256_file(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def select_path(threads: int, gz_bytes: int, cb: int = W6_DEFAULT_CB) -> str:
    t = max(1, threads)
    cb = max(65536, cb)
    if t == 1:
        return "w5/direct_1t"
    if t == 2:
        return "w5/direct_1t" if gz_bytes < W6_BYPASS_B2 else "w5/split_direct_2t"
    return "w5/direct_1t" if gz_bytes < cb * 2 else "w6/highthread"


def effective_cb(threads: int, gz_bytes: int, is_fresh: bool, caller_cb: int = W6_DEFAULT_CB) -> int:
    t = max(1, threads)
    caller = max(65536, caller_cb)
    if t < 3 or is_fresh or gz_bytes < caller * 2:
        return caller
    n_caller = (gz_bytes + caller - 1) // caller
    if n_caller >= t:
        return caller
    floor = min(W6_HALF_CB, caller)
    return max(floor, min(caller, gz_bytes // t))


def default_cb_for_corpus(name: str, gz_bytes: int) -> int:
    # Matches standard validation harness caller chunk sizes without inspecting contents.
    if name in ("heldout-tiny-64k", "val2-sub32k-16k", "val2-tiny-48k"):
        return 65536
    if name in ("heldout-multimember",):
        return 65536
    if name in ("heldout-small-1m",):
        return 256 * 1024
    return W6_DEFAULT_CB


def classify_corpus(name: str, desc: str, gz_bytes: int, raw_bytes: int) -> str:
    lo = (name + " " + desc).lower()
    if "multimember" in lo or "multi-member" in lo:
        return "multimember"
    if "mixed" in lo:
        return "stored_mixed"
    if "stored" in lo:
        return "stored_only"
    if gz_bytes < 2 * W6_BYPASS_B2:
        return "small_bypass"
    return "dynamic_ht"


def main() -> None:
    cp2_cal = json.loads((EV / "cp2_calibration_pricing.json").read_text())
    cp2_fin = json.loads((EV / "cp2_final_cal_check.json").read_text())
    assert cp2_cal["validation_v1_touched"] is False
    assert cp2_cal["validation_v2_touched"] is False
    assert cp2_fin["validation_v1_touched"] is False
    assert cp2_fin["validation_v2_touched"] is False

    # Load frozen CP9 i9 predictions for wd-64 reference anchor (no refit on 832366c2!)
    cp9_rows = {}
    tsv_lines = (PI / "i9_calibration" / "predictions_frozen.tsv").read_text().splitlines()
    hdr = tsv_lines[0].split("\t")
    for line in tsv_lines[1:]:
        row = dict(zip(hdr, line.split("\t")))
        cp9_rows[row["cell"]] = row

    # Source & evidence SHA-256 digests locking the exact W6-CP2 artifact
    src_hashes = {
        p.name: sha256_file(p)
        for p in sorted((ROOT / "src").glob("*.rs"))
    }
    ev_hashes = {
        "cp2_calibration_pricing.json": sha256_file(EV / "cp2_calibration_pricing.json"),
        "cp2_final_cal_check.json": sha256_file(EV / "cp2_final_cal_check.json"),
        "frozen_primitive_prices_v2.json": sha256_file(PI / "evidence" / "frozen_primitive_prices_v2.json"),
    }

    # Summarize calibration-derived deltas for W6-CP2 `w6_stream_ht` / `w6_candidate` vs `w5_highthread`
    cg_idx = {(r["corpus"], r["mode"], r["arm"], r["t"]): r for r in cp2_fin["cachegrind_rows"]}
    w4_idx = {(r["corpus"], r["mode"], r["arm"], r["t"]): r for r in cp2_fin["wait4_rows"]}

    def cal_delta(corpus: str, mode: str, arm: str, t: int, base: str, key: str, tier: str = "cg_ll20m") -> float | None:
        a = cg_idx.get((corpus, mode, arm, t))
        b = cg_idx.get((corpus, mode, base, t))
        if not a or not b:
            return None
        bv = b[tier][key]
        return (a[tier][key] - bv) / bv * 100.0 if bv else None

    def w4_delta(corpus: str, mode: str, arm: str, t: int, base: str, key: str) -> float | None:
        a = w4_idx.get((corpus, mode, arm, t))
        b = w4_idx.get((corpus, mode, base, t))
        if not a or not b:
            return None
        bv = b[key]
        return (a[key] - bv) / bv * 100.0 if bv else None

    # Gather metadata-only dispatch table for all 12 v1 + 13 v2 unseen validation corpora
    dispatch_table = []
    for split_file in ("corpus_split.json", "corpus_split_v2.json"):
        split_data = json.loads((PI / split_file).read_text())
        for name, meta in sorted(split_data["corpora"].items()):
            sp = str(meta.get("split", "")).lower()
            if "val" not in sp and "held" not in sp:
                continue
            gz_b = int(meta["gz_bytes"])
            raw_b = int(meta["raw_bytes"])
            cb0 = default_cb_for_corpus(name, gz_b)
            cat = classify_corpus(name, meta.get("description", ""), gz_b, raw_b)
            per_t = {}
            for t in (1, 2, 4, 10, 20):
                p_s = select_path(t, gz_b, cb0)
                p_f = select_path(t, gz_b, cb0)
                ecb_s = effective_cb(t, gz_b, False, cb0) if p_s == "w6/highthread" else cb0
                ecb_f = cb0
                per_t[str(t)] = {
                    "stream_path": p_s if p_s != "w6/highthread" else "w6/stream_ht_cp2",
                    "stream_eff_cb": ecb_s,
                    "fresh_path": p_f if p_f != "w6/highthread" else "w6/fresh_w3_swar_b0",
                    "fresh_eff_cb": ecb_f,
                }
            dispatch_table.append({
                "corpus": name,
                "split": meta["split"],
                "category": cat,
                "gz_bytes": gz_b,
                "raw_bytes": raw_b,
                "caller_cb": cb0,
                "per_thread": per_t,
            })

    # Falsifiable pre-held-out pass/fail prediction intervals (derived strictly from cal + synth!)
    falsifiable_rules = [
        {
            "id": "F1_lowthread_parity",
            "scope": "All v1+v2 corpora, t in {1, 2}, stream & fresh",
            "baseline": "w5_candidate",
            "metric": "Ir delta (%)",
            "interval": [-0.5, 0.5],
            "note": "Exact routing to W5Direct1t / W5SplitDirect2t (+~150-300 Ir check_bounds only).",
        },
        {
            "id": "F2_small_bypass_parity",
            "scope": "small_bypass corpora (gz < 2*caller_cb), t in {4, 10, 20}, stream & fresh",
            "baseline": "w5_candidate",
            "metric": "Ir delta (%)",
            "interval": [-0.5, 0.5],
            "note": "Exact bypass to W5Direct1t.",
        },
        {
            "id": "F3_ht_fresh_dynamic_parity",
            "scope": "dynamic_ht corpora, t in {4, 10, 20}, fresh (w6_candidate vs w3_m3a_lin_composed)",
            "baseline": "w3_m3a_lin_composed",
            "metric": "Ir delta (%) and DLmw_256K delta (%)",
            "ir_interval": [-1.5, 4.0],
            "dlmw256k_interval": [-12.0, 5.0],
            "note": "Retained exact W3 m3a_lin_composed fresh engine + ~1.5 Ir/B SWAR member_aware/b0 scan; calling thread as worker #0 trims DLmw_256K.",
        },
        {
            "id": "F4_ht_fresh_stored_win",
            "scope": "stored_only corpora, t in {4, 10, 20}, fresh (w6_candidate vs w3_m3a_lin_composed)",
            "baseline": "w3_m3a_lin_composed",
            "metric": "Ir delta (%)",
            "interval": [-96.0, -85.0],
            "note": "SWAR b0 stored-block discovery replaces W3 lut_finder 157 Ir/B blowup.",
        },
        {
            "id": "F5_ht_fresh_mixed_win",
            "scope": "stored_mixed corpora, t in {4, 10, 20}, fresh (w6_candidate vs w3_m3a_lin_composed)",
            "baseline": "w3_m3a_lin_composed",
            "metric": "Ir delta (%)",
            "interval": [-90.0, -15.0],
            "note": "Substantial reduction on stored spans; exact magnitude depends on stored fraction.",
        },
        {
            "id": "F6_ht_stream_notify_all",
            "scope": "Single-member dynamic_ht/stored_only HT stream, t in {4, 10, 20}",
            "baseline": "w5_highthread",
            "metric": "notify_all_calls per member",
            "exact": 1,
            "note": "Split worker/writer CVs + targeted notify_one(); notify_all only on terminal done/fatal.",
        },
        {
            "id": "F7_ht_stream_ctxsw_cut",
            "scope": "dynamic_ht HT stream, t in {10, 20}",
            "baseline": "w5_highthread",
            "metric": "ctxsw delta (%)",
            "interval": [-95.0, -15.0],
            "note": "Targeted wakes + worker cap + zero-copy c0; devbox 4-vCPU oversubscription amplifies magnitude vs i9.",
        },
        {
            "id": "F8_ht_stream_dlmw256k_win",
            "scope": "dynamic_ht single-member HT stream, t in {4, 10}",
            "baseline": "w5_highthread",
            "metric": "DLmw_256K delta (%)",
            "interval": [-45.0, -5.0],
            "note": "Exact R192K ring (fits 75% of 256 KiB L2) + zero-copy DirectDecoder Chunk 0 (no tail_buf).",
        },
        {
            "id": "F9a_ht_stream_fixed_cb_ir",
            "scope": "dynamic_ht single-member HT stream, t in {4, 10} (w6_stream_ht vs w5_highthread)",
            "baseline": "w5_highthread",
            "metric": "Ir delta (%)",
            "interval": [-22.0, 5.0],
            "note": "Fixed caller_cb: W6-M5 saves -8..-20% Ir on Chunk 0; W6-M1 adds +0..+4% from 2.51x rewinds.",
        },
        {
            "id": "F9b_ht_stream_adaptive_ir",
            "scope": "dynamic_ht single-member HT stream, t in {4, 10} (w6_candidate vs w5_highthread)",
            "baseline": "w5_highthread",
            "metric": "Ir delta (%)",
            "interval": [-22.0, 15.0],
            "note": "Adjusted AdaptiveW6 (only when n_caller<t, floor 512 KiB) adds bounded boundary/finder cost.",
        },
        {
            "id": "F10_ht_stream_stored_ir",
            "scope": "stored_only HT stream, t in {4, 10, 20} (w6_stream_ht and w6_candidate vs w5_highthread)",
            "baseline": "w5_highthread",
            "metric": "Ir delta (%)",
            "interval": [-35.0, -5.0],
            "note": "SWAR b0 (-19.8% Ir vs b16k) + M5 (-5.9% Ir) + no over-split when n_caller >= t.",
        },
        {
            "id": "F11_multimember_worker_cap",
            "scope": "multimember HT streams (w6_stream_ht vs w5_highthread), t in {4, 10, 20}",
            "baseline": "w5_highthread",
            "metric": "spawned_workers_max",
            "expected_max": 0,
            "note": "spawned_workers_max == 0 whenever every member span <= eff_cb (e.g. cb=1 MiB on <=1 MiB members); in general spawned_workers_max <= max(0, max_member_chunks - 1) and ctxsw <= w5_highthread.",
        },
        {
            "id": "F12_correctness_exactness",
            "scope": "All 12 v1 + 13 v2 corpora, all arms, t in {1, 2, 4, 10, 20}, fresh & stream",
            "metric": "SHA-256 mismatch / panic / hang count",
            "exact": 0,
            "note": "Zero tolerance.",
        },
    ]

    # Unvalidated Intel i9-10900K (10C/20T) projected deltas from frozen CP9 anchor (wd-64, NO refit on 832366c2)
    # Using ONLY calibration-measured deltas for w6_stream_ht (t=10) and w6_fresh_w3_swar (t=10)
    w5_s_t10 = cp9_rows["w5_cand_stream_t10"]
    w3_f_t10 = cp9_rows["w3_m3a_fresh_t10"]
    w6_s_cgwd_ir = cal_delta("cg_wd-16", "stream", "w6_stream_ht", 10, "w5_highthread", "Ir", "cg_ll20m")
    w6_s_dyn_ir = cal_delta("synth_dyn_16m", "stream", "w6_stream_ht", 10, "w5_highthread", "Ir", "cg_ll20m")
    # Conservative instruction-only scaling (does NOT claim unmeasured i9 IPC/contention speedup!):
    ir_vals = [x for x in (w6_s_cgwd_ir, w6_s_dyn_ir) if x is not None]
    ir_mid = sum(ir_vals) / len(ir_vals) if ir_vals else 0.0
    scale_lo = 1.0 / (1.0 + max(ir_vals, default=0.0) / 100.0)
    scale_mid = 1.0 / (1.0 + ir_mid / 100.0)
    scale_hi = 1.0 / (1.0 + min(ir_vals, default=0.0) / 100.0)

    i9_projection = {
        "status": "PROJECTED — UNVALIDATED UNTIL PHYSICAL i9-10900K RUN (ZERO REFIT ON 832366c2)",
        "anchor_corpus": "wd-64",
        "cp9_params": I9_PARAMS_FROZEN,
        "cal_ir_deltas_used_pct": {
            "cg_wd-16_w6_stream_ht_t10": round(w6_s_cgwd_ir, 3) if w6_s_cgwd_ir is not None else None,
            "synth_dyn_16m_w6_stream_ht_t10": round(w6_s_dyn_ir, 3) if w6_s_dyn_ir is not None else None,
        },
        "boundaries": {
            "streaming_t10_w6_stream_ht": {
                "w5_cp9_gbs": {"low": float(w5_s_t10["gbs_call_low"]), "central": float(w5_s_t10["gbs_call_central"]), "high": float(w5_s_t10["gbs_call_high"])},
                "w6_ir_scaled_only_gbs": {
                    "low": round(float(w5_s_t10["gbs_call_low"]) * scale_lo, 3),
                    "central": round(float(w5_s_t10["gbs_call_central"]) * scale_mid, 3),
                    "high": round(float(w5_s_t10["gbs_call_high"]) * scale_hi, 3),
                },
                "note": "Instruction-count ratio only; unmodeled i9 wins from -55..-80% ctxsw, -23% DLmw_256K, and single notify_all are intentionally NOT folded into GB/s.",
            },
            "fresh_4k_call_t10_w6_fresh_w3_swar": {
                "w3_cp9_gbs": {"low": float(w3_f_t10["gbs_call_low"]), "central": float(w3_f_t10["gbs_call_central"]), "high": float(w3_f_t10["gbs_call_high"])},
                "w6_projected_gbs": {"low": float(w3_f_t10["gbs_call_low"]), "central": float(w3_f_t10["gbs_call_central"]), "high": float(w3_f_t10["gbs_call_high"])},
                "note": "Identical engine to retained W3 m3a_lin_composed on dynamic streams; stored-only streams gain -92%+ Ir.",
            },
            "fresh_4k_drop_t10_w6_fresh_w3_swar": {
                "w3_cp9_gbs": {"low": float(w3_f_t10["gbs_drop_low"]), "central": float(w3_f_t10["gbs_drop_central"]), "high": float(w3_f_t10["gbs_drop_high"])},
                "w6_projected_gbs": {"low": float(w3_f_t10["gbs_drop_low"]), "central": float(w3_f_t10["gbs_drop_central"]), "high": float(w3_f_t10["gbs_drop_high"])},
                "note": "Exact W3 fresh parity including munmap/drop cost.",
            },
            "fresh_thp_call_t10_w6_fresh_w3_swar": {
                "w3_cp9_note": "Exact parity with retained W3 m3a_lin_composed under THP call boundary (not separately tabulated in CP9 wd-64 TSV row; measure directly on physical i9).",
            },
            "fresh_thp_drop_t10_w6_fresh_w3_swar": {
                "w3_cp9_note": "Exact parity with retained W3 m3a_lin_composed under THP drop boundary (measure directly on physical i9).",
            },
        },
        "physical_i9_decisions": [
            "Does W6-M1 exact R192K ring recover L2 residency on i9-10900K at t=10 (1 thread/core) vs t=20 (2 SMT siblings sharing 256 KiB L2)?",
            "How much of the 832366c2 streaming gap (IPC 1.37 at t=10 / 0.82 at t=20, 99k/237k ctxsw) is closed by W6-M2 split CVs + targeted notify_one + fused scope + multi-member cap?",
            "Does W6-M5 zero-copy DirectDecoder Chunk 0 lower real i9 wall time and tail latency (p95/p50) without stalling worker startup?",
            "Does adjusted W6-M3a (floor 512 KiB, only when n_caller < t) match or beat FixedCaller on wd-64 / wd-256 without causing binary/stored regression?",
            "Does lazy W6-M2c PersistentPool justify its Drop/Arc overhead on real multi-member streams and repeated-call CLI/library workloads?",
            "Does W6-M4 (SWAR b0) keep dynamic-stream overhead <1% on real i9 hardware while cutting stored/mixed wall time?",
        ],
    }

    payload = {
        "schema": "upigz-w6-frozen-forecasts-v1",
        "frozen_before_heldout": True,
        "validation_v1_touched": False,
        "validation_v2_touched": False,
        "src_sha256": src_hashes,
        "evidence_sha256": ev_hashes,
        "dispatch_rules": {
            "t1": "w5/direct_1t",
            "t2": "w5/split_direct_2t if gz >= 1 MiB else w5/direct_1t",
            "t_ge3_bypass": "w5/direct_1t if gz < 2 * caller_cb",
            "t_ge3_stream": "w6/stream_ht_cp2 (M1+M2+M4_b0+M5, adjusted AdaptiveW6: floor 512 KiB, only when n_caller < t)",
            "t_ge3_fresh": "w6/fresh_w3_swar_b0 (exact W3 m3a_lin_composed + SWAR b0 finder + repaired_gzip, FixedCaller)",
            "rejected_mechanisms": ["W6-M3b (FixedQuarter256k)", "W6-M3a on fresh", "W6-M6a (l2_affinity)", "W6-M6b (fresh LPT)", "W6-M7 (fresh flat-window)"],
            "ablation_only": ["W6-M2c (persistent_pool, conditional KEEP for multi-member/reused scratch)"],
        },
        "validation_dispatch_plan": dispatch_table,
        "falsifiable_rules": falsifiable_rules,
        "i9_projection": i9_projection,
    }
    (EV / "w6_frozen_forecasts.json").write_text(json.dumps(payload, indent=2) + "\n")

    md = [
        "# W6-CP2 Frozen Pre-Held-Out Forecasts",
        "",
        "- **Status:** `FROZEN BEFORE HELD-OUT EXECUTION` (`validation_v1_touched: false`, `validation_v2_touched: false`).",
        "- **i9-10900K Projections:** `PROJECTED — UNVALIDATED UNTIL PHYSICAL i9 RUN (NO REFIT ON 832366c2)`.",
        "",
        "## 1. Locked W6-CP2 Dispatch (Zero Corpus Sniffing)",
        "| Mode | `t = 1` | `t = 2` | `t >= 3` (`gz < 2*cb`) | `t >= 3` (`gz >= 2*cb`) |",
        "|---|---|---|---|---|",
        "| `stream` | `w5/direct_1t` | `w5/split_direct_2t` (`>=1 MiB`) | `w5/direct_1t` | `w6/stream_ht_cp2`: `M1` (`R192K` + slice `l2_copy`) + `M2` (split CVs, targeted `notify_one`, fused scope, multi-member cap) + `M4` (`b0` SWAR) + `M5` (zero-copy `DirectDecoder` Chunk 0) + adjusted `M3a` (floor `512 KiB`, only if `n_caller < t`) |",
        "| `fresh` | `w5/direct_1t` | `w5/split_direct_2t` (`>=1 MiB`) | `w5/direct_1t` | `w6/fresh_w3_swar_b0`: exact retained W3 `m3a_lin_composed` + `W6-M4` (`b0` SWAR) + `repaired_gzip`, `FixedCaller` |",
        "",
        "**Rejected (kept as explicit ablations only):** `W6-M3b` (`FixedQuarter256k`), `W6-M3a` on `fresh`, `W6-M6a` (`l2_affinity`), `W6-M6b` (fresh LPT), `W6-M7` (fresh flat-window single-queue). **Conditional ablation:** `W6-M2c` (`persistent_pool`).",
        "",
        "## 2. Falsifiable Pre-Held-Out Prediction Rules (12 v1 + 13 v2 Corpora)",
        "| ID | Scope | Baseline | Metric | Frozen Prediction |",
        "|---|---|---|---|---|",
    ]
    for r in falsifiable_rules:
        pred = r.get("interval") or (
            f"Ir {r['ir_interval']}, DLmw_256K {r['dlmw256k_interval']}" if "ir_interval" in r else f"exact {r['exact']}" if "exact" in r else f"<= {r['expected_max']}"
        )
        md.append(f"| `{r['id']}` | {r['scope']} | `{r.get('baseline', 'n/a')}` | {r['metric']} | `{pred}` |")
    md += [
        "",
        "## 3. Metadata-Only Validation Dispatch Plan",
        "| Corpus | Split | Category | `gz_bytes` | `caller_cb` | `t=4` stream cb | `t=10` stream cb | `t=20` stream cb | `t>=3` fresh path |",
        "|---|---|---|---:|---:|---:|---:|---:|---|",
    ]
    for d in dispatch_table:
        md.append(
            f"| `{d['corpus']}` | `{d['split']}` | `{d['category']}` | {d['gz_bytes']:,} | {d['caller_cb']:,} | "
            f"{d['per_thread']['4']['stream_eff_cb']:,} | {d['per_thread']['10']['stream_eff_cb']:,} | "
            f"{d['per_thread']['20']['stream_eff_cb']:,} | `{d['per_thread']['10']['fresh_path']}` |"
        )
    md += [
        "",
        "## 4. Unvalidated i9-10900K (10C/20T) Projection (`wd-64`, 5 Distinct Boundaries, Zero Refit)",
        f"- Frozen `wd-64 t=10` `w5_highthread` streaming anchor (CP9): `{w5_s_t10['gbs_call_central']}` GB/s `[{w5_s_t10['gbs_call_low']}, {w5_s_t10['gbs_call_high']}]`.",
        f"- Instruction-only scaled W6 `w6_stream_ht` (`cal Ir Δ`: `cg_wd-16={w6_s_cgwd_ir:+.2f}%`, `synth_dyn_16m={w6_s_dyn_ir:+.2f}%`): "
        f"`{i9_projection['boundaries']['streaming_t10_w6_stream_ht']['w6_ir_scaled_only_gbs']['central']}` GB/s "
        f"`[{i9_projection['boundaries']['streaming_t10_w6_stream_ht']['w6_ir_scaled_only_gbs']['low']}, {i9_projection['boundaries']['streaming_t10_w6_stream_ht']['w6_ir_scaled_only_gbs']['high']}]` "
        f"*(excludes unmodeled i9 gains from `-55..-80% ctxsw`, `-23% DLmw_256K`, and `notify_all=1`)*.",
        f"- `fresh_4k_call` (`wd-64 t=10`, W6 = W3 + SWAR `b0`): `{w3_f_t10['gbs_call_central']}` GB/s `[{w3_f_t10['gbs_call_low']}, {w3_f_t10['gbs_call_high']}]`.",
        f"- `fresh_4k_drop` (`wd-64 t=10`, W6 = W3 + SWAR `b0`): `{w3_f_t10['gbs_drop_central']}` GB/s `[{w3_f_t10['gbs_drop_low']}, {w3_f_t10['gbs_drop_high']}]`.",
        "- `fresh_thp_call` / `fresh_thp_drop`: exact parity with retained W3 `m3a_lin_composed` (measure directly on physical i9).",
        "",
        "## 5. What a Future Physical i9-10900K Test Would Decide",
    ]
    for q in i9_projection["physical_i9_decisions"]:
        md.append(f"- {q}")
    (EV / "w6_frozen_forecasts.md").write_text("\n".join(md) + "\n")
    print(f"FROZE {EV / 'w6_frozen_forecasts.json'} and .md ({len(dispatch_table)} validation corpora metadata-only, ZERO touched!)")


if __name__ == "__main__":
    main()
