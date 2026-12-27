#!/usr/bin/env python3
"""Strict Lean-Rust cross-check against theorems in lean/Upigz/CostSemantics.lean.

Zero vacuous fallbacks, zero unconditional True, zero rewind slack.
Every theorem column outputs strictly `PASS`, `FAIL`, or `N/A` (precondition false).
Summary counts `applicable_passed / applicable_total` per theorem (never counting `N/A` as `PASS`).
"""
from __future__ import annotations

import json
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DISTILLATE = ROOT / "distillate" / "target" / "release" / "upigz_distillate"
CORP = Path("/home/antigravity/upigz-perf-corpora")
OUT_TSV = ROOT / "evidence" / "lean_rust_crosscheck.tsv"


def tri(cond: bool | None) -> str:
    if cond is None:
        return "N/A"
    return "PASS" if cond else "FAIL"


def main() -> int:
    cases = [
        ("source-small.tar.gz", "master", "fast_u8", "stream", 1, 1048576),
        ("source-small.tar.gz", "w3", "m3a_lin_composed", "stream", 1, 1048576),
        ("source-small.tar.gz", "w3", "w3_fast_bce_direct", "stream", 1, 1048576),
        ("source-small.tar.gz", "w5", "direct_1t", "stream", 1, 1048576),
        ("source-small.tar.gz", "w5", "direct_1t", "fresh", 1, 1048576),
        ("cal_wd-2.json.gz", "master", "par_m0", "stream", 4, 1048576),
        ("cal_wd-2.json.gz", "w3", "m3a_lin_composed", "stream", 4, 1048576),
        ("cal_wd-2.json.gz", "w3", "m3a_lin_composed", "fresh", 4, 1048576),
        ("cal_wd-2.json.gz", "w3", "m3a_lin_composed", "stream", 4, 131072),
        ("cal_wd-2.json.gz", "w5", "w5_candidate", "stream", 4, 131072),
        ("cal_wd-2.json.gz", "w5", "w5_candidate", "fresh", 4, 131072),
        ("cal_wd-2.json.gz", "w5", "direct_1t", "stream", 1, 1048576),
        ("cal_wd-2.json.gz", "w5", "split_direct_2t", "stream", 2, 1048576),
        ("cal_wd-2.json.gz", "w5", "highthread", "stream", 4, 131072),
        ("cal_wd-2.json.gz", "w5", "highthread", "fresh", 4, 131072),
        ("cg_wd-16.json.gz", "w5", "w5_candidate", "stream", 4, 1048576),
        ("cg_wd-16.json.gz", "w5", "w5_candidate", "fresh", 4, 1048576),
        ("cg_wd-16.json.gz", "w5", "highthread", "fresh", 4, 1048576),
        ("heldout-stored.gz", "w3", "m3a_lin_composed", "stream", 4, 1048576),
        ("heldout-stored.gz", "w5", "w5_candidate", "stream", 4, 1048576),
        ("heldout-stored.gz", "w5", "w5_candidate", "fresh", 4, 1048576),
        ("heldout-stored.gz", "w5", "highthread", "fresh", 4, 1048576),
        ("heldout-multimember.gz", "w3", "m3a_lin_composed", "stream", 4, 1048576),
        ("heldout-multimember.gz", "w5", "w5_candidate", "stream", 4, 1048576),
        ("heldout-multimember.gz", "w5", "w5_candidate", "fresh", 4, 1048576),
        ("cg_binary-8.tar.gz", "w3", "m3a_lin_composed", "stream", 4, 1048576),
        ("cg_binary-8.tar.gz", "w5", "w5_candidate", "stream", 4, 1048576),
        ("cg_binary-8.tar.gz", "w5", "w5_candidate", "fresh", 4, 1048576),
        ("cg_binary-8.tar.gz", "w5", "highthread", "fresh", 4, 1048576),
        ("binary.tar.gz", "w3", "m3a_lin_composed", "stream", 4, 1048576),
        ("binary.tar.gz", "w5", "w5_candidate", "stream", 4, 1048576),
        ("binary.tar.gz", "w5", "w5_candidate", "fresh", 4, 1048576),
        ("binary.tar.gz", "w5", "highthread", "fresh", 4, 1048576),
        ("binary.tar.gz", "w5", "split_direct_2t", "stream", 2, 1048576),
    ]

    thm_names = [
        "thm_output_conservation",
        "thm_crc_eq",
        "thm_token_m3a_vs_m0",
        "thm_ring_rewind_bound",
        "thm_6a_direct_after_death",
        "chk_6a_gated_off_fresh",
        "thm_pages_4k",
    ]
    stats = {k: [0, 0] for k in thm_names}  # [passed, applicable]

    rows = [
        "corpus\timpl\tarm\tresolved_impl\tresolved_arm\tdispatch_role\tmode\tthreads\tchunk_bytes\texact_verified\t"
        + "\t".join(thm_names)
        + "\textinct_6a_chunks\tring_rewinds\tring_stride_max\ttok_bytes\tfirst_touch_pages\trow_status"
    ]
    row_failures = 0
    with tempfile.TemporaryDirectory() as td:
        dag_p = Path(td) / "x.dag"
        for fname, impl_k, arm, mode, t, cb in cases:
            out = subprocess.check_output([
                str(DISTILLATE), "record", "--impl", impl_k, "--arm", arm, "--mode", mode,
                "--threads", str(t), "--chunk-bytes", str(cb),
                "--input", str(CORP / fname), "--dag-out", str(dag_p),
            ], text=True)
            d = json.loads(out)
            o = d["cost_ops"]
            chunks = d["chunks"]
            exact_ok = bool(d["exact_verified"])

            # 1. output_byte_conservation (global AND per-chunk; ALWAYS applicable)
            cons_global = (o["lit_syms"] + o["match_bytes"] + o["stored_bytes"] == o["output_bytes"])
            cons_chunks = all(c["lit_syms"] + c["match_bytes"] + c["stored_bytes"] == c["raw_bytes"] for c in chunks)
            cons_ok: bool | None = cons_global and cons_chunks

            # 2. crc_eq (ALWAYS applicable)
            crc_ok: bool | None = (o["crc_bytes"] == o["output_bytes"])

            # 3. m3a_vs_m0_aux_traffic_delta (strict biconditional ONLY on qualifying speculative token chunks)
            tok_qual = [
                c for c in chunks
                if c["speculative_token_chunk"]
                and not c["extinct_6a"]
                and (c["lit_syms"] + c["stored_bytes"] == c["token_lit_bytes"])
                and (c["raw_bytes"] == c["token_lit_bytes"] + c["match_bytes"])
            ]
            if tok_qual:
                tok_ok: bool | None = all(
                    (c["token_lit_bytes"] + 4 * c["token_cmds"] <= 2 * c["raw_bytes"])
                    == (4 * c["token_cmds"] <= c["raw_bytes"] + c["match_bytes"])
                    and c["token_cmds"] == c["match_cmds"] + c["sentinel_cmds"]
                    for c in tok_qual
                )
            else:
                tok_ok = None

            # 4. ring_linear_rewind_bound (ZERO SLACK per chunk using RingLinear)
            ring_qual = [c for c in chunks if c["uses_ring_linear"]]
            if ring_qual:
                rewind_ok: bool | None = all(
                    c["ring_copy_bytes"] == c["ring_rewinds"] * 65536
                    and c["ring_stride"] > 0
                    and c["ring_rewinds"] * c["ring_stride"] <= c["emitted_before_6a"]
                    for c in ring_qual
                )
            else:
                rewind_ok = None

            # 5. directAfterDeath_cost_saving (per extinguished chunk, ALL 4 Lean conclusions)
            ext_qual = [c for c in chunks if c["extinct_6a"]]
            if ext_qual:
                sixa_thm_ok: bool | None = all(
                    c["suffix_token_cmds"] == 0
                    and c["suffix_token_lit_bytes"] == 0
                    and c["suffix_marker_substs"] == 0
                    and c["suffix_replay_copies"] == 0
                    for c in ext_qual
                )
            else:
                sixa_thm_ok = None

            # 6. Implementation check: W5 highthread fresh ablation gates 6A OFF (N/A everywhere else)
            if d["resolved_impl"] == "w5" and d["resolved_arm"] == "highthread" and mode == "fresh":
                sixa_gate_ok: bool | None = (o["extinct_6a_chunks"] == 0)
            else:
                sixa_gate_ok = None

            # 7. streaming_vs_fresh_page_bound (ALWAYS applicable)
            if mode == "stream":
                pages_ok: bool | None = (o["first_touch_pages_4k"] == 0 and o["drop_pages_4k"] == 0)
            else:
                min_pages = (o["output_bytes"] + 4095) // 4096
                pages_ok = (
                    o["first_touch_pages_4k"] == o["drop_pages_4k"]
                    and o["first_touch_pages_4k"] >= min_pages
                    and o["output_bytes"] <= o["first_touch_pages_4k"] * 4096
                    and (o["output_bytes"] == 0 or o["first_touch_pages_4k"] > 0)
                )

            results = [cons_ok, crc_ok, tok_ok, rewind_ok, sixa_thm_ok, sixa_gate_ok, pages_ok]
            for name, val in zip(thm_names, results):
                if val is not None:
                    stats[name][1] += 1
                    if val:
                        stats[name][0] += 1

            row_ok = exact_ok and all(v is not False for v in results)
            if not row_ok:
                row_failures += 1
            tok_bytes = o["token_lit_bytes"] + 4 * o["token_cmds"]
            max_stride = max((c["ring_stride"] for c in chunks), default=0)
            rows.append(
                f"{fname}\t{impl_k}\t{arm}\t{d['resolved_impl']}\t{d['resolved_arm']}\t{d['dispatch_role']}\t"
                f"{mode}\t{t}\t{cb}\t{exact_ok}\t"
                + "\t".join(tri(v) for v in results)
                + f"\t{o['extinct_6a_chunks']}\t{o['ring_rewinds']}\t{max_stride}\t{tok_bytes}\t{o['first_touch_pages_4k']}\t"
                + ("PASS" if row_ok else "FAIL")
            )

    OUT_TSV.write_text("\n".join(rows) + "\n")
    print(f"LEAN-RUST STRICT CROSS-CHECK: {len(cases) - row_failures}/{len(cases)} rows 0-FAIL -> {OUT_TSV}")
    for name in thm_names:
        p, a = stats[name]
        print(f"  {name:28s}: {p}/{a} applicable PASS (N/A excluded from count)")
    if row_failures:
        for r in rows[1:]:
            if r.endswith("\tFAIL"):
                print("  FAILED:", r)
    return 0 if row_failures == 0 else 1


if __name__ == "__main__":
    raise SystemExit(main())
