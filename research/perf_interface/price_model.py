#!/usr/bin/env python3
"""Calibration-only primitive-price model for the upigz CFAR performance interface.

STRICT ZERO-LEAKAGE CONTRACT:
  - Reads `research/perf_interface/corpus_split.json`.
  - Asserts every corpus entering `fit_primitive_prices()` has `split == "calibration"`.
    Raises `ValueError("VALIDATION LEAKAGE ...")` on any `validation` corpus.
  - Fits nonnegative primitive instruction weights (pure-Python NNLS with mild ridge)
    from uninstrumented Cachegrind measurements on `ref-master`, `ref-w3`, and `ref-w5`
    paired with exact distillate `CostOps`.
  - Saves `research/perf_interface/evidence/frozen_primitive_prices.json` with
    `calibration_only: true`, `validation_touched: false`, and retained raw calibration rows.
"""
from __future__ import annotations

import json
import re
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent
EV = ROOT / "evidence"
EV.mkdir(parents=True, exist_ok=True)
CORP = Path("/home/antigravity/upigz-perf-corpora")
DISTILLATE = ROOT / "distillate" / "target" / "release" / "upigz_distillate"
OUT_JSON = EV / "frozen_primitive_prices.json"

REF_MASTER_SAFE = Path("/home/antigravity/wt/ref-master/target-safe/release/upigz")
REF_MASTER_UNCHECKED = Path("/home/antigravity/wt/ref-master/target-unchecked/release/upigz")
REF_W3 = Path("/home/antigravity/wt/ref-w3/target/release/upigz_integration_candidate")
REF_W5 = Path("/home/antigravity/wt/ref-w5/target/release/upigz_w5_candidate")


def parse_cg_summary(txt: str) -> dict:
    """Parse valgrind cachegrind --summary output line (summary: Ir I1mr ILmr Dr D1mr DLmr Dw D1mw DLmw ...)."""
    for line in txt.splitlines():
        if line.startswith("summary:"):
            nums = [int(x.replace(",", "")) for x in line.split()[1:]]
            # Cachegrind standard summary order with --cache-sim=yes --branch-sim=yes:
            # Ir I1mr ILmr Dr D1mr DLmr Dw D1mw DLmw Bc Bcm Bi Bim
            keys = ["Ir", "I1mr", "ILmr", "Dr", "D1mr", "DLmr", "Dw", "D1mw", "DLmw", "Bc", "Bcm", "Bi", "Bim"]
            return {keys[i]: nums[i] for i in range(min(len(keys), len(nums)))}
    # Also parse vg_annotate / cachegrind stdout stderr "I refs:" format
    out: dict[str, int] = {}
    patterns = {
        "Ir": r"I refs:\s+([\d,]+)",
        "D1mr": r"D1\s+misses:\s+[\d,]+\s+\(\s*([\d,]+)\s*rd",
        "D1mw": r"D1\s+misses:\s+[\d,]+\s+\(\s*[\d,]+\s*rd\s*\+\s*([\d,]+)\s*wr",
        "DLmr": r"LLd\s+misses:\s+[\d,]+\s+\(\s*([\d,]+)\s*rd",
        "DLmw": r"LLd\s+misses:\s+[\d,]+\s+\(\s*[\d,]+\s*rd\s*\+\s*([\d,]+)\s*wr",
        "Bcm": r"Mispredicts:\s+([\d,]+)",
    }
    for k, pat in patterns.items():
        m = re.search(pat, txt)
        if m:
            out[k] = int(m.group(1).replace(",", ""))
    return out


def run_cachegrind(cmd: list[str]) -> dict:
    """Run uninstrumented binary under Valgrind Cachegrind (i9 32K/32K/20M geometry)."""
    with tempfile.TemporaryDirectory() as td:
        cg_out = Path(td) / "cg.out"
        full = [
            "valgrind", "--tool=cachegrind",
            "--I1=32768,8,64", "--D1=32768,8,64", "--LL=20971520,20,64",
            "--cache-sim=yes", "--branch-sim=yes",
            f"--cachegrind-out-file={cg_out}",
        ] + cmd
        p = subprocess.run(full, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True, check=True)
        # Prefer exact summary line in cg.out (unrounded)
        with cg_out.open() as f:
            for line in f:
                if line.startswith("summary:"):
                    return parse_cg_summary(line)
        return parse_cg_summary(p.stderr)


def get_cost_ops(impl_k: str, arm: str, mode: str, t: int, cb: int, path: Path) -> dict:
    with tempfile.TemporaryDirectory() as td:
        dag_p = Path(td) / "x.dag"
        out = subprocess.check_output([
            str(DISTILLATE), "record", "--impl", impl_k, "--arm", arm, "--mode", mode,
            "--threads", str(t), "--chunk-bytes", str(cb),
            "--input", str(path), "--dag-out", str(dag_p),
        ], text=True)
        d = json.loads(out)
        return d["cost_ops"]


def assert_calibration_only(corpora_names: list[str], split_data: dict) -> None:
    """Hard leakage guard: refuse any corpus not marked split == 'calibration'."""
    for name in corpora_names:
        if name not in split_data["corpora"]:
            raise ValueError(f"VALIDATION LEAKAGE GUARD: unknown corpus '{name}'")
        sp = split_data["corpora"][name]["split"]
        if sp != "calibration":
            raise ValueError(f"VALIDATION LEAKAGE GUARD: corpus '{name}' has split='{sp}', expected 'calibration'")


def subtract_cg(obs: dict, base: dict) -> dict:
    out = {}
    for k in ("Ir", "D1mr", "D1mw", "DLmr", "DLmw", "Bcm"):
        out[k] = max(0, int(obs.get(k, 0)) - int(base.get(k, 0)))
    return out


def nnls_ridge_2d(rows: list[tuple[float, float, float]], ridge: float = 1e-6) -> tuple[float, float]:
    """Fit nonnegative (a, b) minimizing sum (a*x1 + b*x2 - y)^2 + ridge*(a^2 + b^2)."""
    s11 = sum(r[0] * r[0] for r in rows) + ridge
    s12 = sum(r[0] * r[1] for r in rows)
    s22 = sum(r[1] * r[1] for r in rows) + ridge
    t1 = sum(r[0] * r[2] for r in rows)
    t2 = sum(r[1] * r[2] for r in rows)
    det = s11 * s22 - s12 * s12
    a = (s22 * t1 - s12 * t2) / det if abs(det) > 1e-18 else 0.0
    b = (s11 * t2 - s12 * t1) / det if abs(det) > 1e-18 else 0.0
    if a >= 0.0 and b >= 0.0:
        return a, b
    a_only = max(0.0, t1 / s11)
    b_only = max(0.0, t2 / s22)
    e_a = sum((a_only * r[0] - r[2]) ** 2 for r in rows)
    e_b = sum((b_only * r[1] - r[2]) ** 2 for r in rows)
    return (a_only, 0.0) if e_a <= e_b else (0.0, b_only)


def predict_ir(cost_ops: dict, arm_family: str, prices: dict) -> float:
    """Pure additive primitive-price prediction of dynamic instruction count (Ir).

    `arm_family` in {"direct_1t", "master_fast_u8", "w3_m3a_tokens", "w5_highthread",
                     "w5_split_2t", "w3_m1_redecode", "w3_m0_u16"}.
    """
    fam = prices["arm_prices"][arm_family]
    shared = prices["shared_primitives"]
    lit = cost_ops["lit_syms"]
    mat = cost_ops["match_syms"]
    mb = cost_ops["match_bytes"]
    sb = cost_ops["stored_bytes"]
    bdyn = cost_ops["blocks_dynamic"]
    bfix = cost_ops["blocks_fixed"]
    rw = cost_ops["ring_rewinds"]
    tcmd = cost_ops["token_cmds"]
    tlit = cost_ops["token_lit_bytes"]
    rmat = cost_ops["replay_match_copies"]
    crcb = cost_ops["crc_bytes"]
    fscan = cost_ops["finder_scan_bytes"]
    raw = cost_ops["output_bytes"]
    tok_bytes = tlit + tcmd * 4
    u16_aux = max(0, cost_ops["handoff_bytes"] - cost_ops["win_composes"] * 32768 - tok_bytes)

    return float(
        fam["ir_fixed_overhead"]
        + lit * fam["ir_per_lit"]
        + mat * fam["ir_per_match"]
        + mb * shared["ir_per_match_byte"]
        + sb * shared["ir_per_stored_byte"]
        + bdyn * shared["ir_per_dyn_block"]
        + bfix * shared["ir_per_fixed_block"]
        + rw * shared["ir_per_ring_rewind"]
        + tcmd * shared["ir_per_token_cmd"]
        + tlit * shared["ir_per_token_lit_byte"]
        + rmat * shared["ir_per_replay_match_copy"]
        + u16_aux * shared["ir_per_u16_aux_byte"]
        + crcb * shared["ir_per_crc_byte"]
        + fscan * shared["ir_per_finder_scan_byte"]
        + raw * fam.get("ir_per_out_byte_resid", 0.0)
    )


def fit_primitive_prices(split_data: dict, cal_rows: list[dict], core_json: dict) -> dict:
    """Fit primitive instruction prices strictly from calibration rows."""
    cal_names = sorted({r["corpus"] for r in cal_rows})
    assert_calibration_only(cal_names, split_data)

    # Fixed structural primitives (derived from distillate micro-unit semantics & prior VM checks)
    shared = {
        "ir_per_match_byte": 0.0,        # absorbed into match_sym OLS per arm family
        "ir_per_stored_byte": 1.10,
        "ir_per_dyn_block": 13500.0,
        "ir_per_fixed_block": 500.0,
        "ir_per_ring_rewind": 16000.0,   # 64 KiB memcpy / ~4 B/insn
        "ir_per_token_cmd": 12.0,
        "ir_per_token_lit_byte": 0.50,
        "ir_per_replay_match_copy": 10.0,
        "ir_per_u16_aux_byte": 1.50,
        "ir_per_crc_byte": 0.45,
        "ir_per_finder_scan_byte": 0.65,
    }

    def nnls_3d_rel(pts: list[tuple[float, float, float, float]], ridge: float = 1e-6) -> tuple[float, float, float]:
        """Relative-weighted nonnegative coordinate descent for (a*x1 + b*x2 + c*x3 ≈ y)."""
        a, b, c = 10.0, 20.0, 0.0
        for _ in range(300):
            for idx in range(3):
                num = 0.0
                den = ridge
                for x1, x2, x3, y in pts:
                    xs = (x1, x2, x3)
                    rem = y - (a * x1 + b * x2 + c * x3 - (a, b, c)[idx] * xs[idx])
                    num += xs[idx] * rem
                    den += xs[idx] * xs[idx]
                val = max(0.0, num / den) if den > 1e-18 else 0.0
                if idx == 0:
                    a = val
                elif idx == 1:
                    b = val
                else:
                    c = val
        return a, b, c

    by_fam: dict[str, list[dict]] = {}
    for r in cal_rows:
        by_fam.setdefault(r["arm_family"], []).append(r)

    arm_prices: dict[str, dict] = {}
    cal_residuals: dict[str, list[dict]] = {}
    for fam, rows in by_fam.items():
        # Relative-weighted NNLS: fit (ir_per_lit, ir_per_match, ir_fixed_overhead)
        # Note: for u16 buffer family, also include output_bytes term via third feature scaled to MiB
        fit_pts = []
        raw_pts = []
        for r in rows:
            o = r["cost_ops"]
            tok_bytes = o["token_lit_bytes"] + o["token_cmds"] * 4
            u16_aux = max(0, o["handoff_bytes"] - o["win_composes"] * 32768 - tok_bytes)
            known = (
                o["stored_bytes"] * shared["ir_per_stored_byte"]
                + o["blocks_dynamic"] * shared["ir_per_dyn_block"]
                + o["blocks_fixed"] * shared["ir_per_fixed_block"]
                + o["ring_rewinds"] * shared["ir_per_ring_rewind"]
                + o["token_cmds"] * shared["ir_per_token_cmd"]
                + o["token_lit_bytes"] * shared["ir_per_token_lit_byte"]
                + o["replay_match_copies"] * shared["ir_per_replay_match_copy"]
                + u16_aux * shared["ir_per_u16_aux_byte"]
                + o["crc_bytes"] * shared["ir_per_crc_byte"]
                + o["finder_scan_bytes"] * shared["ir_per_finder_scan_byte"]
            )
            obs = max(1.0, float(r["cg_net"]["Ir"]))
            resid = max(0.0, obs - known)
            # Weight every calibration corpus equally (1 / obs_ir)
            scale = 1.0 / obs
            if fam == "w3_m0_u16":
                fit_pts.append((o["lit_syms"] * scale, o["match_syms"] * scale, o["output_bytes"] * scale, resid * scale))
            else:
                fit_pts.append((o["lit_syms"] * scale, o["match_syms"] * scale, 1e6 * scale, resid * scale))
            raw_pts.append((float(o["lit_syms"]), float(o["match_syms"]), resid))
        a, b, c = nnls_3d_rel(fit_pts, ridge=1e-9)
        if a <= 0.1 and b <= 0.1:
            tot_sym = max(1.0, sum(p[0] + p[1] for p in raw_pts))
            avg = sum(p[2] for p in raw_pts) / tot_sym
            a, b, c = avg * 0.7, avg * 1.4, 0.0
        arm_prices[fam] = {
            "ir_fixed_overhead": 0.0 if fam == "w3_m0_u16" else round(c * 1e6, 1),
            "ir_per_lit": round(a, 4),
            "ir_per_match": round(b, 4),
            "ir_per_out_byte_resid": round(c, 4) if fam == "w3_m0_u16" else 0.0,
            "n_cal_rows": len(rows),
        }

        # Record in-sample calibration residuals
        tmp_p = {"shared_primitives": shared, "arm_prices": arm_prices}
        cal_residuals[fam] = []
        for r in rows:
            pred = predict_ir(r["cost_ops"], fam, tmp_p)
            obs = float(r["cg_net"]["Ir"])
            err_pct = (pred - obs) / max(1.0, obs) * 100.0
            cal_residuals[fam].append({
                "corpus": r["corpus"],
                "threads": r["threads"],
                "mode": r["mode"],
                "obs_ir": int(obs),
                "pred_ir": round(pred, 1),
                "err_pct": round(err_pct, 2),
            })

    # Extract core.json IPC priors for both microarchitectures
    ipc_priors = {}
    for impl_k, info in core_json.items():
        ipc_priors[impl_k] = {}
        for cpu in ("skylake", "sapphirerapids"):
            tsv = info["models"].get(cpu, {}).get("tsv", "")
            lines = [l for l in tsv.splitlines() if l.strip()]
            if len(lines) >= 2:
                hdr = lines[0].split("\t")
                vals = []
                for l in lines[1:]:
                    ps = l.split("\t")
                    if len(ps) < 12:
                        continue
                    row = {hdr[i]: ps[i] for i in range(min(len(hdr), len(ps)))}
                    try:
                        ip = float(row.get("insns_per_iter", "0"))
                        est = float(row.get("estimate", "0"))
                        if est > 0:
                            vals.append(ip / est)
                    except ValueError:
                        pass
                if vals:
                    ipc_priors[impl_k][cpu] = round(sum(vals) / len(vals), 3)

    val_excluded = sorted(n for n, m in split_data["corpora"].items() if m["split"] != "calibration")
    return {
        "schema": "upigz-frozen-primitive-prices-v1",
        "calibration_only": True,
        "validation_touched": False,
        "calibration_corpora": cal_names,
        "validation_corpora_excluded": val_excluded,
        "shared_primitives": shared,
        "arm_prices": arm_prices,
        "ipc_priors_from_core_json": ipc_priors,
        "calibration_in_sample_residuals": cal_residuals,
        "calibration_measurements": cal_rows,
    }


def collect_calibration_rows(split_data: dict) -> list[dict]:
    cal_corpora = [n for n, m in split_data["corpora"].items() if m["split"] == "calibration"]
    assert_calibration_only(cal_corpora, split_data)

    # Measure `none` harness baseline per calibration corpus once for W3 and W5 binaries
    print(f"=== Collecting Calibration-Only Cachegrind ({len(cal_corpora)} corpora) ===")
    none_w3, none_w5 = {}, {}
    for cname in cal_corpora:
        path = CORP / split_data["corpora"][cname]["filename"]
        none_w3[cname] = run_cachegrind([str(REF_W3), "cg", "none", "m3a_lin_composed", str(path), "1048576", "1"])
        none_w5[cname] = run_cachegrind([str(REF_W5), "cg", "none", "w5_direct_1t", str(path), "1048576", "1"])

    rows = []
    specs = [
        # (arm_family, binary, bin_arm, dist_impl, dist_arm, mode, t, cb_override)
        ("direct_1t", REF_W5, "w5_direct_1t", "w5", "direct_1t", "stream", 1, None),
        ("master_fast_u8", REF_MASTER_SAFE, None, "master", "fast_u8", "stream", 1, None),
        ("w3_m3a_tokens", REF_W3, "m3a_lin_composed", "w3", "m3a_lin_composed", "stream", 4, None),
        ("w5_highthread", REF_W5, "w5_highthread", "w5", "highthread", "stream", 4, None),
        ("w5_split_2t", REF_W5, "w5_split_direct_2t", "w5", "split_direct_2t", "stream", 2, None),
        ("w3_m1_redecode", REF_W3, "m1_lin_composed", "w3", "m1_lin_composed", "stream", 4, None),
        ("w3_m0_u16", REF_W3, "m0_master", "master", "par_m0", "stream", 4, None),
    ]
    for cname in cal_corpora:
        path = CORP / split_data["corpora"][cname]["filename"]
        cb = 131072 if cname == "cal_wd-2" else 1048576
        for fam, binary, bin_arm, d_impl, d_arm, mode, t, _ in specs:
            if bin_arm is None:
                # master zcat <file> 1 1024
                cg_raw = run_cachegrind([str(binary), "zcat", str(path), "1", "1024"])
                cg_net = cg_raw
            else:
                cg_raw = run_cachegrind([str(binary), "cg", mode, bin_arm, str(path), str(cb), str(t)])
                base = none_w3[cname] if binary == REF_W3 else none_w5[cname]
                cg_net = subtract_cg(cg_raw, base)
            ops = get_cost_ops(d_impl, d_arm, mode, t, cb, path)
            rows.append({
                "corpus": cname,
                "arm_family": fam,
                "mode": mode,
                "threads": t,
                "chunk_bytes": cb,
                "cg_raw": cg_raw,
                "cg_net": cg_net,
                "cost_ops": ops,
            })
        print(f"  [{cname:14s}] collected 7 calibration arms")
    return rows


def main() -> int:
    split_data = json.loads((ROOT / "corpus_split.json").read_text())
    core_json = json.loads((EV / "projections" / "core.json").read_text())
    cal_rows = collect_calibration_rows(split_data)
    frozen = fit_primitive_prices(split_data, cal_rows, core_json)
    OUT_JSON.write_text(json.dumps(frozen, indent=2) + "\n")
    print(f"FROZEN PRIMITIVE PRICES WRITTEN -> {OUT_JSON}")
    for fam, p in frozen["arm_prices"].items():
        res = frozen["calibration_in_sample_residuals"][fam]
        mape = sum(abs(x["err_pct"]) for x in res) / max(1, len(res))
        print(f"  {fam:18s}: lit={p['ir_per_lit']:6.2f} match={p['ir_per_match']:6.2f}  cal_MAPE={mape:5.2f}% (n={len(res)})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
