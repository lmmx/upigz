#!/usr/bin/env python3
"""Held-out validation of frozen cost model v3 against unseen `validation_v3` corpora.

Measures all 10 disjoint `validation_v3` corpora with dual-geometry Cachegrind
(`--cache-sim=yes --branch-sim=yes`, LL=256K & LL=20M) across master, w3, w5, and w6,
and compares against `frozen_primitive_prices_v3.json` WITHOUT any refitting.

Reports:
  - OOS-v3 MAPE across all 4 independent vectors (`Ir`, `Bcm`, `L2m_256K`, `DLm_20M`)
    broken down by bucket (standard dynamic, stored/mixed, multi-member, BGZF-64m, tiny/sub16k).
  - Genuine mechanism deltas:
      * W3 -> W5 (`direct_1t`, `split_direct_2t`, `highthread` 6A)
      * W5 -> W6 (`W6-M1` 192K ring, `W6-M4(b0)` SWAR stored finder, `W6-M5` direct chunk-0)
      * `m0_branchless_composed` -> `m3a_lin_composed` (`DLm_20M` reduction)
  - Honest handling of `val3-bgzf-64m.gz` (frozen `08209bd1` / `cc8d2643` / `w3` predate
    the `15649f7f` BGZF `header_ok` O(M^2) fix; uses bounded timeout & records honestly).

Outputs:
  - research/perf_interface/evidence/validation_deltas_v3.json
  - research/perf_interface/evidence/validation_deltas_v3.tsv
"""
from __future__ import annotations

import concurrent.futures
import json
import subprocess
import sys
import tempfile
import time
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parent
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from price_model_v3 import (
    LL_20M,
    LL_256K,
    METRICS,
    REF_MASTER_SAFE,
    REF_W3,
    REF_W5,
    REF_W6,
    W5_BYPASS_B2_BYTES,
    get_cost_ops_full,
    parse_cg_file,
    predict_vec,
    subtract_cg_dual,
)

EV = ROOT / "evidence"
PRICES_V3 = EV / "frozen_primitive_prices_v3.json"
SPLIT_V3 = ROOT / "corpus_split_v3.json"
OUT_JSON = EV / "validation_deltas_v3.json"
OUT_TSV = EV / "validation_deltas_v3.tsv"


def run_cg_single_to(cmd: list[str], ll: str, timeout_s: float) -> dict[str, int]:
    with tempfile.TemporaryDirectory() as td:
        cg_out = Path(td) / "cg.out"
        full = [
            "valgrind", "--tool=cachegrind",
            "--I1=32768,8,64", "--D1=32768,8,64", f"--LL={ll}",
            "--cache-sim=yes", "--branch-sim=yes",
            f"--cachegrind-out-file={cg_out}",
        ] + cmd
        subprocess.run(full, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True, timeout=timeout_s)
        return parse_cg_file(cg_out.read_text())


def run_cg_dual_to(cmd: list[str], timeout_s: float = 120.0) -> dict[str, int]:
    r20 = run_cg_single_to(cmd, LL_20M, timeout_s)
    r256 = run_cg_single_to(cmd, LL_256K, timeout_s)
    return {"Ir": r20["Ir"], "Bcm": r20["Bcm"], "L2m_256K": r256["DLm"], "DLm_20M": r20["DLm"]}


def resolve_candidate_family(cand: str, threads: int, gz_bytes: int, cb: int, mode: str) -> str:
    if threads == 1:
        return "w5_direct_1t"
    if threads == 2:
        return "w5_direct_1t" if gz_bytes < W5_BYPASS_B2_BYTES else "w5_split_direct_2t"
    if gz_bytes < cb * 2:
        return "w5_direct_1t"
    if cand == "w6_candidate":
        return "w6_fresh_w3_swar" if mode == "fresh" else "w6_stream_ht"
    return "w3_m3a_lin_composed" if mode == "fresh" else "w5_highthread"


def main() -> int:
    split_v3 = json.loads(SPLIT_V3.read_text())
    prices = json.loads(PRICES_V3.read_text())
    v3_dir = Path(split_v3["dir"])
    master_base = prices["measured_primitives"]["tiny_1b_startup_cg"]["master"]

    # Precompute `none` baselines for w3/w5/w6 on all 10 v3 corpora
    none_cache: dict[tuple[str, str], dict[str, int]] = {}
    none_jobs = []
    for cname, meta in split_v3["corpora"].items():
        p = v3_dir / meta["filename"]
        none_jobs.append((cname, "w3", [str(REF_W3), "cg", "none", "m3a_lin_composed", str(p), "1048576", "1"]))
        none_jobs.append((cname, "w5", [str(REF_W5), "cg", "none", "w5_direct_1t", str(p), "1048576", "1"]))
        none_jobs.append((cname, "w6", [str(REF_W6), "cg", "none", "w5_direct_1t", str(p), "1048576", "1"]))
    with concurrent.futures.ThreadPoolExecutor(max_workers=4) as ex:
        futs = {ex.submit(run_cg_dual_to, cmd, 60.0): (cn, bk) for cn, bk, cmd in none_jobs}
        for fut, k in futs.items():
            none_cache[k] = fut.result()

    # Arms evaluated on unseen validation_v3 (cb=1 MiB default)
    # (label, fam_override_or_None, binary, bin_key, bin_arm, d_impl, d_arm, mode, t)
    specs = [
        ("master_fast_u8_t1", "master_fast_u8", REF_MASTER_SAFE, "master", None, "master", "fast_u8", "stream", 1),
        ("w3_m3a_stream_t4", "w3_m3a_lin_composed", REF_W3, "w3", "m3a_lin_composed", "w3", "m3a_lin_composed", "stream", 4),
        ("w3_m0_branchless_stream_t4", "w3_m0_branchless_composed", REF_W3, "w3", "m0_branchless_composed", "w3", "m0_branchless_composed", "stream", 4),
        ("w5_direct_1t_t1", "w5_direct_1t", REF_W5, "w5", "w5_direct_1t", "w5", "direct_1t", "stream", 1),
        ("w5_split_2t_t2", "w5_split_direct_2t", REF_W5, "w5", "w5_split_direct_2t", "w5", "split_direct_2t", "stream", 2),
        ("w5_ht_stream_t4", "w5_highthread", REF_W5, "w5", "w5_highthread", "w5", "highthread", "stream", 4),
        ("w5_ht_fresh_t4", "w5_highthread_fresh", REF_W5, "w5", "w5_highthread", "w5", "highthread", "fresh", 4),
        ("w6_stream_ht_t4", "w6_stream_ht", REF_W6, "w6", "w6_stream_ht", "w6", "w6_stream_ht", "stream", 4),
        ("w6_fresh_w3_swar_t4", "w6_fresh_w3_swar", REF_W6, "w6", "w6_fresh_w3_swar", "w6", "w6_fresh_w3_swar", "fresh", 4),
    ]

    jobs = []
    for cname, meta in sorted(split_v3["corpora"].items()):
        p = v3_dir / meta["filename"]
        for spec in specs:
            jobs.append((cname, meta, p, 1048576, spec))

    def eval_one(job):
        cname, meta, p, cb, spec = job
        label, fam, binary, bk, bin_arm, d_impl, d_arm, mode, t = spec
        # Bounded timeout for known-quadratic BGZF O(M^2) bug in frozen binaries
        tout = 25.0 if meta["bucket"] == "bgzf_multimember" else 120.0
        t0 = time.monotonic()
        try:
            if bin_arm is None:
                cg_raw = run_cg_dual_to([str(binary), "zcat", str(p), "1", "1024"], tout)
                cg_net = subtract_cg_dual(cg_raw, master_base)
            else:
                cg_raw = run_cg_dual_to([str(binary), "cg", mode, bin_arm, str(p), str(cb), str(t)], tout)
                cg_net = subtract_cg_dual(cg_raw, none_cache[(cname, bk)])
            dist = get_cost_ops_full(d_impl, d_arm, mode, t, cb, p)
            pred = predict_vec(dist["cost_ops"], fam, prices, t, dist["finder_kind"])
            errs = {m: round((pred[m] - cg_net[m]) / max(1.0, cg_net[m]) * 100.0, 2) for m in METRICS}
            return {
                "corpus": cname,
                "bucket": meta["bucket"],
                "raw_bytes": meta["raw_bytes"],
                "gz_bytes": meta["gz_bytes"],
                "members": meta["members"],
                "label": label,
                "arm_family": fam,
                "mode": mode,
                "threads": t,
                "status": "OK",
                "elapsed_s": round(time.monotonic() - t0, 2),
                "finder_kind": dist["finder_kind"],
                "obs": cg_net,
                "pred": {m: round(pred[m], 1) for m in METRICS},
                "err_pct": errs,
            }
        except subprocess.TimeoutExpired:
            # Measure native wall time on timeout to quantify O(M^2) BGZF pathology honestly
            nt0 = time.monotonic()
            native_note = f"timeout_{int(tout)}s_under_valgrind"
            try:
                cmd = [str(binary), "zcat", str(p), "1", "1024"] if bin_arm is None else [str(binary), "cg", mode, bin_arm, str(p), str(cb), str(t)]
                subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=15.0, check=True)
                native_note += f"; native_ok_{time.monotonic()-nt0:.2f}s"
            except Exception as e:
                native_note += f"; native_err={type(e).__name__}"
            return {
                "corpus": cname, "bucket": meta["bucket"], "raw_bytes": meta["raw_bytes"],
                "gz_bytes": meta["gz_bytes"], "members": meta["members"], "label": label,
                "arm_family": fam, "mode": mode, "threads": t, "status": "TIMEOUT_BGZF_OM2",
                "note": native_note, "elapsed_s": round(time.monotonic() - t0, 2),
            }
        except Exception as e:
            return {
                "corpus": cname, "bucket": meta["bucket"], "raw_bytes": meta["raw_bytes"],
                "gz_bytes": meta["gz_bytes"], "members": meta["members"], "label": label,
                "arm_family": fam, "mode": mode, "threads": t, "status": "ERROR",
                "note": str(e)[:200], "elapsed_s": round(time.monotonic() - t0, 2),
            }

    print(f"Running {len(jobs)} held-out validation_v3 dual-geometry evaluations (max_workers=4)...")
    with concurrent.futures.ThreadPoolExecutor(max_workers=4) as ex:
        rows = list(ex.map(eval_one, jobs))

    ok_rows = [r for r in rows if r["status"] == "OK"]
    # Summarize MAPE by bucket and by metric
    def mapes_of(sub: list[dict]) -> dict[str, float]:
        if not sub:
            return {}
        return {m: round(sum(abs(r["err_pct"][m]) for r in sub) / len(sub), 2) for m in METRICS}

    std_buckets = {"dynamic_json", "dynamic_text_l9", "dynamic_fast_l1", "dynamic_binary"}
    by_bucket: dict[str, dict] = {}
    for b in sorted({r["bucket"] for r in ok_rows}):
        sub = [r for r in ok_rows if r["bucket"] == b]
        by_bucket[b] = {"n": len(sub), "mape_pct": mapes_of(sub)}
    by_bucket["ALL_STANDARD_DYNAMIC"] = {"n": sum(1 for r in ok_rows if r["bucket"] in std_buckets), "mape_pct": mapes_of([r for r in ok_rows if r["bucket"] in std_buckets])}
    by_bucket["ALL_OK"] = {"n": len(ok_rows), "mape_pct": mapes_of(ok_rows)}

    # Key mechanism deltas (observed vs predicted)
    idx = {(r["corpus"], r["label"]): r for r in ok_rows}
    deltas = []
    def add_delta(name: str, corp: str, la: str, lb: str, metric: str = "Ir") -> None:
        ra, rb = idx.get((corp, la)), idx.get((corp, lb))
        if not ra or not rb:
            return
        oa, ob = float(ra["obs"][metric]), float(rb["obs"][metric])
        pa, pb = float(ra["pred"][metric]), float(rb["pred"][metric])
        od = (ob - oa) / max(1.0, oa) * 100.0
        pd = (pb - pa) / max(1.0, pa) * 100.0
        same_sign = (od == 0 and pd == 0) or (od * pd > 0)
        deltas.append({
            "delta": name, "corpus": corp, "metric": metric,
            "from": la, "to": lb,
            "obs_pct": round(od, 2), "pred_pct": round(pd, 2),
            "sign_match": same_sign,
        })

    for corp in ("val3-json-l6-12", "val3-bin-l6-10", "val3-stored-4", "val3-mixed-4", "val3-multimember-16"):
        add_delta("m0_to_m3a_dlm20m", corp, "w3_m0_branchless_stream_t4", "w3_m3a_stream_t4", "DLm_20M")
        add_delta("w3_to_w5_stream_ht_ir", corp, "w3_m3a_stream_t4", "w5_ht_stream_t4", "Ir")
        add_delta("w5_to_w6_stream_ht_ir", corp, "w5_ht_stream_t4", "w6_stream_ht_t4", "Ir")
        add_delta("w3_to_w6_fresh_swar_ir", corp, "w3_m3a_stream_t4", "w6_fresh_w3_swar_t4", "Ir")

    bgzf_notes = [r for r in rows if r["bucket"] == "bgzf_multimember"]

    payload = {
        "schema": "upigz-validation-deltas-v3",
        "prices_source": "evidence/frozen_primitive_prices_v3.json",
        "refit_on_v3": False,
        "n_jobs": len(jobs),
        "n_ok": len(ok_rows),
        "n_non_ok": len(jobs) - len(ok_rows),
        "by_bucket_mape_pct": by_bucket,
        "mechanism_deltas": deltas,
        "bgzf_64m_results": bgzf_notes,
        "rows": rows,
    }
    OUT_JSON.write_text(json.dumps(payload, indent=2) + "\n")

    tsv = ["corpus\tbucket\tlabel\tstatus\tobs_Ir\tpred_Ir\terr_Ir\tobs_Bcm\tpred_Bcm\terr_Bcm\tobs_L2m\tpred_L2m\terr_L2m\tobs_DLm\tpred_DLm\terr_DLm"]
    for r in rows:
        if r["status"] == "OK":
            tsv.append(
                f"{r['corpus']}\t{r['bucket']}\t{r['label']}\tOK\t"
                f"{r['obs']['Ir']}\t{r['pred']['Ir']}\t{r['err_pct']['Ir']}\t"
                f"{r['obs']['Bcm']}\t{r['pred']['Bcm']}\t{r['err_pct']['Bcm']}\t"
                f"{r['obs']['L2m_256K']}\t{r['pred']['L2m_256K']}\t{r['err_pct']['L2m_256K']}\t"
                f"{r['obs']['DLm_20M']}\t{r['pred']['DLm_20M']}\t{r['err_pct']['DLm_20M']}"
            )
        else:
            tsv.append(f"{r['corpus']}\t{r['bucket']}\t{r['label']}\t{r['status']}\t-\t-\t-\t-\t-\t-\t-\t-\t-\t-\t-\t-")
    OUT_TSV.write_text("\n".join(tsv) + "\n")

    print(f"Saved {OUT_JSON} ({len(ok_rows)}/{len(jobs)} OK)")
    print("=== OOS-v3 MAPE by Bucket ===")
    for b, bv in by_bucket.items():
        mp = bv["mape_pct"]
        print(f"  {b:22s} (n={bv['n']:2d}): Ir={mp.get('Ir',0):5.1f}%  Bcm={mp.get('Bcm',0):5.1f}%  L2m={mp.get('L2m_256K',0):5.1f}%  DLm={mp.get('DLm_20M',0):5.1f}%")
    if deltas:
        sm = sum(1 for d in deltas if d["sign_match"])
        print(f"=== Mechanism Deltas: {sm}/{len(deltas)} sign match ===")
        for d in deltas:
            print(f"  {d['delta']:26s} {d['corpus']:20s} {d['metric']:7s}: obs={d['obs_pct']:+6.1f}% pred={d['pred_pct']:+6.1f}% sign={d['sign_match']}")
    if bgzf_notes:
        print("=== BGZF-64m (15649f7f header_ok disclosure) ===")
        for r in bgzf_notes:
            print(f"  {r['label']:28s}: {r['status']} {r.get('note', '')}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
