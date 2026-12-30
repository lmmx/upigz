"""Price direct-streaming write-coalescing policies from measured VM primitives.

Reads `research/resource_model/evidence/direct_model_0_1_1.json` and emits frozen pre-timing
forecasts before any candidate code is compiled or timed.
"""

import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
MODEL_JSON = ROOT / "evidence" / "direct_model_0_1_1.json"
OUT_JSON = ROOT / "evidence" / "direct_coalesce_forecasts_frozen.json"

# Measured VM primitives (2026-12-30, x86-64-v3, Linux pipe | cat and /dev/null):
PRIMITIVES = {
    "memmove_32k_near_ns": 379.1,  # offset=42 B overlapping 32 KiB memmove
    "memmove_32k_far_ns": 1210.2,  # offset=128 KiB L2 32 KiB memmove
    "write_null_ns_per_call": 960.0,  # ~0.96 us/syscall to /dev/null
    "write_pipe_small_backpressure_ns_per_call": 5170.0,  # measured 0.1.1 pipe wakeup cost at <4 KiB
    "write_pipe_med_ns_per_call": 2381.0,  # measured 4 KiB pipe write cost
    "pipe_copy_ns_per_byte": 1.15,  # ~0.87 GB/s pipe copy floor at >=64 KiB
    "crc_small_call_overhead_ns": 55.0,  # scalar-tail call overhead when slice < 64 B
    "l2_cache_bytes_i9": 262144,  # 256 KiB L2 per core on target i9-10900K
    "l2_spill_penalty_frac": 0.04,  # conservative L2->L3 spill penalty when buf+tables > 256 KiB
}


def price_delta_vs_baseline(base, cand):
    """Predict wall/user/sys deltas (ms) of `cand` relative to `base` (`p0_011_baseline`)."""
    # 1. Rewind memmove delta (bytes_rw is 2*copied; 1 full 32 KiB rewind = 65,536 rw bytes)
    d_rew_bytes = cand["rewind_bytes_rw"] - base["rewind_bytes_rw"]
    # Near-offset overlapping rewinds dominate when mean write < 4 KiB; far-offset otherwise
    base_rew_ns = (
        PRIMITIVES["memmove_32k_near_ns"]
        if base["sink_bytes_median"] < 4096
        else PRIMITIVES["memmove_32k_far_ns"]
    )
    cand_rew_ns = PRIMITIVES["memmove_32k_far_ns"]
    rew_base_ms = (base["rewind_bytes_rw"] / 65536.0) * base_rew_ns / 1e6
    rew_cand_ms = (cand["rewind_bytes_rw"] / 65536.0) * cand_rew_ns / 1e6

    # 2. Extra stored-block L2 copy traffic (read+write at ~20 GB/s in L2 -> 0.05 ns/B rw)
    stored_copy_ms = (cand["stored_copy_rw"] - base["stored_copy_rw"]) * 0.05 / 1e6

    # 3. Small CRC-32 scalar-tail overhead delta
    crc_delta_ms = (
        (cand["crc_small_calls_lt_64"] - base["crc_small_calls_lt_64"])
        * PRIMITIVES["crc_small_call_overhead_ns"]
        / 1e6
    )

    # 4. Syscall overhead to /dev/null
    null_base_ms = base["sink_writes"] * PRIMITIVES["write_null_ns_per_call"] / 1e6
    null_cand_ms = cand["sink_writes"] * PRIMITIVES["write_null_ns_per_call"] / 1e6

    # 5. Pipe byte-copy floor + per-write syscall/wakeup backpressure overhead
    def pipe_cost_ms(row):
        w = row["sink_writes"]
        if w == 0:
            return 0.0
        med = row["sink_bytes_median"]
        copy_ns = row["decoded_bytes"] * PRIMITIVES["pipe_copy_ns_per_byte"]
        if med < 4096:
            # Interleaved decode+write wakes reader on pipe drain -> backpressure regime
            call_ns = w * PRIMITIVES["write_pipe_small_backpressure_ns_per_call"]
        elif med < 32768:
            call_ns = w * PRIMITIVES["write_pipe_med_ns_per_call"]
        else:
            call_ns = w * PRIMITIVES["write_null_ns_per_call"]
        return (copy_ns + call_ns) / 1e6

    pipe_base_ms = pipe_cost_ms(base)
    pipe_cand_ms = pipe_cost_ms(cand)

    d_user_ms = (rew_cand_ms - rew_base_ms) + stored_copy_ms + crc_delta_ms
    d_null_wall_ms = d_user_ms + (null_cand_ms - null_base_ms)
    d_pipe_wall_ms = d_user_ms + (pipe_cand_ms - pipe_base_ms)

    return {
        "workload": cand["workload"],
        "policy": cand["policy"],
        "base_writes": base["sink_writes"],
        "cand_writes": cand["sink_writes"],
        "write_reduction_x": round(base["sink_writes"] / max(cand["sink_writes"], 1), 2),
        "base_first_write_bytes": base["first_write_bytes"],
        "cand_first_write_bytes": cand["first_write_bytes"],
        "cand_max_buffered_bytes": cand["max_buffered_bytes"],
        "cand_fits_l2_256k": cand["fits_l2_256k"],
        "d_rewind_mb": round(d_rew_bytes / 1e6, 2),
        "pred_d_user_ms": round(d_user_ms, 2),
        "pred_d_null_wall_ms": round(d_null_wall_ms, 2),
        "pred_d_pipe_wall_ms": round(d_pipe_wall_ms, 2),
        "pred_pipe_sys_base_ms": round(pipe_base_ms, 2),
        "pred_pipe_sys_cand_ms": round(pipe_cand_ms, 2),
    }


def main():
    """Generate frozen pre-timing forecasts JSON and print summary table."""
    rows = json.loads(MODEL_JSON.read_text())
    by_wp = {(r["workload"], r["policy"]): r for r in rows}
    workloads = []
    for r in rows:
        if r["workload"] not in workloads:
            workloads.append(r["workload"])

    policies = [
        "p1_coalesce_in_member_128k",
        "p2_coalesce_across_members_128k",
        "p3_coalesce_across_members_64k",
        "p4_coalesce_across_members_256k",
    ]
    forecasts = []
    for w in workloads:
        base = by_wp[(w, "p0_011_baseline")]
        for pol in policies:
            f = price_delta_vs_baseline(base, by_wp[(w, pol)])
            forecasts.append(f)

    out = {
        "baseline": {
            "version": "0.1.1",
            "crate_sha256": "256af49a760d13f043687f5def58e4c95e8f41234a2faf5c35f75fea385d3d9e",
            "vcs_sha": "365763eb7b484ab7239fb00c65b6e6e394928451",
            "src_tree": "e190cd3427fcffeb0c4aadf72b1a85ca9795c559",
        },
        "primitives": PRIMITIVES,
        "selected_primary_candidate": "p2_coalesce_across_members_128k",
        "selected_secondary_comparator": "p3_coalesce_across_members_64k",
        "rejected_a_priori": {
            "p1_coalesce_in_member_128k": "strictly dominated by p2 on concatenated tiny members (20,000 vs 40 writes) and damaged-member leak (256 B vs 0 B) with zero cost on single-member files",
            "p4_coalesce_across_members_256k": "buffer + Huffman tables = 306 KiB > 256 KiB i9-10900K L2 cache (fits_l2_256k = false); risks L2->L3 regression on primary wd-256 and silesia",
        },
        "forecasts": forecasts,
    }
    OUT_JSON.write_text(json.dumps(out, indent=2) + "\n")
    print(f"Wrote {len(forecasts)} frozen pre-timing forecasts to {OUT_JSON}")
    print("\n=== Primary Candidate Forecast (p2_coalesce_across_members_128k vs 0.1.1) ===")
    for f in forecasts:
        if f["policy"] == "p2_coalesce_across_members_128k":
            print(
                f"{f['workload']:24s} | writes {f['base_writes']:7d} -> {f['cand_writes']:5d} ({f['write_reduction_x']:7.1f}x) "
                f"| dRew={f['d_rewind_mb']:+8.1f}M | dNull={f['pred_d_null_wall_ms']:+8.1f}ms | dPipe={f['pred_d_pipe_wall_ms']:+9.1f}ms "
                f"| firstWrite {f['base_first_write_bytes']:7d} -> {f['cand_first_write_bytes']:7d}B"
            )


if __name__ == "__main__":
    main()
