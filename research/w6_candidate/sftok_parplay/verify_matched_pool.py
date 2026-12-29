#!/usr/bin/env python3
"""Verify matched pool accounting eliminates the +-2 MiB __memset_avx2_unaligned_erms swing."""

import json
import subprocess
from pathlib import Path

ROOT = Path("/home/antigravity/lmmx/upigz")
BIN = ROOT / "research/w6_candidate/target/release/upigz_w6_candidate"
OUT_JSON = ROOT / "research/w6_candidate/sftok_parplay/matched_pool_verification.json"
CG_DIR = Path("/home/antigravity/.gemini/jetski/brain/v1/default/jetski_remote_agents_3p_devbox/4e32a2e2-d4c8-4f44-8203-6daeaac106ea/scratch/cg_parplay_mp")

CORPORA = [
    ("dev_stored_6m", Path("/home/antigravity/upigz-sftok-dev/dev_stored_6m.gz"), [4, 10]),
    ("cg_wd-16", Path("/home/antigravity/upigz-perf-corpora/cg_wd-16.json.gz"), [4]),
]
ARMS = [
    "w6_stream_ht",
    "w6_stream_ht_probe384k_sel",
    "w6_stream_ht_probe384k_all",
    "w6_stream_ht_probe384k_bt",
]
LL_CONFIGS = {
    "LL20M": "20971520,20,64",
    "LL256K": "262144,8,64",
}


def parse_cg_and_memset(cg_path: Path) -> tuple[dict, int]:
    events = None
    summary = None
    cur_fn = None
    memset_ir = 0
    with open(cg_path, "r", encoding="utf-8") as f:
        for line in f:
            if line.startswith("events: "):
                events = line.strip().split()[1:]
            elif line.startswith("summary: "):
                summary = [int(x) for x in line.strip().split()[1:]]
            elif line.startswith("fn="):
                cur_fn = line[3:].strip()
            elif cur_fn and "__memset_avx2_unaligned_erms" in cur_fn and line and line[0].isdigit():
                memset_ir += int(line.split()[1])
    if events is None or summary is None:
        raise RuntimeError(f"failed to parse {cg_path}")
    return dict(zip(events, summary)), memset_ir


def run_cg(mode: str, arm: str, path: Path, t: int, ll_name: str, ll_spec: str, matched: bool) -> tuple[dict, int]:
    cg_out = CG_DIR / f"{path.stem}_t{t}_{ll_name}_{mode}_{arm}_{'mp' if matched else 'cold'}.cg"
    cmd = [
        "valgrind", "--tool=cachegrind", "--fair-sched=yes",
        "--cache-sim=yes", "--branch-sim=yes",
        f"--LL={ll_spec}", f"--cachegrind-out-file={cg_out}", "-q",
        str(BIN), "cg", mode, arm, str(path), "1048576", str(t),
    ]
    if matched and mode == "stream":
        cmd.append("--matched-pool")
    subprocess.run(cmd, capture_output=True, text=True, check=True)
    return parse_cg_and_memset(cg_out)


def main():
    CG_DIR.mkdir(parents=True, exist_ok=True)
    out = {"results": {}, "checks": {}}
    all_pass = True

    for name, path, ts in CORPORA:
        out["results"][name] = {}
        for t in ts:
            tkey = f"t{t}"
            out["results"][name][tkey] = {}
            memsets = {}
            net_irs = {}
            for ll_name, ll_spec in LL_CONFIGS.items():
                none_d, none_ms = run_cg("none-matched", "w6_stream_ht", path, t, ll_name, ll_spec, True)
                out["results"][name][tkey][ll_name] = {"none_matched_Ir": none_d["Ir"], "none_matched_memset": none_ms, "arms": {}}
                for arm in ARMS:
                    d, ms = run_cg("stream", arm, path, t, ll_name, ll_spec, True)
                    net_ir = d["Ir"] - none_d["Ir"]
                    net_ms = ms - none_ms
                    memsets[(ll_name, arm)] = ms
                    net_irs[(ll_name, arm)] = net_ir
                    out["results"][name][tkey][ll_name]["arms"][arm] = {
                        "abs_Ir": d["Ir"],
                        "net_Ir": net_ir,
                        "abs_memset_Ir": ms,
                        "net_memset_Ir": net_ms,
                    }
                base_ir = net_irs[(ll_name, "w6_stream_ht")]
                print(f"[{name} {tkey} {ll_name}] none_ms={none_ms}")
                for arm in ARMS:
                    r = out["results"][name][tkey][ll_name]["arms"][arm]
                    pct = (r["net_Ir"] / base_ir - 1.0) * 100.0
                    print(f"  {arm:28s}: net_Ir={r['net_Ir']:10d} ({pct:+.3f}%) abs_memset={r['abs_memset_Ir']:10d} net_memset={r['net_memset_Ir']:10d}")

            if name == "dev_stored_6m":
                ms_vals = list(memsets.values())
                ms_spread = max(ms_vals) - min(ms_vals)
                ok_ms = ms_spread <= 1024
                out["checks"][f"{name}_{tkey}_memset_spread"] = {"spread": ms_spread, "pass": ok_ms}
                if not ok_ms:
                    all_pass = False
                    print(f"FAIL: {name} {tkey} memset spread={ms_spread} > 1024")
                if t == 4:
                    b_ir = net_irs[("LL20M", "w6_stream_ht")]
                    for arm in ARMS[1:]:
                        pct = (net_irs[("LL20M", arm)] / b_ir - 1.0) * 100.0
                        ok_pct = abs(pct) <= 0.15
                        out["checks"][f"{name}_{tkey}_{arm}_ir_pct"] = {"pct": round(pct, 4), "pass": ok_pct}
                        if not ok_pct:
                            all_pass = False
                            print(f"FAIL: {name} {tkey} {arm} Ir pct={pct:+.4f}% exceeds +-0.15%")

    out["all_pass"] = all_pass
    OUT_JSON.write_text(json.dumps(out, indent=2), encoding="utf-8")
    print(f"\nWrote {OUT_JSON}: all_pass={all_pass}")
    if not all_pass:
        raise SystemExit(1)


if __name__ == "__main__":
    main()
