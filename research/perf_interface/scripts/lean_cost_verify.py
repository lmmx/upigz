#!/usr/bin/env python3
"""Cross-check exact integer identities from lean/Upigz/CostSemantics.lean against
Rust distillate CostOps emitted by `upigz_distillate record`."""
from __future__ import annotations

import json
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DISTILLATE = ROOT / "distillate" / "target" / "release" / "upigz_distillate"
CORP = Path("/home/antigravity/upigz-perf-corpora")
OUT_TSV = ROOT / "evidence" / "lean_rust_crosscheck.tsv"


def main() -> int:
    cases = [
        ("source-small.tar.gz", "master", "fast_u8", "stream", 1, 1048576),
        ("source-small.tar.gz", "w3", "m3a_lin_composed", "stream", 1, 1048576),
        ("source-small.tar.gz", "w5", "direct_1t", "stream", 1, 1048576),
        ("source-small.tar.gz", "w5", "direct_1t", "fresh", 1, 1048576),
        ("cal_wd-2.json.gz", "master", "par_m0", "stream", 4, 1048576),
        ("cal_wd-2.json.gz", "w3", "m3a_lin_composed", "stream", 4, 1048576),
        ("cal_wd-2.json.gz", "w3", "m3a_lin_composed", "fresh", 4, 1048576),
        ("cal_wd-2.json.gz", "w3", "m3a_lin_composed", "stream", 4, 131072),
        ("cal_wd-2.json.gz", "w5", "direct_1t", "stream", 1, 1048576),
        ("cal_wd-2.json.gz", "w5", "split_direct_2t", "stream", 2, 1048576),
        ("cal_wd-2.json.gz", "w5", "highthread", "stream", 4, 1048576),
        ("cal_wd-2.json.gz", "w5", "highthread", "fresh", 4, 1048576),
        ("cg_wd-16.json.gz", "w5", "highthread", "stream", 4, 1048576),
        ("heldout-stored.gz", "w3", "m3a_lin_composed", "stream", 4, 1048576),
        ("heldout-stored.gz", "w5", "highthread", "stream", 4, 1048576),
        ("heldout-stored.gz", "w5", "highthread", "fresh", 4, 1048576),
        ("heldout-multimember.gz", "w3", "m3a_lin_composed", "stream", 4, 1048576),
        ("heldout-multimember.gz", "w5", "highthread", "stream", 4, 1048576),
        ("heldout-multimember.gz", "w5", "highthread", "fresh", 4, 1048576),
        ("binary.tar.gz", "w3", "m3a_lin_composed", "stream", 4, 1048576),
        ("binary.tar.gz", "w5", "highthread", "stream", 4, 1048576),
        ("binary.tar.gz", "w5", "highthread", "fresh", 4, 1048576),
        ("binary.tar.gz", "w5", "split_direct_2t", "stream", 2, 1048576),
    ]

    rows = [
        "corpus\timpl\tarm\tmode\tthreads\texact_verified\t"
        "thm_output_conservation\tthm_crc_eq\tthm_token_m3a_vs_m0\t"
        "thm_ring_rewind_192k\tthm_6a_no_extinct_fresh\tthm_pages_4k\t"
        "extinct_6a_chunks\tring_rewinds\ttok_bytes\tfirst_touch_pages\tstatus"
    ]
    failures = 0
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
            exact_ok = bool(d["exact_verified"])

            # 1. output_byte_conservation
            cons_ok = (o["lit_syms"] + o["match_bytes"] + o["stored_bytes"] == o["output_bytes"])
            crc_ok = (o["crc_bytes"] == o["output_bytes"])

            # 2. m3a_vs_m0_aux_traffic_delta (check iff identity on speculative token chunks)
            tok_bytes = o["token_lit_bytes"] + 4 * o["token_cmds"]
            # In single-chunk / direct-after-death, token_bytes can be 0; check Lean theorem iff directly:
            lhs = tok_bytes <= 2 * o["output_bytes"]
            # Exact Lean condition when output_bytes == tok_lits + match_bytes (+ direct bytes)
            rhs = (4 * o["token_cmds"] <= o["output_bytes"] + o["match_bytes"])
            if o["extinct_6a_chunks"] == 0 and o["token_cmds"] > 0 and (o["lit_syms"] + o["stored_bytes"] == o["token_lit_bytes"]):
                tok_ok = (lhs == rhs)
            else:
                tok_ok = tok_bytes <= 2 * o["output_bytes"]

            # 3. ring_linear_192k_rewind_bound: rewinds * 65536 <= output_bytes (+ per-chunk/stored slack)
            # Each chunk starts cursor at WINDOW and may store up to 65535 bytes; conservative bound checks
            # total ring copies match rewinds * 65536 bytes exactly and rewinds <= emitted / 65536 + n_chunks
            rewind_copy_exact = (o["ring_copy_bytes"] == o["ring_rewinds"] * 65536)
            rewind_bound_ok = rewind_copy_exact and (o["ring_rewinds"] <= (o["output_bytes"] // 65536) + o["chunks"])

            # 4. directAfterDeath_cost_saving: fresh mode for w5 highthread gates 6A OFF (extinct_6a == 0)
            if impl_k == "w5" and arm == "highthread" and mode == "fresh":
                sixa_ok = (o["extinct_6a_chunks"] == 0)
            else:
                sixa_ok = True

            # 5. streaming_vs_fresh_page_bound
            if mode == "stream":
                pages_ok = (o["first_touch_pages_4k"] == 0 and o["drop_pages_4k"] == 0)
            else:
                # Fresh allocates >= ceil(output_bytes / 4096) across member(s) (each non-empty member rounded up)
                min_pages = (o["output_bytes"] + 4095) // 4096
                pages_ok = (o["first_touch_pages_4k"] >= min_pages and o["drop_pages_4k"] >= min_pages)

            all_ok = exact_ok and cons_ok and crc_ok and tok_ok and rewind_bound_ok and sixa_ok and pages_ok
            if not all_ok:
                failures += 1
            rows.append(
                f"{fname}\t{impl_k}\t{arm}\t{mode}\t{t}\t{exact_ok}\t"
                f"{cons_ok}\t{crc_ok}\t{tok_ok}\t{rewind_bound_ok}\t{sixa_ok}\t{pages_ok}\t"
                f"{o['extinct_6a_chunks']}\t{o['ring_rewinds']}\t{tok_bytes}\t{o['first_touch_pages_4k']}\t"
                f"{'PASS' if all_ok else 'FAIL'}"
            )

    OUT_TSV.write_text("\n".join(rows) + "\n")
    print(f"LEAN-RUST CROSS-CHECK: {len(cases) - failures}/{len(cases)} PASS -> {OUT_TSV}")
    if failures:
        for r in rows[1:]:
            if r.endswith("\tFAIL"):
                print("  FAILED:", r)
    return 0 if failures == 0 else 1


if __name__ == "__main__":
    raise SystemExit(main())
