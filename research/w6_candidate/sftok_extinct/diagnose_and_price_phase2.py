#!/usr/bin/env python3
"""Phase 2: Calibration + synthetic dev diagnostics and isolated CG pricing for refined SF-TOK extinction mechanisms."""

import json
import subprocess
from pathlib import Path

REPO = Path("/home/antigravity/lmmx/upigz")
BIN = REPO / "research/w6_candidate/target/release/upigz_w6_candidate"
CAL_DIR = Path("/home/antigravity/upigz-perf-corpora")
DEV_DIR = Path("/home/antigravity/upigz-sftok-dev")
OUT_JSON = REPO / "research/w6_candidate/sftok_extinct/phase2_isolated_pricing.json"
RAW_CG_DIR = Path(
    "/home/antigravity/.gemini/jetski/brain/v1/default/jetski_remote_agents_3p_devbox/"
    "4e32a2e2-d4c8-4f44-8203-6daeaac106ea/scratch/sftok_ext_phase2_cg"
)

DIAG_CORPORA = [
    ("cg_wd-16", CAL_DIR / "cg_wd-16.json.gz", [1048576, 262144]),
    ("cg_source-8", CAL_DIR / "cg_source-8.tar.gz", [1048576, 262144]),
    ("cg_binary-8", CAL_DIR / "cg_binary-8.tar.gz", [1048576, 262144]),
    ("cal_wd-2", CAL_DIR / "cal_wd-2.json.gz", [262144]),
    ("source-small", CAL_DIR / "source-small.tar.gz", [65536]),
    ("dev_mixed_sd", DEV_DIR / "dev_mixed_sd.gz", [1048576]),
    ("dev_bin_like_l6", DEV_DIR / "dev_bin_like_l6.gz", [1048576]),
    ("dev_bin_like_l9", DEV_DIR / "dev_bin_like_l9.gz", [1048576]),
    ("dev_sparse_long_dist", DEV_DIR / "dev_sparse_long_dist.gz", [1048576]),
    ("dev_dyn_16m", DEV_DIR / "dev_dyn_16m.json.gz", [1048576]),
    ("dev_stored_6m", DEV_DIR / "dev_stored_6m.gz", [1048576]),
]

PRICE_CORPORA = [
    ("cg_wd-16", CAL_DIR / "cg_wd-16.json.gz", 1048576),
    ("cg_source-8", CAL_DIR / "cg_source-8.tar.gz", 1048576),
    ("cg_binary-8", CAL_DIR / "cg_binary-8.tar.gz", 1048576),
    ("dev_mixed_sd", DEV_DIR / "dev_mixed_sd.gz", 1048576),
    ("dev_bin_like_l6", DEV_DIR / "dev_bin_like_l6.gz", 1048576),
    ("dev_bin_like_l9", DEV_DIR / "dev_bin_like_l9.gz", 1048576),
    ("dev_sparse_long_dist", DEV_DIR / "dev_sparse_long_dist.gz", 1048576),
    ("dev_dyn_16m", DEV_DIR / "dev_dyn_16m.json.gz", 1048576),
    ("dev_stored_6m", DEV_DIR / "dev_stored_6m.gz", 1048576),
]

PRICE_MODES = [
    "bridge",
    "rf_none",
    "s1_inline",
    "s3_cut_512k",
    "hyb_s1i_s3_512k",
    "probe_160k",
    "probe_256k",
    "probe_384k",
    "probe_512k",
    "probe_160k_s1i",
    "probe_384k_s1i",
]

LL_CONFIGS = {
    "LL20M": "20971520,20,64",
    "LL256K": "262144,8,64",
}

EVENTS_ORDER = [
    "Ir", "I1mr", "ILmr",
    "Dr", "D1mr", "DLmr",
    "Dw", "D1mw", "DLmw",
    "Bc", "Bcm", "Bi", "Bim",
]


def parse_kv(line: str) -> dict:
    out = {}
    for tok in line.split():
        if "=" in tok:
            k, v = tok.split("=", 1)
            try:
                out[k] = int(v)
            except ValueError:
                out[k] = v
    return out


def parse_cg(cg_path: Path) -> dict:
    events = None
    summary = None
    with open(cg_path, "r", encoding="utf-8") as f:
        for line in f:
            if line.startswith("events: "):
                events = line.strip().split()[1:]
            elif line.startswith("summary: "):
                summary = [int(x) for x in line.strip().split()[1:]]
    if events is None or summary is None:
        raise RuntimeError(f"failed to parse {cg_path}")
    d = dict(zip(events, summary))
    for req in ("Ir", "Dr", "Dw", "DLmr", "DLmw", "Bcm"):
        if req not in d:
            raise RuntimeError(f"missing {req} in {cg_path} (events={events})")
    return d


def run_cg(cmd: list[str], ll_spec: str, cg_out: Path) -> tuple[dict, str]:
    full = [
        "valgrind",
        "--tool=cachegrind",
        "--fair-sched=yes",
        "--cache-sim=yes",
        "--branch-sim=yes",
        f"--LL={ll_spec}",
        f"--cachegrind-out-file={cg_out}",
        "-q",
    ] + cmd
    p = subprocess.run(full, capture_output=True, text=True, check=True)
    return parse_cg(cg_out), p.stdout.strip()


def diff_cg(a: dict, b: dict) -> dict:
    return {k: a.get(k, 0) - b.get(k, 0) for k in EVENTS_ORDER}


def norm_cg(d: dict, raw_b: int) -> dict:
    kib = raw_b / 1024.0
    out = {f"{k}_per_B": d.get(k, 0) / raw_b for k in ("Ir", "Dr", "Dw", "D1mr", "D1mw", "DLmr", "DLmw")}
    out["Bcm_per_KiB"] = (d.get("Bcm", 0) + d.get("Bim", 0)) / kib
    out["LLd_per_B"] = (d.get("DLmr", 0) + d.get("DLmw", 0)) / raw_b
    return out


def get_raw_size(gz_path: Path) -> int:
    return len(subprocess.run(["gzip", "-dc", str(gz_path)], capture_output=True, check=True).stdout)


def main():
    RAW_CG_DIR.mkdir(parents=True, exist_ok=True)
    results = {"raw_sizes": {}, "diagnostics": {}, "pricing": {}}

    print("=== Part A: Phase 2 Diagnostics & Exact Window Parity ===")
    for name, path, cbs in DIAG_CORPORA:
        results["raw_sizes"][name] = get_raw_size(path)
        results["diagnostics"][name] = {}
        for cb in cbs:
            p = subprocess.run(
                [str(BIN), "diagnose-ext", str(path), str(cb)],
                capture_output=True, text=True, check=True,
            )
            rows = {}
            for line in p.stdout.strip().splitlines():
                if line.startswith("DIAG "):
                    kv = parse_kv(line)
                    rows[kv["mode"]] = kv
                    assert kv["pfail"] == 0, f"parity failure {name} cb={cb} {kv}"
            results["diagnostics"][name][str(cb)] = rows
            b = rows["bridge"]
            print(
                f"  {name:21s} cb={cb:7d} br_e={b['ext']:2d}(p={b['prefix_b']//1024}K) | "
                + " | ".join(
                    f"{m}:e={rows[m]['ext']},p={rows[m]['prefix_b']//1024}K,m={rows[m]['mat_b']//1024}K"
                    for m in ("s1_inline", "hyb_s1i_s3_512k", "probe_160k", "probe_384k", "probe_160k_s1i")
                )
            )

    print("\n=== Part B: Phase 2 Isolated Cachegrind Pricing (LL20M + LL256K) ===")
    for name, path, cb in PRICE_CORPORA:
        raw_b = results["raw_sizes"][name]
        results["pricing"][name] = {"cb": cb, "raw_bytes": raw_b, "ll": {}, "meta": {}}
        for ll_name, ll_spec in LL_CONFIGS.items():
            none_c, _ = run_cg(
                [str(BIN), "price-ext", "none", str(path), str(cb)],
                ll_spec, RAW_CG_DIR / f"{name}_{ll_name}_none.cg",
            )
            ll_entry = {}
            for m in PRICE_MODES:
                cc, _ = run_cg(
                    [str(BIN), "price-ext", f"ctor_{m}", str(path), str(cb)],
                    ll_spec, RAW_CG_DIR / f"{name}_{ll_name}_ctor_{m}.cg",
                )
                tc, out_t = run_cg(
                    [str(BIN), "price-ext", f"total_{m}", str(path), str(cb)],
                    ll_spec, RAW_CG_DIR / f"{name}_{ll_name}_total_{m}.cg",
                )
                ctor = diff_cg(cc, none_c)
                rep = diff_cg(tc, cc)
                tot = diff_cg(tc, none_c)
                ll_entry[m] = {
                    "ctor": {"abs": ctor, "norm": norm_cg(ctor, raw_b)},
                    "replay": {"abs": rep, "norm": norm_cg(rep, raw_b)},
                    "total": {"abs": tot, "norm": norm_cg(tot, raw_b)},
                }
                if ll_name == "LL20M":
                    results["pricing"][name]["meta"][m] = parse_kv(out_t)
            results["pricing"][name]["ll"][ll_name] = ll_entry

        b20 = results["pricing"][name]["ll"]["LL20M"]["bridge"]["total"]["norm"]["Ir_per_B"]
        b_dl = results["pricing"][name]["ll"]["LL256K"]["bridge"]["total"]["norm"]["DLmw_per_B"]
        print(f"  {name:21s} (bridge={b20:5.2f}Ir/B DLmw256={b_dl:.5f}):")
        for m in PRICE_MODES:
            c_ir = results["pricing"][name]["ll"]["LL20M"][m]["ctor"]["norm"]["Ir_per_B"]
            r_ir = results["pricing"][name]["ll"]["LL20M"][m]["replay"]["norm"]["Ir_per_B"]
            t_ir = results["pricing"][name]["ll"]["LL20M"][m]["total"]["norm"]["Ir_per_B"]
            t_dl = results["pricing"][name]["ll"]["LL256K"][m]["total"]["norm"]["DLmw_per_B"]
            t_d1mw = results["pricing"][name]["ll"]["LL20M"][m]["total"]["norm"]["D1mw_per_B"]
            meta = results["pricing"][name]["meta"][m]
            pct_ir = (t_ir / b20 - 1) * 100 if b20 else 0.0
            pct_dl = (t_dl / b_dl - 1) * 100 if b_dl else 0.0
            print(
                f"    {m:15s} e={meta['ext']:2d} m={meta['mat_b']//1024:4d}K | "
                f"c={c_ir:5.2f} r={r_ir:4.2f} t={t_ir:5.2f}({pct_ir:+6.2f}%) "
                f"D1mw={t_d1mw:.4f} DLmw256={t_dl:.5f}({pct_dl:+5.1f}%)"
            )

    OUT_JSON.parent.mkdir(parents=True, exist_ok=True)
    OUT_JSON.write_text(json.dumps(results, indent=2), encoding="utf-8")
    print(f"\nWrote {OUT_JSON}")


if __name__ == "__main__":
    main()
