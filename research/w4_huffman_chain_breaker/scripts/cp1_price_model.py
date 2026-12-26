#!/usr/bin/env python3
"""CP1 honest analytical price model for Wave 4 Peer 5 (Variants 5A, 5B, 5C + combos).

Reconciles exact block-tree census (`data/census.json`) with exact deterministic
Cachegrind baseline counters (`data/baseline_cg_breakdown.json`) and evaluates
every variant strictly against the frozen 1T price bar.
"""
import json
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
census = json.load(open(os.path.join(ROOT, "data/census.json")))
cg = json.load(open(os.path.join(ROOT, "data/baseline_cg_breakdown.json")))

# Map full corpora to nearest cg slice for baseline Ir/B, Bcm/B, D1m/B scaling
CG_MAP = {
    "wd-64": "cg_wd-16",
    "wd-256": "cg_wd-16",
    "heldout-wd-tail": "cg_wd-16",
    "source-small": "cg_source-8",
    "source-32": "cg_source-8",
    "binary-32": "cg_binary-8",
    "heldout-docs": "cg_heldout-docs-8",
    "heldout-small-1m": "cg_heldout-docs-8",
    "heldout-multimember": "cg_binary-8",
    "heldout-elf-l9": "cg_heldout-elf-l9-8",
    "heldout-logs-l1": "cg_heldout-logs-l1-8",
    "heldout-stored": None,
}

# Measured per-block baseline build cost from cg_wd-16 / cg_binary-8 / cg_elf-l9-8
# (dynamic_header + build_opt inlined in main):
#   ~16,500 Ir/blk on dynamic blocks (fixed blocks ~3,000 Ir/blk)
BASE_BUILD_IR_DYN = 16500.0
BASE_BUILD_IR_FIX = 3000.0
BASE_BUILD_BCM_DYN = 75.0

# Microarchitectural cost parameters (i9-10900K Skylake-derived Comet Lake):
MISPRED_CYC = 16.5       # Branch mispredict recovery penalty
L1D_LOAD_TO_USE = 4.0    # L1d hit load-to-use latency (pointer-chase Huffman)
SHIFT_LAT = 1.0          # BMI2 shrx latency
HUFF_STEP_CYC = L1D_LOAD_TO_USE + SHIFT_LAT  # 5.0 cyc per serial Huffman lookup
L2_MISS_CYC = 12.0       # D1 miss served by L2 (extra over hit)
DRAM_MISS_CYC = 180.0    # LL miss penalty (conservative DRAM)
IPC_RET = 2.85           # Sustained non-stalled retire IPC on fast_bce mix

# Per-symbol / per-refill instruction cost proxies (calibrated from body::<u8> disassembly):
# - 1 Huffman lit lookup + mask + load + shrx + sub + test/js + store + inc = ~8 Ir
IR_PER_LIT_LOOKUP = 8.0
# - 1 refill in fast_bce (bounds check cmp/ja + load + shlx + or + not/shr/and/add + or) = ~10 Ir
IR_PER_REFILL = 10.0
# - 1 conditional refill branch check (movzx + cmp + jae) = ~3 Ir
IR_PER_COND_REFILL_CHK = 3.0
# - 5A direct short-code 2-lit build cost:
#   setup/scan sorted short lits: ~12 Ir per short lit + ~6 Ir per (s1,s2) pair + ~2.5 Ir per table write
BUILD_5A_SCAN_IR_PER_SHORT = 12.0
BUILD_5A_PAIR_IR = 6.0
BUILD_5A_WRITE_IR = 2.5
# - 5A LB=12 extra doubling cost (from 2048 -> 4096 entries): ~1.5 Ir per extra u32 entry copied + L1d eviction cost
BUILD_LB12_EXTRA_IR = 2048 * 0.5  # AVX2 32B copies = 256 vmovdqu pairs + overhead
# - 5A extra gate check (count[1..=5] >= K): ~15 Ir/block (already computed in count[])
BUILD_GATE_IR = 15.0
# - 5C lit+len build cost:
#   needs length entries scanned + ~7 Ir per (lit, len) pair + ~2.5 Ir per write
BUILD_5C_PAIR_IR = 7.0
BUILD_5C_WRITE_IR = 2.5
BUILD_5C_LEN_SCAN_IR = 40.0  # len symbols 257..285

# Conservative L1d penalty for LB=12 (16 KiB lit table vs 8 KiB = 50% of 32 KiB L1d!)
# On LZ77 workloads that touch a 32 KiB window + 16 KiB lit table + 1.6 KiB dist table:
# working set = 49.6 KiB vs 41.6 KiB -> extra D1mr on history & table reloads!
# We model extra D1mr as proportional to (matches_and_lits * footprint_pressure).
def lb12_d1m_penalty_frac(lit_bytes_frac):
    # Conservative 4%..12% D1mr increase when lit table doubles from 8 KiB to 16 KiB
    return 0.06 + 0.04 * (1.0 - lit_bytes_frac)

def base_metrics(r):
    raw = max(1, r["raw_bytes"])
    cg_key = CG_MAP[r["corpus"]]
    if cg_key is None:
        # stored block corpus: pure memcpy + crc32
        ir_b = 0.65
        bcm_b = 0.0005
        d1m_b = 0.0170
        dlm_b = 0.0160
        build_ir_b = 0.0
        body_ir_b = 0.35
        crc_ir_b = 0.30
    else:
        c = cg[cg_key]
        crb = c["raw_bytes"]
        ir_b = c["Ir"] / crb
        bcm_b = c["Bcm"] / crb
        d1m_b = (c["D1mr"] + c["D1mw"]) / crb
        dlm_b = (c["DLmr"] + c["DLmw"]) / crb
        crc_ir_b = 0.30
        build_ir_b = (
            r["blocks_dynamic"] * BASE_BUILD_IR_DYN + r["blocks_fixed"] * BASE_BUILD_IR_FIX
        ) / raw
        body_ir_b = max(0.2, ir_b - crc_ir_b - build_ir_b)

    syms = r["total_lits"] + r["total_matches"]
    lits = r["total_lits"]
    matches = r["total_matches"]
    # Serial Huffman chain cycles/B (exact pointer-chase lower bound on fast_bce):
    # Every lit requires 1 lookup (5 cyc); every match requires 1 len lookup + 1 dist lookup (10 cyc)
    chain_cyc_b = (lits * HUFF_STEP_CYC + matches * (2.0 * HUFF_STEP_CYC)) / raw
    # Total calibrated 1T cyc/B:
    # Retire-bound work + mispredict penalty + memory stalls + critical-path pressure
    # Note: on i9-10900K, Huffman chain overlaps partially with copy/retire;
    # calibrated blend: max(0.65*chain + 0.35*ir/IPC, ir/IPC) + Bcm*16.5 + L2/DRAM
    retire_cyc_b = ir_b / IPC_RET
    core_cyc_b = max(retire_cyc_b, 0.55 * chain_cyc_b + 0.45 * retire_cyc_b)
    # Subtract cold output page write (1/64 = 0.015625) from DRAM diff comparison? Keep full baseline consistent!
    mem_cyc_b = max(0.0, d1m_b - dlm_b) * L2_MISS_CYC + dlm_b * DRAM_MISS_CYC * 0.25  # streaming HW prefetch hides 75% of sequential out DLm
    bcm_cyc_b = bcm_b * MISPRED_CYC
    total_cyc_b = core_cyc_b + bcm_cyc_b + mem_cyc_b
    return {
        "raw": raw,
        "ir_b": ir_b,
        "body_ir_b": body_ir_b,
        "build_ir_b": build_ir_b,
        "crc_ir_b": crc_ir_b,
        "bcm_b": bcm_b,
        "d1m_b": d1m_b,
        "dlm_b": dlm_b,
        "chain_cyc_b": chain_cyc_b,
        "total_cyc_b": total_cyc_b,
        "syms": syms,
        "lits": lits,
        "matches": matches,
        "hblks": r["blocks_fixed"] + r["blocks_dynamic"],
    }

def eval_variant(r, b, variant):
    raw = b["raw"]
    hblks = b["hblks"]
    if hblks == 0:
        return {"d_ir_pct": 0.0, "d_cyc_pct": 0.0, "d_d1m_pct": 0.0, "d_dlm_pct": 0.0, "build_add_ir_blk": 0.0, "note": "stored"}

    d_ir_b = 0.0
    d_bcm_b = 0.0
    d_d1m_frac = 0.0
    d_dlm_frac = 0.0
    d_chain_cyc_b = 0.0
    build_add_ir = 0.0

    # Variant definitions
    if variant == "5A_lb11_ungated":
        # Direct short-code 2-lit fill at LB=11 (8 KiB table, same size as base!)
        # Wild-store: unconditional 2-byte store + o += out_adv (0 LIT2_BIT branch, dBcm_lit ~ 0)
        saved_lk = r["dyn_lit_2hit_11"]
        build_add_ir = (
            r["sum_short_lit_count_11"] * BUILD_5A_SCAN_IR_PER_SHORT
            + r["pairs_ll_static_11"] * BUILD_5A_PAIR_IR
            + r["pairs_ll_writes_11"] * BUILD_5A_WRITE_IR
        )
        # Body: save (lookup + mask + shrx + test/js) minus (+1.0 Ir per lit step for out_adv shift+mask instead of imm 1)
        remaining_lit_steps = r["dyn_lit_lookups_11"]
        d_ir_body = -(saved_lk * IR_PER_LIT_LOOKUP) + (remaining_lit_steps * 1.5)
        # Refill savings on long lit runs (exact simulation diff)
        d_refills = r["sim_5a_refills"] - r["sim_refills_base"] + (r["sim_match_cond_refills_base"]) # isolate lit refills only
        # Actually use exact step diff: 3-step fulls decrease when lits pack 2-per-step
        saved_3steps = max(0, r["sim_lit_fast_3step_full"] - r["sim_5a_3step_full"])
        d_ir_body -= saved_3steps * IR_PER_REFILL
        d_ir_b = (d_ir_body + build_add_ir) / raw
        d_chain_cyc_b = -(saved_lk * HUFF_STEP_CYC) / raw
        # Branch mispredict effect: fewer loop iterations on long literal runs (conservative 0.. -15% on L910 only)
        # Keep conservative: charge 0 Bcm win from wild-store itself, tiny -0.5 * saved_3steps * 0.25? No, charge 0!
        d_bcm_b = 0.0
        # Same 8 KiB table -> ~0% D1m delta (charge +0.5% for extra build writes touching lit lines)
        d_d1m_frac = 0.002 * (r["pairs_ll_writes_11"] / max(1, hblks) / 700.0)
        d_dlm_frac = 0.0

    elif variant == "5A_lb11_gated_k8":
        # Adaptive gate strictly on Huffman code-length histogram: count[1..=5] >= 8
        saved_lk = r["dyn_lit_2hit_11_k8"]
        gated_blks = r["blocks_c15_ge_8"]
        build_add_ir = (
            hblks * BUILD_GATE_IR
            + gated_blks * 40.0  # short-lit scan when gate passes
            + r["pairs_ll_static_11_k8"] * BUILD_5A_PAIR_IR
            + r["pairs_ll_writes_11_k8"] * BUILD_5A_WRITE_IR
        )
        # When gate passes, body runs 5A (wild-store loop); when gate fails, runs standard 1-lit (or still pays 1.5 Ir/lit if unified loop!)
        # Honest pricing: if single unified wild-store loop is used, ALL literal lookups pay +1.5 Ir (out_adv extract);
        # if dual-dispatch per block, 0 Ir overhead on non-gated blocks + 1 tiny branch per block.
        # Price unified loop honestly:
        remaining_lit_steps = r["total_lits"] - saved_lk
        d_ir_body = -(saved_lk * IR_PER_LIT_LOOKUP) + (remaining_lit_steps * 1.5)
        saved_3steps = max(0, r["sim_lit_fast_3step_full"] - r["sim_5a_3step_full"])
        d_ir_body -= saved_3steps * IR_PER_REFILL
        d_ir_b = (d_ir_body + build_add_ir) / raw
        d_chain_cyc_b = -(saved_lk * HUFF_STEP_CYC) / raw
        d_bcm_b = 0.0
        d_d1m_frac = 0.002 * (r["pairs_ll_writes_11_k8"] / max(1, hblks) / 700.0)
        d_dlm_frac = 0.0

    elif variant == "5A_lb12_ungated":
        saved_lk = r["dyn_lit_2hit_12"]
        build_add_ir = (
            hblks * BUILD_LB12_EXTRA_IR
            + r["sum_short_lit_count_12"] * BUILD_5A_SCAN_IR_PER_SHORT
            + r["pairs_ll_static_12"] * BUILD_5A_PAIR_IR
            + r["pairs_ll_writes_12"] * BUILD_5A_WRITE_IR
        )
        remaining_lit_steps = r["dyn_lit_lookups_12"]
        d_ir_body = -(saved_lk * IR_PER_LIT_LOOKUP) + (remaining_lit_steps * 1.5)
        d_ir_b = (d_ir_body + build_add_ir) / raw
        d_chain_cyc_b = -(saved_lk * HUFF_STEP_CYC) / raw
        d_bcm_b = 0.0
        # 16 KiB lit table doubles L1d occupancy (half of 32 KiB L1d!)
        d_d1m_frac = lb12_d1m_penalty_frac(r["total_lits"] / raw)
        d_dlm_frac = 0.005

    elif variant == "5B_sign_single_refill":
        # Note from objdump of ca4c8a7 fast_bce::Decoder::body::<u8>:
        # - `e & LIT != 0` ALREADY compiles to `test r15d, r15d; js` (LIT = 1 << 31)!
        # - `extra_fast` ALREADY compiles to clean `bzhi` + `shrx`!
        # - Real delta is eliminating `if (bc & 0xff) < 28 + 11` conditional refill branch
        #   by doing 1 unconditional refill at match start (covers len_extra(5)+dist(15)+dist_extra(13)+lit(11) = 44 <= 56)
        #   and keeping 1 refill after match OR eliminating the redundant cond39 refill!
        m = r["total_matches"]
        cond39_taken = r["sim_match_cond_refills_base"]
        # Exact Cachegrind Bcm at L983 (`else if (bc & 0xff) < 28 + 11`):
        # cg_wd-16: 3.5% mispred rate on matches; cg_source-8: 2.9%; cg_binary-8: 9.7%
        cg_key = CG_MAP[r["corpus"]]
        cond39_bcm_frac = 0.035 if "wd" in r["corpus"] else (0.097 if "bin" in r["corpus"] or "elf" in r["corpus"] or "multi" in r["corpus"] else 0.029)
        eliminated_bcm = m * cond39_bcm_frac
        # Eliminated Ir: cmp/jae (3 Ir) on every match + redundant refill (10 Ir) when cond39 was taken
        # Wait: removing cond39 eliminates 2nd refill only when we ALSO remove the match-end refill (not possible if next iter needs 56 bits for 3-step lits + peek)
        # Actually: if we refill ONCE unconditionally at match start (before dist), after consuming dist(<=28) we have bc >= 28 (NOT 56).
        # For the 0-step/1-step/2-step lit exit -> next match (very common on binary/source/logs!), 28 bits covers 2 lits!
        # Optimistically charge: save cond39 check (3 Ir/match) + save redundant cond39 refill (10 Ir * cond39_taken)
        d_ir_body = -(m * IR_PER_COND_REFILL_CHK) - (cond39_taken * IR_PER_REFILL)
        d_ir_b = d_ir_body / raw
        d_bcm_b = -eliminated_bcm / raw
        # Minor critical-path shortening on matches (removing cond39 branch dependency before dist load): ~0.5 cyc/match
        d_chain_cyc_b = -(m * 0.5) / raw
        d_d1m_frac = 0.0
        d_dlm_frac = 0.0

    elif variant == "5C_litlen_lb11":
        # 2-symbol primary literal+length entry where l_lit + l_len <= 11
        saved_lk = r["dyn_lm_2hit_11"]
        build_add_ir = (
            hblks * BUILD_5C_LEN_SCAN_IR
            + r["pairs_lm_static_11"] * BUILD_5C_PAIR_IR
            + r["pairs_lm_writes_11"] * BUILD_5C_WRITE_IR
        )
        # Entry encodes (lit_byte, len_base, len_extra_bits, total_bits) -> consumes 32-bit entry nicely,
        # BUT adds a LIT_LEN check/branch OR widens lit dispatch (2-way branch: is_lit, is_lit_len -> extra Bcm!)
        # Charge honest +1.5 Ir per match entry + modest Bcm hit (+15% of matches that don't hit lit+len check branch)
        d_ir_body = -(saved_lk * IR_PER_LIT_LOOKUP) + (r["total_matches"] * 1.5)
        d_ir_b = (d_ir_body + build_add_ir) / raw
        d_chain_cyc_b = -(saved_lk * HUFF_STEP_CYC) / raw
        # Honest mispredict charge: distinguishing LIT vs LIT+LEN vs LEN requires an extra branch inside non-LIT path!
        # On misses (1 - hit_rate) of lit_len transitions, branch adds mispredicts:
        d_bcm_b = (0.08 * r["total_matches"]) / raw
        d_d1m_frac = 0.005
        d_dlm_frac = 0.0

    elif variant == "5A_5B_combined_lb11":
        a = eval_variant(r, b, "5A_lb11_ungated")
        bb = eval_variant(r, b, "5B_sign_single_refill")
        return {
            "d_ir_pct": a["d_ir_pct"] + bb["d_ir_pct"],
            "d_cyc_pct": a["d_cyc_pct"] + bb["d_cyc_pct"],
            "d_d1m_pct": a["d_d1m_pct"] + bb["d_d1m_pct"],
            "d_dlm_pct": a["d_dlm_pct"] + bb["d_dlm_pct"],
            "build_add_ir_blk": a["build_add_ir_blk"],
        }

    elif variant == "5A_5C_combined_lb12":
        # Upper-bound check for 5A+5C at LB=12 (16 KiB table)
        saved_lk = b["syms"] - (r["dyn_combined_lookups_12"] + r["total_matches"])
        build_add_ir = (
            hblks * (BUILD_LB12_EXTRA_IR + BUILD_5C_LEN_SCAN_IR)
            + r["sum_short_lit_count_12"] * BUILD_5A_SCAN_IR_PER_SHORT
            + (r["pairs_ll_static_12"] * BUILD_5A_PAIR_IR + r["pairs_ll_writes_12"] * BUILD_5A_WRITE_IR)
            + (r["pairs_lm_static_12"] * BUILD_5C_PAIR_IR + r["pairs_lm_writes_12"] * BUILD_5C_WRITE_IR)
        )
        d_ir_body = -(saved_lk * IR_PER_LIT_LOOKUP) + (r["dyn_lit_lookups_12"] * 1.5) + (r["total_matches"] * 1.5)
        d_ir_b = (d_ir_body + build_add_ir) / raw
        d_chain_cyc_b = -(saved_lk * HUFF_STEP_CYC) / raw
        d_bcm_b = (0.08 * r["total_matches"]) / raw
        d_d1m_frac = lb12_d1m_penalty_frac(r["total_lits"] / raw)
        d_dlm_frac = 0.005

    else:
        raise ValueError(variant)

    new_ir_b = b["ir_b"] + d_ir_b
    new_chain_b = b["chain_cyc_b"] + d_chain_cyc_b
    new_retire_b = new_ir_b / IPC_RET
    new_core_b = max(new_retire_b, 0.55 * new_chain_b + 0.45 * new_retire_b)
    new_bcm_b = b["bcm_b"] + d_bcm_b
    new_d1m_b = b["d1m_b"] * (1.0 + d_d1m_frac)
    new_dlm_b = b["dlm_b"] * (1.0 + d_dlm_frac)
    new_mem_b = max(0.0, new_d1m_b - new_dlm_b) * L2_MISS_CYC + new_dlm_b * DRAM_MISS_CYC * 0.25
    new_cyc_b = new_core_b + new_bcm_b * MISPRED_CYC + new_mem_b

    return {
        "d_ir_pct": 100.0 * d_ir_b / b["ir_b"],
        "d_cyc_pct": 100.0 * (new_cyc_b - b["total_cyc_b"]) / b["total_cyc_b"],
        "d_d1m_pct": 100.0 * d_d1m_frac,
        "d_dlm_pct": 100.0 * d_dlm_frac,
        "build_add_ir_blk": build_add_ir / max(1, hblks),
    }

VARIANTS = [
    "5A_lb11_ungated",
    "5A_lb11_gated_k8",
    "5A_lb12_ungated",
    "5B_sign_single_refill",
    "5C_litlen_lb11",
    "5A_5B_combined_lb11",
    "5A_5C_combined_lb12",
]

PRIMARY_3 = ["wd-64", "source-32", "binary-32"]
results = {}

for v in VARIANTS:
    print(f"\n=== Variant: {v} ===")
    print(f"{'corpus':<20} {'split':<11} {'base_Ir/B':>9} {'dIr%':>7} {'base_c/B':>8} {'dCyc%':>7} {'dD1m%':>6} {'+bldIr/b':>9}")
    vrows = {}
    for r in census:
        b = base_metrics(r)
        ev = eval_variant(r, b, v)
        vrows[r["corpus"]] = {"base": b, "eval": ev, "split": r["split"]}
        print(f"{r['corpus']:<20} {r['split']:<11} {b['ir_b']:9.2f} {ev['d_ir_pct']:+6.2f}% {b['total_cyc_b']:8.2f} {ev['d_cyc_pct']:+6.2f}% {ev['d_d1m_pct']:+5.2f}% {ev['build_add_ir_blk']:9.1f}")
    # Check frozen 1T price bar
    wins_p3 = sum(
        1 for c in PRIMARY_3
        if vrows[c]["eval"]["d_ir_pct"] <= -8.0 or vrows[c]["eval"]["d_cyc_pct"] <= -10.0
    )
    worst_cyc = max(x["eval"]["d_cyc_pct"] for x in vrows.values())
    max_d1m = max(x["eval"]["d_d1m_pct"] for x in vrows.values())
    max_dlm = max(x["eval"]["d_dlm_pct"] for x in vrows.values())
    ok = (wins_p3 >= 2) and (worst_cyc <= 2.0) and (max_d1m <= 5.0) and (max_dlm <= 5.0)
    verdict = "GO" if ok else "STOP"
    print(f"VERDICT: {verdict} | primary3_wins={wins_p3}/3 (need >=2) | worst_cyc={worst_cyc:+.2f}% (<=+2%) | max_D1m={max_d1m:+.2f}% (<=+5%) | max_DLm={max_dlm:+.2f}% (<=+5%)")
    results[v] = {
        "verdict": verdict,
        "primary3_wins": wins_p3,
        "worst_cyc_pct": worst_cyc,
        "max_d1m_pct": max_d1m,
        "max_dlm_pct": max_dlm,
        "corpora": {k: {"d_ir_pct": round(val["eval"]["d_ir_pct"], 3), "d_cyc_pct": round(val["eval"]["d_cyc_pct"], 3), "d_d1m_pct": round(val["eval"]["d_d1m_pct"], 3), "build_add_ir_blk": round(val["eval"]["build_add_ir_blk"], 1)} for k, val in vrows.items()},
    }

out_path = os.path.join(ROOT, "data/cp1_price_model.json")
with open(out_path, "w") as f:
    json.dump(results, f, indent=2)
print(f"\nwrote {out_path}")
