#!/usr/bin/env python3
"""Quantitative work, memory-traffic, page-fault, and critical-path cost model for upigz.

Follows lmmx/mibz2's cost-map / cost-planner / "Records by the book" methodology:
every parameter carries an explicit provenance tag (MEASURED_REPO, ARCH_SPEC,
EXTERNAL_ANCHOR_MIBZ2, INFERRED, or PARAMETRIC_CENSUS), and every candidate
design is priced end-to-end across all stages in both fresh-output whole-member
and streaming bounded-buffer modes.

Usage:
    python3 research/cost_model/model.py summary
    python3 research/cost_model/model.py ceilings [--corpus wikidata_6]
    python3 research/cost_model/model.py breakeven [--corpus wikidata_6] [--census path.json]
    python3 research/cost_model/model.py budgets
    python3 research/cost_model/model.py validate
    python3 research/cost_model/model.py export [--out research/cost_model/baseline_predictions.json]
"""

from __future__ import annotations

import argparse
import dataclasses
from dataclasses import dataclass, field
import json
import math
from pathlib import Path
from typing import Dict, List, Optional, Tuple


# ---------------------------------------------------------------------------
# Provenance tags
# ---------------------------------------------------------------------------

MEASURED_REPO = "MEASURED_REPO"
ARCH_SPEC = "ARCH_SPEC"
EXTERNAL_ANCHOR_MIBZ2 = "EXTERNAL_ANCHOR_MIBZ2"
INFERRED = "INFERRED"
PARAMETRIC_CENSUS = "PARAMETRIC_CENSUS"

WINDOW_BYTES = 32768
PAGE_4K = 4096
PAGE_2M = 2 * 1024 * 1024


# ---------------------------------------------------------------------------
# Host architectural specs
# ---------------------------------------------------------------------------

@dataclass(frozen=True)
class HostSpec:
    name: str
    cores: int
    threads: int
    ghz_all_core: float
    ghz_1core: float
    l1d_bytes: int
    l2_bytes: int
    l3_bytes: int
    dram_rw_gbs_low: float
    dram_rw_gbs: float
    dram_rw_gbs_high: float
    # Linux 4 KiB fresh-output anonymous page fault (cycles per 4 KiB page)
    pf_4k_kernel_cyc: float
    pf_4k_user_cyc: float
    # Effective serialized fault-lock throughput ceiling (ns per 4 KiB fault)
    # under concurrent multi-core first-touch.
    # Low/optimistic: per-CPU pageset scaling (~100 ns/4KiB -> ~41 GB/s cap).
    # Central: moderate mmap_lock/zone->lock contention (~300 ns/4KiB -> ~13.7 GB/s).
    # High: heavy serialized lock contention (~600 ns/4KiB -> ~6.8 GB/s).
    pf_4k_lock_ns_opt: float
    pf_4k_lock_ns: float
    pf_4k_lock_ns_pess: float
    # THP 2 MiB fault trap overhead (cycles per 2 MiB) + kernel page zeroing (cyc/B)
    pf_2m_trap_cyc: float
    thp_zero_cyc_per_b: float
    # munmap / TLB shootdown / page release on drop (ns/B on critical path, serialized)
    munmap_ns_per_b: float
    # SMT scaling factor when t > cores (compute-bound, latency-hiding workload)
    smt_gain: float
    provenance: str

    @property
    def pf_4k_total_cyc(self) -> float:
        return self.pf_4k_kernel_cyc + self.pf_4k_user_cyc

    @property
    def pf_4k_cyc_per_b(self) -> float:
        return self.pf_4k_total_cyc / PAGE_4K

    def ghz_at(self, t: int) -> float:
        return self.ghz_1core if t <= 1 else self.ghz_all_core

    def eff_cores(self, t: int, sync_overhead: float = 0.015, serial_frac: float = 0.0) -> float:
        """Effective compute parallelism accounting for SMT, sync, and Amdahl."""
        if t <= 1:
            return 1.0
        phys = min(t, self.cores)
        if t > self.cores:
            smt_frac = min(1.0, (t - self.cores) / max(1, self.threads - self.cores))
            raw = phys * (1.0 + (self.smt_gain - 1.0) * smt_frac)
        else:
            raw = float(phys)
        # Mild coordination/wake/cache-coherence penalty scaling with active threads
        eff = raw / (1.0 + sync_overhead * (min(t, self.threads) - 1))
        if serial_frac > 0.0:
            eff = 1.0 / (serial_frac + (1.0 - serial_frac) / eff)
        return eff


HOSTS: Dict[str, HostSpec] = {
    "i9_10900k": HostSpec(
        name="Intel Core i9-10900K (10C/20T, DDR4 dual-channel)",
        cores=10,
        threads=20,
        ghz_all_core=4.9,
        ghz_1core=5.2,
        l1d_bytes=32 * 1024,
        l2_bytes=256 * 1024,
        l3_bytes=20 * 1024 * 1024,
        dram_rw_gbs_low=32.0,
        dram_rw_gbs=35.0,
        dram_rw_gbs_high=38.0,
        pf_4k_kernel_cyc=3049.0,  # mibz2 measured i9
        pf_4k_user_cyc=892.0,     # mibz2 measured i9
        pf_4k_lock_ns_opt=100.0,
        pf_4k_lock_ns=300.0,
        pf_4k_lock_ns_pess=600.0,
        pf_2m_trap_cyc=4200.0,    # ~1 trap per 2 MiB -> 0.002 cyc/B
        thp_zero_cyc_per_b=0.35,  # kernel clear_page still zeroes 2 MiB
        munmap_ns_per_b=0.045,    # ~184 ns/4KiB serialized page free + TLB shootdown est.
        smt_gain=1.22,
        provenance=f"{ARCH_SPEC} + {EXTERNAL_ANCHOR_MIBZ2}",
    ),
    "research_host_s1": HostSpec(
        name="Research VM session 1-2 (4-vCPU Xeon, pre-restart)",
        cores=4,
        threads=4,
        ghz_all_core=2.1,
        ghz_1core=2.1,
        l1d_bytes=48 * 1024,
        l2_bytes=2 * 1024 * 1024,
        l3_bytes=32 * 1024 * 1024,
        dram_rw_gbs_low=18.0,
        dram_rw_gbs=24.0,
        dram_rw_gbs_high=30.0,
        pf_4k_kernel_cyc=3049.0,
        pf_4k_user_cyc=892.0,
        pf_4k_lock_ns_opt=250.0,
        pf_4k_lock_ns=550.0,
        pf_4k_lock_ns_pess=900.0,
        pf_2m_trap_cyc=4200.0,
        thp_zero_cyc_per_b=0.45,
        munmap_ns_per_b=0.08,
        smt_gain=1.0,
        provenance=f"{MEASURED_REPO} (2.1 GHz nominal, shared VM; indicative only)",
    ),
    "research_host_s2": HostSpec(
        name="Research VM post-restart (4-vCPU Xeon, effective ~2.85 GHz)",
        cores=4,
        threads=4,
        ghz_all_core=2.85,
        ghz_1core=2.85,
        l1d_bytes=48 * 1024,
        l2_bytes=2 * 1024 * 1024,
        l3_bytes=32 * 1024 * 1024,
        dram_rw_gbs_low=22.0,
        dram_rw_gbs=28.0,
        dram_rw_gbs_high=34.0,
        pf_4k_kernel_cyc=3049.0,
        pf_4k_user_cyc=892.0,
        pf_4k_lock_ns_opt=220.0,
        pf_4k_lock_ns=480.0,
        pf_4k_lock_ns_pess=800.0,
        pf_2m_trap_cyc=4200.0,
        thp_zero_cyc_per_b=0.40,
        munmap_ns_per_b=0.06,
        smt_gain=1.0,
        provenance=f"{INFERRED} (libdeflate jump 1.496/1.106=1.353x vs s1; indicative only)",
    ),
    "ci_epyc_7763": HostSpec(
        name="CI Runner AMD EPYC 7763 (4 vCPU)",
        cores=4,
        threads=4,
        ghz_all_core=3.2,
        ghz_1core=3.2,
        l1d_bytes=32 * 1024,
        l2_bytes=512 * 1024,
        l3_bytes=32 * 1024 * 1024,
        dram_rw_gbs_low=18.0,
        dram_rw_gbs=24.0,
        dram_rw_gbs_high=32.0,
        pf_4k_kernel_cyc=3200.0,
        pf_4k_user_cyc=950.0,
        pf_4k_lock_ns_opt=250.0,
        pf_4k_lock_ns=600.0,
        pf_4k_lock_ns_pess=1100.0,
        pf_2m_trap_cyc=4500.0,
        thp_zero_cyc_per_b=0.45,
        munmap_ns_per_b=0.08,
        smt_gain=1.0,
        provenance=f"{MEASURED_REPO} (bench-results 7e092a6; 3.2 GHz effective boost {INFERRED})",
    ),
}


# ---------------------------------------------------------------------------
# Corpus profiles (parameterized for Wave 1 census plug-in)
# ---------------------------------------------------------------------------

@dataclass(frozen=True)
class CorpusProfile:
    name: str
    comp_ratio: float              # raw bytes / compressed bytes
    symbols_per_byte: float        # Huffman symbols per output byte
    literal_share: float           # fraction of symbols that are literals
    mean_match_len: float          # mean LZ77 match length (bytes)
    match_bytes_share: float       # fraction of output bytes from matches
    dist_lt8_share: float          # fraction of matches with distance < 8
    raw_bytes_per_block: float     # mean dynamic block raw output bytes
    # Cachegrind-measured libdeflate instructions/byte (hdr+build + hot loop)
    libdef_hot_insn_per_b: float
    libdef_hdr_insn_per_b: float
    libdef_ipc: float              # sustained IPC on x86-64-v3 out-of-order core
    # Upigz speculative marker properties
    marker_frac: float             # fraction of output bytes that are window markers
    markers_die: bool              # true if markers die out well inside typical chunks
    marker_death_mib: float        # median offset (MiB) where last marker occurs
    mean_marker_run_b: float       # mean contiguous marker run length (bytes)
    distinct_win_refs: int         # distinct 32 KiB window slots referenced
    # Default chunk size (compressed bytes)
    chunk_comp_bytes: int = 1024 * 1024
    # Relative igzip decode speed vs libdeflate (>1 means igzip faster)
    igzip_vs_libdef_speed: float = 0.87
    # Measured Wave 1 split-lane token footprint (B/B output; None falls back to 2.0 * sym/B)
    tok_b_per_b: Optional[float] = None
    # Measured Wave 1 backward reachability of final 32 KiB Phi_k (census-redecode)
    backward_reach_byte_frac: float = 0.05
    backward_reach_tok_frac: float = 0.03
    provenance: str = ""

    @property
    def chunk_raw_bytes(self) -> float:
        return self.chunk_comp_bytes * self.comp_ratio

    @property
    def libdef_insn_per_b(self) -> float:
        return self.libdef_hot_insn_per_b + self.libdef_hdr_insn_per_b

    @property
    def libdef_cyc_per_b(self) -> float:
        return self.libdef_insn_per_b / self.libdef_ipc

    @property
    def libdef_hdr_frac(self) -> float:
        return self.libdef_hdr_insn_per_b / self.libdef_insn_per_b

    def apply_census(self, census: dict) -> "CorpusProfile":
        """Override fields cleanly from a flat dict or Wave 1 census.json entry."""
        allowed = {f.name for f in dataclasses.fields(self)}
        updates = {k: v for k, v in census.items() if k in allowed and k != "name"}
        # Support nested schema emitted by redecode_census data/census.json
        if census.get("comp_bytes") and census.get("raw_bytes"):
            updates["comp_ratio"] = census["raw_bytes"] / census["comp_bytes"]
        if census.get("chunk_bytes"):
            updates["chunk_comp_bytes"] = int(census["chunk_bytes"])
        lz = census.get("lz77")
        if isinstance(lz, dict):
            if "symbols_per_byte" in lz:
                updates["symbols_per_byte"] = float(lz["symbols_per_byte"])
            if "literal_token_share" in lz:
                updates["literal_share"] = float(lz["literal_token_share"])
            if "match_byte_share" in lz:
                updates["match_bytes_share"] = float(lz["match_byte_share"])
            if "dist_lt_8_frac" in lz:
                updates["dist_lt8_share"] = float(lz["dist_lt_8_frac"])
            if lz.get("matches") and lz.get("match_bytes"):
                updates["mean_match_len"] = float(lz["match_bytes"]) / float(lz["matches"])
        blks = census.get("blocks")
        if isinstance(blks, dict) and blks.get("out_bytes_mean"):
            updates["raw_bytes_per_block"] = float(blks["out_bytes_mean"])
        mk = census.get("markers")
        if isinstance(mk, dict):
            if "density" in mk:
                updates["marker_frac"] = float(mk["density"])
            if "run_len_mean" in mk:
                updates["mean_marker_run_b"] = float(mk["run_len_mean"])
            if "body_win_refs_mean" in mk:
                updates["distinct_win_refs"] = int(round(mk["body_win_refs_mean"]))
            if "dead_before_phi_frac" in mk:
                dead_frac = float(mk["dead_before_phi_frac"])
                updates["markers_die"] = dead_frac >= 0.5
                if dead_frac >= 0.5 and mk.get("dead_phi_offset_p50"):
                    updates["marker_death_mib"] = float(mk["dead_phi_offset_p50"]) / (1024 * 1024)
        br = census.get("backward_reachability")
        if isinstance(br, dict):
            if "reachable_byte_frac_pooled" in br:
                updates["backward_reach_byte_frac"] = float(br["reachable_byte_frac_pooled"])
            if "reachable_token_frac_pooled" in br:
                updates["backward_reach_tok_frac"] = float(br["reachable_token_frac_pooled"])
        updates["provenance"] = f"{self.provenance} + {PARAMETRIC_CENSUS}(wave1)"
        return dataclasses.replace(self, **updates)


CORPORA: Dict[str, CorpusProfile] = {
    "wikidata_6": CorpusProfile(
        name="wikidata_6",
        comp_ratio=6.694,              # wd-256: 268385295 / 40095641 (wd-64: 6.609)
        symbols_per_byte=0.1217,       # census-redecode wd-64 1 MiB (wd-256 1 MiB: 0.1195)
        literal_share=0.691,           # census-redecode wd-64 1 MiB
        mean_match_len=24.33,          # token-summary wd-64 1 MiB
        match_bytes_share=0.916,
        dist_lt8_share=0.0137,
        raw_bytes_per_block=35324.0,   # census-redecode wd-64 1 MiB mean block size
        libdef_hot_insn_per_b=278e6 / 67098933.0,  # 4.143 insn/B (cachegrind)
        libdef_hdr_insn_per_b=17e6 / 67098933.0,   # 0.253 insn/B (cachegrind)
        libdef_ipc=2.32,               # 4.396 / (2.1 / 1.106) from sota-wikidata
        marker_frac=0.314,             # census-redecode wd-64 1 MiB (wd-256 1 MiB: 0.413)
        markers_die=False,             # 0/38 dead_before_phi on wd-256 1 MiB
        marker_death_mib=1024.0,
        mean_marker_run_b=2.995,       # sparse-direct & census-redecode wd-64 1 MiB
        distinct_win_refs=4411,        # body_win_refs_mean; |activeDom(Phi_k)| = 14.8!
        chunk_comp_bytes=1024 * 1024,
        igzip_vs_libdef_speed=0.856,   # sota-wikidata: 0.947 / 1.106
        tok_b_per_b=0.2347,            # token-summary v2 wd-64 1 MiB (lits 0.0841 + cmds 0.1506)
        backward_reach_byte_frac=0.0292,  # census-redecode wd-256 1 MiB (wd-64 1 MiB: 0.0186)
        backward_reach_tok_frac=0.0170,   # census-redecode wd-256 1 MiB (wd-64 1 MiB: 0.0151)
        provenance=f"{MEASURED_REPO} (sota-wikidata, W1 census-redecode, W1 token-summary v2)",
    ),
    "zbmath": CorpusProfile(
        name="zbmath",
        comp_ratio=6.641,              # 10765271040 / 1621106686
        symbols_per_byte=0.095,        # INFERRED placeholder (pending zbmath census)
        literal_share=0.68,            # INFERRED placeholder
        mean_match_len=31.0,           # INFERRED placeholder
        match_bytes_share=0.935,       # INFERRED placeholder
        dist_lt8_share=0.012,          # INFERRED placeholder
        raw_bytes_per_block=55000.0,   # INFERRED placeholder
        libdef_hot_insn_per_b=3.20,    # INFERRED from zbmath-race igzip 1.449 GB/s
        libdef_hdr_insn_per_b=0.22,
        libdef_ipc=2.35,
        marker_frac=0.22,              # INFERRED placeholder (pending zbmath census)
        markers_die=False,
        marker_death_mib=1024.0,
        mean_marker_run_b=2.2,
        distinct_win_refs=3500,
        chunk_comp_bytes=1024 * 1024,
        igzip_vs_libdef_speed=0.95,    # TTL text, high match density
        tok_b_per_b=None,              # falls back to 2.0 * sym/B (calibrated from Wikidata 1.93 B/sym)
        backward_reach_byte_frac=0.03,
        backward_reach_tok_frac=0.02,
        provenance=f"{MEASURED_REPO} (zbmath-race ratio) + {INFERRED} (pending zbmath census)",
    ),
    "source_6": CorpusProfile(
        name="source_6",
        # Actual /home/antigravity/upigz-corpora/source.tar.gz = 1423360 / 387871 = 3.670x!
        # NOTE: session-1's 64 MiB source corpus (sym/B=0.237, libdef 8.69 insn/B, sota-source
        # 0.657 GB/s) is DISTINCT from this tiny 1.42 MiB source.tar.gz (1 spec chunk at 256 KiB,
        # sym/B=0.1201). Do NOT conflate the two when reading W1 census results.
        comp_ratio=3.670,
        symbols_per_byte=0.237,        # session-1 64 MiB source census (tiny source.tar.gz: 0.1201)
        literal_share=0.623,
        mean_match_len=9.6,
        match_bytes_share=0.853,
        dist_lt8_share=0.032,
        raw_bytes_per_block=45000.0,   # session-1 64 MiB source: 30-60 KB
        libdef_hot_insn_per_b=569e6 / 67108864.0,  # 8.479 insn/B (session-1 64 MiB cachegrind)
        libdef_hdr_insn_per_b=14e6 / 67108864.0,   # 0.209 insn/B (session-1 64 MiB cachegrind)
        libdef_ipc=2.72,               # 8.687 / (2.1 / 0.657) from sota-source (64 MiB)
        marker_frac=0.06,              # dies median 1.6 MiB on 64 MiB source
        markers_die=True,
        marker_death_mib=1.6,          # session-1 64 MiB source
        mean_marker_run_b=2.16,        # census-redecode source.tar.gz 256 KiB
        distinct_win_refs=3694,        # census-redecode source.tar.gz 256 KiB
        chunk_comp_bytes=1024 * 1024,
        igzip_vs_libdef_speed=0.886,   # sota-source: 0.582 / 0.657
        tok_b_per_b=0.4169,            # token-summary v2 source.tar.gz 64 KiB
        backward_reach_byte_frac=0.1412,  # census-redecode source.tar.gz 256 KiB
        backward_reach_tok_frac=0.1771,   # census-redecode source.tar.gz 256 KiB
        provenance=f"{MEASURED_REPO} (actual source.tar.gz ratio=3.670x, W1 token-summary; s1 64 MiB libdef/sym distinct)",
    ),
    "binary_6": CorpusProfile(
        name="binary_6",
        # Actual /home/antigravity/upigz-corpora/binary.tar.gz = 17428480 / 4914340 = 3.546x!
        comp_ratio=3.546,
        symbols_per_byte=0.2028,       # census-redecode binary.tar.gz 512 KiB (s1 64 MiB: 0.249)
        literal_share=0.673,           # census-redecode binary.tar.gz 512 KiB
        mean_match_len=12.70,          # token-summary v2 binary 256 KiB
        match_bytes_share=0.863,
        dist_lt8_share=0.0272,
        raw_bytes_per_block=40415.0,   # census-redecode binary.tar.gz 512 KiB
        libdef_hot_insn_per_b=589e6 / 67108864.0,  # 8.777 insn/B (session-1 cachegrind)
        libdef_hdr_insn_per_b=29e6 / 67108864.0,   # 0.432 insn/B (session-1 cachegrind)
        libdef_ipc=2.39,               # 9.209 / (2.1 / 0.546) from sota-binary
        marker_frac=0.046,             # census-redecode binary 512 KiB (1 MiB: 0.0195; 256 KiB: 0.143)
        markers_die=True,
        marker_death_mib=0.5,          # dead_before_phi=100% at >=512 KiB (median 166 KiB)
        mean_marker_run_b=2.38,
        distinct_win_refs=1987,
        chunk_comp_bytes=1024 * 1024,
        igzip_vs_libdef_speed=0.870,   # sota-binary: 0.475 / 0.546
        tok_b_per_b=0.4108,            # token-summary v2 binary.tar.gz 256 KiB
        backward_reach_byte_frac=0.0229,  # census-redecode binary.tar.gz 1 MiB
        backward_reach_tok_frac=0.0202,   # census-redecode binary.tar.gz 1 MiB
        provenance=f"{MEASURED_REPO} (actual binary.tar.gz ratio=3.546x, W1 census-redecode, W1 token-summary v2)",
    ),
}


# ---------------------------------------------------------------------------
# Memory modes
# ---------------------------------------------------------------------------

@dataclass(frozen=True)
class MemoryMode:
    name: str
    description: str
    fresh_pages: bool
    page_size: int                 # 4096 or 2*1024*1024
    eager_zero: bool               # src/main.rs:531 vec![0; want_len + 128K]
    resize_double_defect: bool     # src/fast.rs:601 resize(out.len()*2) at end
    include_drop: bool             # include munmap / TLB shootdown
    # DRAM bytes per output byte for writing final u8 output buffer
    output_dram_b_per_b_low: float
    output_dram_b_per_b: float
    output_dram_b_per_b_high: float
    # Extra kernel write copy (0 for /dev/null or in-memory, 1.0 for pipe/file)
    sink_copy_b_per_b: float = 0.0
    sink_cpu_cyc_per_b: float = 0.0
    # Whether output pages suffer mmap_lock/zone->lock contention
    lock_contended: bool = False
    # For streaming reused mode: whether buffers stay warm in L3 across passes
    streaming_reused: bool = False
    # Whether end-to-end CLI std::fs::read + inp.resize + par::stream sync/warmup applies
    cli_stream_overhead: bool = False


MEMORY_MODES: Dict[str, MemoryMode] = {
    "in_memory_warm": MemoryMode(
        name="in_memory_warm",
        description="Warm preallocated in-memory buffers, no CRC/write syscall (matches sota-* / par-big)",
        fresh_pages=False,
        page_size=PAGE_4K,
        eager_zero=False,
        resize_double_defect=False,
        include_drop=False,
        output_dram_b_per_b_low=1.0,
        output_dram_b_per_b=1.5,
        output_dram_b_per_b_high=2.0,
        sink_copy_b_per_b=0.0,
        sink_cpu_cyc_per_b=0.0,
        lock_contended=False,
        streaming_reused=True,
        cli_stream_overhead=False,
    ),
    "streaming_reused": MemoryMode(
        name="streaming_reused",
        description="Bounded recycled pool (cap=t+2), warm pages, /dev/null sink (no CLI fs::read)",
        fresh_pages=False,
        page_size=PAGE_4K,
        eager_zero=False,
        resize_double_defect=False,
        include_drop=False,
        output_dram_b_per_b_low=1.0,   # clean writeback or movnt
        output_dram_b_per_b=1.5,       # partial L3 write-combine / eviction
        output_dram_b_per_b_high=2.0,  # regular RFO + writeback on large chunks
        sink_copy_b_per_b=0.0,
        sink_cpu_cyc_per_b=0.08,       # write() syscall to /dev/null amortized
        lock_contended=False,
        streaming_reused=True,
        cli_stream_overhead=False,
    ),
    "streaming_cli": MemoryMode(
        name="streaming_cli",
        description="End-to-end CLI bounded pool (cap=t+2), std::fs::read + par::stream sync + /dev/null sink",
        fresh_pages=False,
        page_size=PAGE_4K,
        eager_zero=False,
        resize_double_defect=False,
        include_drop=False,
        output_dram_b_per_b_low=1.0,
        output_dram_b_per_b=1.5,
        output_dram_b_per_b_high=2.0,
        sink_copy_b_per_b=0.0,
        sink_cpu_cyc_per_b=0.14,       # write() + BufWriter + coordinator overhead
        lock_contended=False,
        streaming_reused=True,
        cli_stream_overhead=True,
    ),
    "fresh_4k_call_only": MemoryMode(
        name="fresh_4k_call_only",
        description="Fresh anonymous 4 KiB whole-member output, call-only (excludes drop/munmap)",
        fresh_pages=True,
        page_size=PAGE_4K,
        eager_zero=False,
        resize_double_defect=False,
        include_drop=False,
        output_dram_b_per_b_low=1.0,   # zero-page overwritten hot in L1/L2 -> 1 WB
        output_dram_b_per_b=1.5,       # central: mixed hot + spilled RFO/WB
        output_dram_b_per_b_high=2.0,  # evicted before overwrite -> RFO + WB
        sink_copy_b_per_b=0.0,
        sink_cpu_cyc_per_b=0.0,
        lock_contended=True,
        streaming_reused=False,
    ),
    "fresh_4k_drop_included": MemoryMode(
        name="fresh_4k_drop_included",
        description="Fresh anonymous 4 KiB whole-member output, drop/munmap included (mibz2 rule)",
        fresh_pages=True,
        page_size=PAGE_4K,
        eager_zero=False,
        resize_double_defect=False,
        include_drop=True,
        output_dram_b_per_b_low=1.0,
        output_dram_b_per_b=1.5,
        output_dram_b_per_b_high=2.0,
        sink_copy_b_per_b=0.0,
        sink_cpu_cyc_per_b=0.0,
        lock_contended=True,
        streaming_reused=False,
    ),
    "fresh_4k_main_rs_531": MemoryMode(
        name="fresh_4k_main_rs_531",
        description="Current 1t defect: src/main.rs:531 calloc vec![0; want_len+128K] + src/fast.rs:601 2x resize",
        fresh_pages=True,
        page_size=PAGE_4K,
        eager_zero=False,              # calloc uses demand-zero mmap (no upfront memset on first 1x)
        resize_double_defect=True,     # src/fast.rs:601 realloc+zero doubles buffer at ~99.6% of stream
        include_drop=True,
        output_dram_b_per_b_low=2.0,
        output_dram_b_per_b=3.0,       # 1.5x first buffer + 1.5x doubled tail zero/fault
        output_dram_b_per_b_high=4.0,
        sink_copy_b_per_b=0.0,
        sink_cpu_cyc_per_b=0.14,
        lock_contended=True,
        streaming_reused=False,
        cli_stream_overhead=True,
    ),
    "fresh_thp_2m": MemoryMode(
        name="fresh_thp_2m",
        description="Fresh anonymous 2 MiB THP whole-member output (512x fewer traps; kernel zeroing remains)",
        fresh_pages=True,
        page_size=PAGE_2M,
        eager_zero=False,
        resize_double_defect=False,
        include_drop=False,
        output_dram_b_per_b_low=1.0,   # kernel zero WB only
        output_dram_b_per_b=1.35,      # 2 MiB spills L2/L3 partially at 10C
        output_dram_b_per_b_high=2.0,  # full RFO + WB when zeroed pages evict
        sink_copy_b_per_b=0.0,
        sink_cpu_cyc_per_b=0.0,
        lock_contended=False,
        streaming_reused=False,
    ),
    "streaming_pipe": MemoryMode(
        name="streaming_pipe",
        description="Bounded recycled pool + 1.0 B/B kernel pipe copy on stdout",
        fresh_pages=False,
        page_size=PAGE_4K,
        eager_zero=False,
        resize_double_defect=False,
        include_drop=False,
        output_dram_b_per_b_low=1.0,
        output_dram_b_per_b=1.5,
        output_dram_b_per_b_high=2.0,
        sink_copy_b_per_b=2.0,         # read user + write pipe buffer
        sink_cpu_cyc_per_b=0.45,       # kernel copy_from_user + pipe mutex
        lock_contended=False,
        streaming_reused=True,
    ),
}


# ---------------------------------------------------------------------------
# Strategy configurations (M0..M6 + baselines)
# ---------------------------------------------------------------------------

@dataclass(frozen=True)
class StrategyConfig:
    id: str
    label: str
    parallel: bool
    safe_build: bool
    # Single-thread kernel multiplier relative to libdeflate (header+hot)
    kernel_vs_libdef: float
    # Table-build / header speedup multiplier (1.0 = current upigz, >1 faster)
    hdr_build_factor: float
    # Pass-1 representation / pass-2 style
    # "none" | "u16_full" | "u16_ring_redecode" | "u8_bitmap_sparse" | "u8_bitmap_dead" | "tokens"
    kind: str
    # Pass-1 decode cost multiplier relative to the strategy's own u8 byte kernel
    p1_ratio_vs_byte: float
    # Monoid window transfer: "none" | "serial" | "tree"
    window_chain: str
    # Finder mode: "none" | "barrier" | "pipelined_lut"
    finder_mode: str
    # Whether AVX2 copy / resolve / multi-literal fast path is enabled
    simd_resolve: bool = False
    # Extra multiplier on Pass-2 resolve / replay CPU cost
    p2_cpu_override: Optional[float] = None
    # Override sync/coordination overhead per additional thread
    sync_overhead: float = 0.015
    # Chunk size override in compressed bytes (None -> corpus default)
    chunk_comp_override: Optional[int] = None
    # Override CRC cost (cycles/byte)
    crc_cyc_per_b: float = 0.25       # crc32fast PCLMULQDQ folding (~18-20 GB/s/core @ 4.9GHz)
    # Whether input is read once or twice from memory/L3
    input_passes: float = 1.0
    # Whether the strategy checks CRC-32 and ISIZE (rapidgzip default vs --verify)
    checks_crc: bool = True
    # Extra CPU multiplier for rapidgzip-like implementation overhead
    cpu_overhead_mult: float = 1.0
    # Extra DRAM multiplier for strategy-specific buffers (0 unless specified)
    extra_dram_b_per_b: float = 0.0
    # Non-temporal stores for final output (eliminates RFO on write-only streaming)
    nontemporal_output: bool = False
    # Programme lifecycle status: CONTROL | ACTIVE | CANDIDATE | STOPPED
    status: str = "ACTIVE"
    # L2-resident rewind ring size (bytes; i9-10900K L2 is 256 KiB per core!)
    ring_bytes: int = 0
    # Whether Pass-2 u16->u8 resolve uses branchless cmov instead of par.rs:236-238 hard branch
    branchless_resolve: bool = False


STRATEGIES: Dict[str, StrategyConfig] = {
    # Control baselines
    "libdeflate_1t": StrategyConfig(
        id="libdeflate_1t", label="libdeflate 1t (control)", parallel=False, safe_build=False,
        kernel_vs_libdef=1.00, hdr_build_factor=1.80, kind="none", p1_ratio_vs_byte=1.0,
        window_chain="none", finder_mode="none", crc_cyc_per_b=0.25, status="CONTROL",
    ),
    "igzip_1t": StrategyConfig(
        id="igzip_1t", label="igzip/ISA-L 1t (control)", parallel=False, safe_build=False,
        kernel_vs_libdef=1.168, hdr_build_factor=1.50, kind="none", p1_ratio_vs_byte=1.0,
        window_chain="none", finder_mode="none", crc_cyc_per_b=0.22, status="CONTROL",
    ),
    "rapidgzip_0_16_2": StrategyConfig(
        id="rapidgzip_0_16_2", label="rapidgzip 0.16.2 (--verify)", parallel=True, safe_build=False,
        kernel_vs_libdef=1.22, hdr_build_factor=1.0, kind="u16_full", p1_ratio_vs_byte=1.95,
        window_chain="serial", finder_mode="barrier", sync_overhead=0.045,
        crc_cyc_per_b=0.35, cpu_overhead_mult=1.28, extra_dram_b_per_b=0.5, status="CONTROL",
    ),
    "libdeflate_mt_members": StrategyConfig(
        id="libdeflate_mt_members", label="libdeflate MT (multi-member oracle)", parallel=True,
        safe_build=False, kernel_vs_libdef=1.00, hdr_build_factor=1.80, kind="none",
        p1_ratio_vs_byte=1.0, window_chain="none", finder_mode="none", sync_overhead=0.010,
        crc_cyc_per_b=0.25, status="CONTROL",
    ),

    # M0: Current src/par.rs u16 marker-resolve (hard branch at par.rs:236-238!)
    # Measured Cachegrind F3 attribution (CONTROL-DIAGNOSIS.md):
    # - safe u16_full / u8_direct = 1.155x Ir (NOT 1.58x from PW=4!)
    # - unchecked u16_full / u8_direct = 1.041x Ir
    # - par.rs:236-238 hard-branch resolve = 47.2% Ir (682.3M) / 66.8% Bcm (9.96M)!
    "M0_safe": StrategyConfig(
        id="M0_safe", label="M0: src/par.rs u16 resolve (safe)", parallel=True, safe_build=True,
        kernel_vs_libdef=1.13, hdr_build_factor=1.0, kind="u16_full", p1_ratio_vs_byte=1.155,
        window_chain="serial", finder_mode="barrier", sync_overhead=0.018, status="CONTROL",
    ),
    "M0_unchecked": StrategyConfig(
        id="M0_unchecked", label="M0: src/par.rs u16 resolve (unchecked)", parallel=True,
        safe_build=False, kernel_vs_libdef=1.01, hdr_build_factor=1.0, kind="u16_full",
        p1_ratio_vs_byte=1.041, window_chain="serial", finder_mode="barrier", sync_overhead=0.018,
        status="CONTROL",
    ),
    "M0_repaired_branchless": StrategyConfig(
        id="M0_repaired_branchless", label="M0_repaired: u16 + branchless resolve (fair control)",
        parallel=True, safe_build=False, kernel_vs_libdef=1.01, hdr_build_factor=1.0,
        kind="u16_full", p1_ratio_vs_byte=1.041, window_chain="serial", finder_mode="barrier",
        branchless_resolve=True, sync_overhead=0.018, status="CONTROL",
    ),

    # M1: Bounded <=192 KiB L2-resident u16 rewind ring Pass-1 + byte re-decode Pass-2
    # Measured s_m1_linring / u8_direct = 1.171x (token-summary v2 wd-64; Wave 1 used 320 KiB -> shrunk to <=192 KiB for i9 256 KiB L2)
    "M1_safe": StrategyConfig(
        id="M1_safe", label="M1: <=192 KiB u16 rewind ring + re-decode (safe)", parallel=True,
        safe_build=True, kernel_vs_libdef=1.13, hdr_build_factor=1.0, kind="u16_ring_redecode",
        p1_ratio_vs_byte=1.171, window_chain="serial", finder_mode="barrier",
        input_passes=2.0, sync_overhead=0.015, ring_bytes=192 * 1024, status="ACTIVE",
    ),
    "M1_unchecked": StrategyConfig(
        id="M1_unchecked", label="M1: <=192 KiB u16 rewind ring + re-decode (unchecked)", parallel=True,
        safe_build=False, kernel_vs_libdef=1.01, hdr_build_factor=1.0, kind="u16_ring_redecode",
        p1_ratio_vs_byte=1.171, window_chain="serial", finder_mode="barrier",
        input_passes=2.0, sync_overhead=0.015, ring_bytes=192 * 1024, status="ACTIVE",
    ),

    # M2a/M2b/M2c: STOPPED by Wave 1 sparse-direct (#11)!
    # Measured constructor prices on wd-64 1 MiB: M2a = 3.477x u8_direct (206.9 ms vs 59.5 ms),
    # M2b = 3.960x (0.00% switches, +13.9% overhead), M2c = 3.505x (mean run 2.995 < 4.0).
    "M2_bitmap_sparse": StrategyConfig(
        id="M2_bitmap_sparse", label="M2a: u8 + 1-bit bitmap + sparse patch [STOPPED]",
        parallel=True, safe_build=False, kernel_vs_libdef=1.01, hdr_build_factor=1.0,
        kind="u8_bitmap_sparse", p1_ratio_vs_byte=3.477, window_chain="serial",
        finder_mode="barrier", sync_overhead=0.015, chunk_comp_override=1024 * 1024,
        status="STOPPED",
    ),
    "M2b_dead_switch": StrategyConfig(
        id="M2b_dead_switch", label="M2b: M2a + dead-marker switch [STOPPED]",
        parallel=True, safe_build=False, kernel_vs_libdef=1.01, hdr_build_factor=1.0,
        kind="u8_bitmap_dead", p1_ratio_vs_byte=3.960, window_chain="serial",
        finder_mode="barrier", sync_overhead=0.015, chunk_comp_override=1024 * 1024,
        status="STOPPED",
    ),
    "M2c_span_log": StrategyConfig(
        id="M2c_span_log", label="M2c: sparse span patch log [STOPPED]",
        parallel=True, safe_build=False, kernel_vs_libdef=1.01, hdr_build_factor=1.0,
        kind="u8_bitmap_sparse", p1_ratio_vs_byte=3.505, window_chain="serial",
        finder_mode="barrier", sync_overhead=0.015, chunk_comp_override=1024 * 1024,
        status="STOPPED",
    ),

    # M3a-lin: Token-level summary (Huffman once + <=192K ring + split tokens + w5 word replay)
    # Measured W2: w2-m3a-e2e R192K (vs R160K 0.9978), w2-m3c-jump-phi m3a_lin_ctor_192k = 1.07x M1 ring,
    # replay_u8_fast = 0.408x u8_direct (replay_bce: 2.843 GB/s, 0.394x!), tok = 0.2273-0.2347 B/B wd.
    "M3_tokens": StrategyConfig(
        id="M3_tokens", label="M3a-lin: <=192K ring + split tokens + replay", parallel=True,
        safe_build=False, kernel_vs_libdef=1.01, hdr_build_factor=1.0, kind="tokens",
        p1_ratio_vs_byte=1.070, window_chain="serial", finder_mode="barrier",
        sync_overhead=0.014, chunk_comp_override=1024 * 1024, ring_bytes=192 * 1024,
        status="ACTIVE",
    ),
    # M3a-lin + Wave 2 safe winners (BCE replay 2.843 GB/s + build_opt + lut16_nib 32 KiB finder!)
    "M3a_lin_w2_safe": StrategyConfig(
        id="M3a_lin_w2_safe", label="M3a-lin+BCE+lut16 (safe W2 target)", parallel=True,
        safe_build=True, kernel_vs_libdef=0.96, hdr_build_factor=1.05, kind="tokens",
        p1_ratio_vs_byte=1.070, window_chain="serial", finder_mode="pipelined_lut",
        sync_overhead=0.013, chunk_comp_override=1024 * 1024, ring_bytes=192 * 1024,
        status="ACTIVE",
    ),
    # Wave 3 measured composed safe candidate (research/w3-integration-candidate @ ca4c8a7c):
    # Beat uncomposed m3a_lin_base in 24/24 cells (22/24 95% CIs < 1.00):
    #   wd-256 stream 1/2/4T: 0.904 / 0.857 / 0.918 (-9.0% to -14.3% time, 2.279 GB/s @ 4T)
    #   wd-256 fresh 4T: 0.890 (1.828 call / 1.685 drop-inc GB/s)
    #   Cachegrind wd-64/stream: -26.3% Ir (885.7M vs 1,201.4M), -2.8% D1mr; -34.4% Ir vs m0_master.
    #   Note: Kraft-completeness fix in fast_bce::header_ok eliminated FP incomplete chunk starts.
    "M3a_lin_w3_composed": StrategyConfig(
        id="M3a_lin_w3_composed", label="M3a-lin W3 composed (safe, R192K+BCE+lut16)", parallel=True,
        safe_build=True, kernel_vs_libdef=0.90, hdr_build_factor=0.97, kind="tokens",
        p1_ratio_vs_byte=1.055, window_chain="serial", finder_mode="pipelined_lut",
        sync_overhead=0.012, chunk_comp_override=1024 * 1024, ring_bytes=192 * 1024,
        status="ACTIVE",
    ),

    # M3a-Ring64k: STOPPED (dominated by RingLinear by 35-50% in W1 token-summary v2)
    # M3c: STOPPED by Wave 2 w2-m3c-jump-phi (096e0824)!
    # Best resolver (rev4k) lost to m3a_lin_ctor_192k on ALL 4 corpora:
    # wd-64 1.100x [1.041,1.163], wd-256 1.176x [1.044,1.326], source 3.098x, binary 1.456x
    # (Poisson 4 KiB page dilution + 8.81 vs 13.6 GIr/s + 5-9.5% checkpoint overhead).
    "M3c_jump_phi": StrategyConfig(
        id="M3c_jump_phi", label="M3c: tokens-only + jump-backward Phi_k [STOPPED]", parallel=True,
        safe_build=False, kernel_vs_libdef=1.01, hdr_build_factor=1.0, kind="tokens_jump_phi",
        p1_ratio_vs_byte=0.835, window_chain="serial", finder_mode="barrier",
        sync_overhead=0.015, chunk_comp_override=1024 * 1024, ring_bytes=32 * 1024,
        status="STOPPED",
    ),

    # M4: Composable window monoid parallel prefix scan [STOPPED at 1 MiB chunking]
    "M4_monoid_tree": StrategyConfig(
        id="M4_monoid_tree", label="M4: M2a + tree WindowMap scan [STOPPED]", parallel=True,
        safe_build=False, kernel_vs_libdef=1.01, hdr_build_factor=1.0, kind="u8_bitmap_dead",
        p1_ratio_vs_byte=3.477, window_chain="tree", finder_mode="pipelined_lut",
        sync_overhead=0.014, chunk_comp_override=128 * 1024, status="STOPPED",
    ),

    # M5: Kernel improvements (no safe tax, faster table build, AVX2; NOTE: 2-lit multi-lit STOPPED @ 1.155x!)
    "M5_kernel_m0": StrategyConfig(
        id="M5_kernel_m0", label="M5: AVX2/BCE/fastskip + build_opt on M0 (2-lit STOPPED)", parallel=True,
        safe_build=False, kernel_vs_libdef=0.84, hdr_build_factor=1.90, kind="u16_full",
        p1_ratio_vs_byte=1.041, window_chain="serial", finder_mode="barrier",
        simd_resolve=True, branchless_resolve=True, sync_overhead=0.015, status="ACTIVE",
    ),

    # M6: Pipelined 32 KiB L1d-resident lut16_nib block finder (w2-kernel-finder: 0.795-0.799x 1T,
    # 0.812x source / 0.931x binary / 0.979x wd-256 overlapped 4T!)
    "M6_finder_m0": StrategyConfig(
        id="M6_finder_m0", label="M6: lut16_nib pipelined finder on M0 (unchecked)", parallel=True,
        safe_build=False, kernel_vs_libdef=1.01, hdr_build_factor=1.0, kind="u16_full",
        p1_ratio_vs_byte=1.041, window_chain="serial", finder_mode="pipelined_lut",
        sync_overhead=0.015, status="ACTIVE",
    ),

    # Combined frontiers
    "M1_M5_M6": StrategyConfig(
        id="M1_M5_M6", label="M1+M5+M6: <=192K ring + re-decode + SIMD + lut16", parallel=True,
        safe_build=False, kernel_vs_libdef=0.84, hdr_build_factor=1.90, kind="u16_ring_redecode",
        p1_ratio_vs_byte=1.10, window_chain="serial", finder_mode="pipelined_lut",
        input_passes=2.0, simd_resolve=True, sync_overhead=0.012, ring_bytes=192 * 1024,
        status="ACTIVE",
    ),
    "M2b_M5_M6": StrategyConfig(
        id="M2b_M5_M6", label="M2b+M5+M6: refuted M2b ctor + SIMD + LUT [STOPPED]",
        parallel=True, safe_build=False, kernel_vs_libdef=0.84, hdr_build_factor=1.90,
        kind="u8_bitmap_dead", p1_ratio_vs_byte=3.960, window_chain="serial",
        finder_mode="pipelined_lut", simd_resolve=True, sync_overhead=0.012,
        chunk_comp_override=1024 * 1024, status="STOPPED",
    ),
    "M3_M5_M6": StrategyConfig(
        id="M3_M5_M6", label="M3a-lin+M5+M6: <=192K ring + tokens + SIMD + lut16", parallel=True,
        safe_build=False, kernel_vs_libdef=0.84, hdr_build_factor=1.90, kind="tokens",
        p1_ratio_vs_byte=1.05, window_chain="serial", finder_mode="pipelined_lut",
        simd_resolve=True, sync_overhead=0.012, chunk_comp_override=1024 * 1024,
        ring_bytes=192 * 1024, status="ACTIVE",
    ),
}


# ---------------------------------------------------------------------------
# Stage-by-stage cost computation
# ---------------------------------------------------------------------------

@dataclass
class StageBreakdown:
    finder_cyc: float
    hdr_build_cyc: float
    huff_decode_cyc: float
    lz77_copy_cyc: float
    repr_construct_cyc: float
    window_transfer_cyc: float
    pass2_cyc: float
    crc_combine_cyc: float
    isize_check_cyc: float
    alloc_zero_cyc: float
    page_fault_cyc: float
    drop_munmap_cyc: float
    sink_cpu_cyc: float
    # Serial critical-path fraction (in cyc/B of single-thread work)
    serial_crit_cyc: float
    # DRAM traffic (B/B)
    dram_input_b: float
    dram_aux_b: float
    dram_output_b: float
    dram_sink_b: float
    # Working set per core and total
    ws_per_core_bytes: float
    ws_total_bytes: float
    l3_resident: bool

    @property
    def total_work_cyc(self) -> float:
        return (
            self.finder_cyc
            + self.hdr_build_cyc
            + self.huff_decode_cyc
            + self.lz77_copy_cyc
            + self.repr_construct_cyc
            + self.window_transfer_cyc
            + self.pass2_cyc
            + self.crc_combine_cyc
            + self.isize_check_cyc
            + self.alloc_zero_cyc
            + self.page_fault_cyc
            + self.drop_munmap_cyc
            + self.sink_cpu_cyc
        )

    @property
    def total_dram_b(self) -> float:
        return self.dram_input_b + self.dram_aux_b + self.dram_output_b + self.dram_sink_b


@dataclass
class Prediction:
    host: str
    corpus: str
    mode: str
    strategy: str
    threads: int
    stages: StageBreakdown
    gbs_central: float
    gbs_low: float
    gbs_high: float
    gbs_cpu_bound: float
    gbs_dram_bound: float
    gbs_fault_lock_bound: float
    gbs_serial_bound: float
    bottleneck: str
    eff_cores: float
    ns_per_b: float
    cpu_cyc_per_b: float
    dram_b_per_b: float
    wall_cpu_ratio: float  # effective parallelism realized (CPU time / wall time)


def _split_decode_and_copy(corpus: CorpusProfile, strat: StrategyConfig) -> Tuple[float, float, float]:
    """Return (hdr_build_cyc, huff_decode_cyc, lz77_copy_cyc) per byte for the u8 byte kernel."""
    base_cyc = corpus.libdef_cyc_per_b * strat.kernel_vs_libdef
    base_hdr = (corpus.libdef_hdr_insn_per_b / corpus.libdef_ipc) * strat.kernel_vs_libdef
    # Current upigz hdr+build is ~23K/13K = 1.77x libdeflate (journal kernel-parity.md)
    hdr_cyc = (base_hdr * 1.77) / strat.hdr_build_factor
    hot_cyc = max(0.3, base_cyc - base_hdr)
    # Split hot loop into Huffman bit-chain vs LZ77 copy using interleaved-inflate census
    # (~36-40% bit-chain on real data, ~60-64% match copy/branching).
    chain_frac = min(0.65, max(0.25, 0.20 + 1.35 * corpus.symbols_per_byte))
    huff_cyc = hot_cyc * chain_frac
    lz77_cyc = hot_cyc * (1.0 - chain_frac)
    return hdr_cyc, huff_cyc, lz77_cyc


def evaluate(
    host: HostSpec,
    corpus: CorpusProfile,
    mode: MemoryMode,
    strat: StrategyConfig,
    threads: int,
    stream_bytes: int = 1342125409,  # 1.34 GB Wikidata benchmark size
) -> Prediction:
    """Compute end-to-end throughput prediction and stage breakdown."""
    t = max(1, threads)
    if not strat.parallel:
        t = 1

    ghz = host.ghz_at(t)
    chunk_comp = strat.chunk_comp_override or corpus.chunk_comp_bytes
    chunk_raw = chunk_comp * corpus.comp_ratio
    n_chunks = max(1, math.ceil(stream_bytes / chunk_raw))

    hdr_u8, huff_u8, lz77_u8 = _split_decode_and_copy(corpus, strat)
    u8_total = hdr_u8 + huff_u8 + lz77_u8

    # Active dead-marker fraction (portion of chunk still carrying live markers)
    if strat.kind == "u8_bitmap_dead" and corpus.markers_die:
        live_frac = min(1.0, (corpus.marker_death_mib * 1024 * 1024) / max(chunk_raw, 1.0))
        # Even after death, pass 1 checks the bitmap word once per block/span (already in overhead)
    else:
        live_frac = 1.0

    # --- 1. Block finder ---
    if strat.finder_mode == "none" or t == 1:
        finder_cyc = 0.0
        finder_serial_cyc = 0.0
        finder_dram_b = 0.0
    elif strat.finder_mode == "barrier":
        # Measured: 9-23 ms on 1.34 GB at 4t on 2.1 GHz VM => ~0.044-0.11 ns/B CPU => ~0.12 cyc/B
        finder_cyc = 0.12 * (1.0 / (corpus.comp_ratio / 6.694))
        # Synchronous phase barrier creates slight tail imbalance (~0.015 cyc/B on wall)
        finder_serial_cyc = finder_cyc / min(t, host.cores) + 0.008
        finder_dram_b = 0.05 / corpus.comp_ratio  # ~5% of compressed chunk scanned at start
    else:  # pipelined_lut
        # LUT prefilter cuts bit-by-bit scan work ~3x and overlaps with Pass 1
        finder_cyc = 0.045 * (1.0 / (corpus.comp_ratio / 6.694))
        finder_serial_cyc = 0.003
        finder_dram_b = 0.03 / corpus.comp_ratio

    # --- 2. Huffman header+build, decode, LZ77 copy, repr, Pass 2 ---
    repr_cyc = 0.0
    pass2_cyc = 0.0
    dram_aux_low = 0.0
    dram_aux_mid = 0.0
    dram_aux_high = 0.0
    aux_ws_per_core = 0.0
    out_ws_per_core = chunk_raw

    # Single-thread (no speculation)
    if strat.kind == "none" or t == 1 and strat.kind != "u16_full":
        if strat.kind != "none" and t == 1:
            # e.g., single-thread direct u8 fast path
            hdr_cyc, huff_cyc, lz77_cyc = hdr_u8, huff_u8, lz77_u8
        else:
            hdr_cyc, huff_cyc, lz77_cyc = hdr_u8, huff_u8, lz77_u8
        window_cyc = 0.0
        window_serial_cyc = 0.0
        input_passes = 1.0
    elif strat.kind == "u16_full":
        # M0 / M0_repaired / rapidgzip: Pass 1 writes full u16 symbols (2 B/B), Pass 2 resolves u16 -> u8.
        # Fixed F3 attribution (CONTROL-DIAGNOSIS.md Cachegrind matrix, wd-64):
        # - Pass-1 u16_full / u8_direct is ONLY 1.041x Ir (unchecked) / 1.155x Ir (safe),
        #   NOT 1.58x from PW=4!
        # - The dominant cost is src/par.rs:236-238's hard-branch resolve loop (47.2% cold Ir /
        #   66.8% of ALL Bcm = 9.96M mispredicts; 76.5 ms in sparse-direct!).
        p1_scale = strat.p1_ratio_vs_byte * strat.cpu_overhead_mult
        hdr_cyc = hdr_u8
        huff_cyc = huff_u8 * p1_scale
        lz77_cyc = lz77_u8 * p1_scale
        # 64 KiB marker init per chunk (32768 * 2 B)
        repr_cyc = 0.04 + (WINDOW_BYTES * 2.0 * 0.25) / chunk_raw
        # Pass-2 resolve: reads 2 B/B u16, lookup into 32 KiB window (L1/L2) for markers, writes 1 B/B u8
        if strat.simd_resolve:
            pass2_cyc = 0.28 + 0.55 * corpus.marker_frac
        elif strat.branchless_resolve:
            # Fair repaired control: branchless cmov resolve removes 9.96M Bcm + w.len()/as_ptr() reload
            pass2_cyc = 0.42 + 0.90 * corpus.marker_frac
        else:
            # src/par.rs:236-238 accidental hard branch + bounds check (47.2% Ir / 66.8% Bcm cold)
            pass2_cyc = 1.10 + 4.10 * corpus.marker_frac
        pass2_cyc *= strat.cpu_overhead_mult
        # Buffer sizes: Vec<u16> is 2 * chunk_raw, Vec<u8> is chunk_raw (doubled up to pow2)
        aux_ws_per_core = 2.0 * chunk_raw
        # u16 write (2 B/B) + u16 read (2 B/B) + RFO if evicted from L3
        total_ws = (t + 2) * (aux_ws_per_core + out_ws_per_core)
        if total_ws <= host.l3_bytes * 0.85:
            dram_aux_low, dram_aux_mid, dram_aux_high = 0.0, 0.4, 1.0
        else:
            dram_aux_low, dram_aux_mid, dram_aux_high = 3.2, 4.0, 5.2
        window_cyc = (WINDOW_BYTES * 1.4) / chunk_raw
        window_serial_cyc = window_cyc if strat.window_chain == "serial" else window_cyc * math.log2(max(2, n_chunks)) / max(1, n_chunks)
        input_passes = 1.0
    elif strat.kind == "u16_ring_redecode":
        # M1: Pass 1 decodes into a <=192 KiB L2-resident u16 rewind ring (fits i9 256 KiB L2!),
        # keeping only the final 32 KiB window map. Pass 2 re-decodes straight to u8!
        p1_scale = strat.p1_ratio_vs_byte * strat.cpu_overhead_mult
        hdr_cyc = hdr_u8 * 2.0
        huff_cyc = huff_u8 * (p1_scale + 1.0)
        lz77_cyc = lz77_u8 * (p1_scale + 1.0)
        # Ring rewind amortized + final 32 KiB snapshot
        repr_cyc = 0.05 + (WINDOW_BYTES * 1.1) / chunk_raw
        # Pass 2 is already counted inside hdr/huff/lz77 above; report marginal note 0
        pass2_cyc = 0.0
        aux_ws_per_core = strat.ring_bytes or (192 * 1024)  # <=192 KiB L2-resident!
        # Only ring tail (32 KiB) leaves L2; input re-read mostly hits L3
        dram_aux_low, dram_aux_mid, dram_aux_high = 0.0, 0.05, 0.15
        window_cyc = (WINDOW_BYTES * 1.2) / chunk_raw
        window_serial_cyc = window_cyc if strat.window_chain == "serial" else window_cyc * 0.15
        input_passes = strat.input_passes
    elif strat.kind in ("u8_bitmap_sparse", "u8_bitmap_dead"):
        # M2a / M2b / M2c [STOPPED by W1 sparse-direct #11]:
        # Constructor measured 3.477x u8_direct (M2a), 3.960x (M2b), 3.505x (M2c) because
        # per-marker-byte bitset + win_idx ring bookkeeping triples D refs and quadruples Ir!
        # Patcher alone WAS 2.48x faster than M0's hard-branch resolve (30.9 vs 76.5 ms),
        # so we retain the measured patcher ratio (~0.98 cyc/B @ m=0.314) honestly.
        eff_m = corpus.marker_frac * live_frac
        p1_scale = 1.0 + (strat.p1_ratio_vs_byte - 1.0) * live_frac
        hdr_cyc = hdr_u8
        huff_cyc = huff_u8
        lz77_cyc = lz77_u8
        # Measured constructor overhead above u8_direct sits in repr_construct_cyc
        ctor_extra = max(0.0, (p1_scale - 1.0) * u8_total)
        if strat.simd_resolve:
            repr_cyc = ctor_extra * 0.78
            pass2_cyc = (0.14 + 0.70 * eff_m) * live_frac
        else:
            repr_cyc = ctor_extra
            pass2_cyc = (0.35 + 2.00 * eff_m) * live_frac
        if strat.p2_cpu_override is not None:
            pass2_cyc = strat.p2_cpu_override
        # Auxiliary buffers per chunk: 1-bit bitmap (0.125 B/B) + u16 marker_idx (2*eff_m B/B)
        aux_b_per_b = (0.125 + 2.0 * eff_m) * live_frac
        aux_ws_per_core = 68 * 1024 + aux_b_per_b * chunk_raw
        total_ws = (t + 2) * (aux_ws_per_core + out_ws_per_core)
        if total_ws <= host.l3_bytes * 0.90:
            dram_aux_low = 0.0
            dram_aux_mid = 0.10 * aux_b_per_b
            dram_aux_high = 0.35 * aux_b_per_b
        else:
            dram_aux_low = 1.8 * aux_b_per_b
            dram_aux_mid = 2.2 * aux_b_per_b
            dram_aux_high = 2.8 * aux_b_per_b
        window_cyc = (WINDOW_BYTES * (0.4 + 1.2 * corpus.marker_frac)) / chunk_raw
        if strat.window_chain == "tree":
            window_cyc *= 1.8
            window_serial_cyc = (WINDOW_BYTES * 0.8 * math.log2(max(2, n_chunks))) / max(1.0, stream_bytes)
        else:
            window_serial_cyc = window_cyc
        input_passes = 1.0
    elif strat.kind == "tokens":
        # M3a-lin (ADVANCE from W1 token-summary v2):
        # Huffman decode ONCE into compact split-lane tokens (lits: Vec<u8> + cmds: Vec<u32>):
        # measured 0.2347 B/B wd-64, 0.4169 source, 0.4108 binary!
        # Fused <=192 KiB L2-resident RingLinear (fits i9 256 KiB L2, down from W1's 320 KiB!).
        # Measured v2 ratios vs u8_direct (wd-64 1 MiB):
        #   - M1_linring ctor = 1.171x u8_direct
        #   - M3a_lin ctor    = 1.077x M1_linring (= 1.261x u8_direct total, incl. ring u16 copies!)
        #   - replay_u8_fast  = 0.408x u8_direct (2.668 GB/s vs 1.087 GB/s)
        tok_b_per_b = corpus.tok_b_per_b if corpus.tok_b_per_b is not None else (2.0 * corpus.symbols_per_byte)
        m1_ring_ratio = 1.171
        ctor_total_ratio = strat.p1_ratio_vs_byte * m1_ring_ratio
        if strat.simd_resolve:
            ctor_total_ratio *= 0.90
        hdr_cyc = hdr_u8
        huff_cyc = huff_u8
        lz77_cyc = 0.0  # full u8 output replay deferred to Pass 2
        # Constructor-first rule: explicitly charge fused RingLinear u16 match copies + token emit!
        repr_cyc = max(0.0, ctor_total_ratio * u8_total - hdr_cyc - huff_cyc)
        # Pass 2: safe unrolled w5 word replay (0.408x u8_direct; SIMD lowers further)
        replay_ratio = 0.33 if strat.simd_resolve else 0.408
        pass2_cyc = replay_ratio * u8_total
        if strat.p2_cpu_override is not None:
            pass2_cyc = strat.p2_cpu_override
        ring_sz = strat.ring_bytes or (192 * 1024)
        aux_ws_per_core = tok_b_per_b * chunk_raw + ring_sz
        total_ws = (t + 2) * (aux_ws_per_core + out_ws_per_core)
        if total_ws <= host.l3_bytes * 0.90:
            dram_aux_low = 0.0
            dram_aux_mid = 0.15 * tok_b_per_b
            dram_aux_high = 0.45 * tok_b_per_b
        else:
            # Fresh-output RFO (+0.5 B/B) is accounted in mode.output_dram_b_per_b = 1.5!
            dram_aux_low = 1.8 * tok_b_per_b
            dram_aux_mid = 2.0 * tok_b_per_b
            dram_aux_high = 2.5 * tok_b_per_b
        window_cyc = (WINDOW_BYTES * 0.9) / chunk_raw
        if strat.window_chain == "tree":
            window_cyc *= 1.8
            window_serial_cyc = (WINDOW_BYTES * 0.8 * math.log2(max(2, n_chunks))) / max(1.0, stream_bytes)
        else:
            window_serial_cyc = window_cyc
        input_passes = 1.0
    elif strat.kind == "tokens_jump_phi":
        # M3c (Jump-Backward Phi_k):
        # Tokens-only Pass-1 (measured s_m3b_ctor = 0.778x u8_direct on wd-64 — NO u16 ring copies!)
        # + sparse checkpointed backward trace parameterized by census-redecode backward_reachability
        #   (wd-256 1 MiB: 2.92% bytes / 1.70% tokens; wd-64 1 MiB: 1.86% / 1.51%; source: 14.12% / 17.71%)
        # + fast w5 word replay (0.408x u8_direct).
        tok_b_per_b = corpus.tok_b_per_b if corpus.tok_b_per_b is not None else (2.0 * corpus.symbols_per_byte)
        ctor_ratio = strat.p1_ratio_vs_byte  # measured 0.778x u8_direct (wd-64)
        hdr_cyc = hdr_u8
        huff_cyc = huff_u8
        lz77_cyc = 0.0
        # Checkpoint append cost (+5-9.5% on m3b_ctor measured by w2-m3c-jump-phi)
        ckpt_emit_cyc = 0.057 * u8_total
        # Measured W2 rev4k cost: Poisson 4 KiB page dilution activates 72.8-80.3% of Wikidata pages
        # at 8.81 GIr/s vs RingLinear's 13.6 GIr/s -> ~0.60x u8_total on wd-64 / ~0.70x wd-256!
        jump_phi_cyc = (
            (WINDOW_BYTES * 2.2) / chunk_raw
            + (0.48 + 4.5 * corpus.backward_reach_tok_frac + 1.8 * corpus.backward_reach_byte_frac) * u8_total
        )
        if strat.simd_resolve:
            ctor_ratio *= 0.90
            jump_phi_cyc *= 0.85
        repr_cyc = max(0.0, ctor_ratio * u8_total - hdr_cyc - huff_cyc) + ckpt_emit_cyc + jump_phi_cyc
        replay_ratio = 0.33 if strat.simd_resolve else 0.408
        pass2_cyc = replay_ratio * u8_total
        if strat.p2_cpu_override is not None:
            pass2_cyc = strat.p2_cpu_override
        ckpt_b_per_b = 16 * 1024 / max(chunk_raw, 1.0)
        aux_ws_per_core = (tok_b_per_b + ckpt_b_per_b) * chunk_raw + (strat.ring_bytes or (32 * 1024))
        total_ws = (t + 2) * (aux_ws_per_core + out_ws_per_core)
        if total_ws <= host.l3_bytes * 0.90:
            dram_aux_low = 0.0
            dram_aux_mid = 0.15 * tok_b_per_b
            dram_aux_high = 0.45 * tok_b_per_b
        else:
            dram_aux_low = 1.8 * (tok_b_per_b + ckpt_b_per_b)
            dram_aux_mid = 2.0 * (tok_b_per_b + ckpt_b_per_b)
            dram_aux_high = 2.5 * (tok_b_per_b + ckpt_b_per_b)
        window_cyc = (WINDOW_BYTES * 0.9) / chunk_raw
        window_serial_cyc = window_cyc
        input_passes = 1.0
    else:
        raise ValueError(f"Unknown strategy kind: {strat.kind}")

    # --- 3. CRC-32 + combine + ISIZE check ---
    if strat.checks_crc:
        crc_cyc = strat.crc_cyc_per_b
        # combine() is O(log chunk_len) GF(2) matrix multiply per chunk (~150 cyc/chunk)
        crc_cyc += 150.0 / chunk_raw
        isize_cyc = 4.0 / chunk_raw
    else:
        crc_cyc = 0.0
        isize_cyc = 0.0

    # --- 4. Allocation, eager zeroing, page faults, drop/munmap ---
    alloc_zero_cyc = 0.0
    pf_cyc = 0.0
    drop_cyc = 0.0
    if mode.fresh_pages:
        if mode.page_size == PAGE_4K:
            pf_cyc = host.pf_4k_cyc_per_b
        else:
            # THP 2 MiB: trap overhead negligible, kernel zeroing still paid!
            pf_cyc = (host.pf_2m_trap_cyc / PAGE_2M) + host.thp_zero_cyc_per_b
        if mode.eager_zero:
            # explicit upfront memset (~0.28 cyc/B)
            alloc_zero_cyc += 0.28
        if mode.resize_double_defect:
            # src/fast.rs:601 doubles buffer near end -> extra 1.0x realloc+zero + faults
            alloc_zero_cyc += 0.28
            pf_cyc *= 2.0
        if strat.kind == "u16_full" and strat.parallel and not mode.streaming_reused:
            # Cold Vec::resize(..., 0) zeroing on unrecycled par.rs u16 buffer (CONTROL-DIAGNOSIS.md:
            # __memset_avx2_unaligned_erms = 232.1M Ir = 16.1% of cold par_t1; drops out on warm pool!)
            alloc_zero_cyc += 0.45
        if mode.include_drop:
            drop_cyc = host.munmap_ns_per_b * ghz

    # CLI std::fs::read + inp.resize + par::stream cap-pool warmup & coordinator overhead
    cli_read_cyc = 0.0
    cli_read_dram = 0.0
    cli_serial_cyc = 0.0
    if mode.cli_stream_overhead:
        comp_frac = 1.0 / corpus.comp_ratio
        # std::fs::read copies compressed file from page cache into fresh anon Vec
        cli_read_cyc = comp_frac * (host.pf_4k_cyc_per_b + 0.85)
        cli_read_dram = comp_frac * 1.5
        if strat.parallel and t > 1:
            # par::stream first-touches `cap = t + 2` chunk buffers (u16 + u8 rounded toward pow2)
            cap_bytes = (t + 2) * (aux_ws_per_core + out_ws_per_core) * 1.15
            warmup_frac = min(1.0, cap_bytes / max(1.0, float(stream_bytes)))
            pf_cyc += warmup_frac * host.pf_4k_cyc_per_b
            # Mutex<State>, Condvar::notify_all, Arc<Vec<u8>>, chunk tail imbalance
            alloc_zero_cyc += 0.45
            # Coordinator thread serializes window resolve + write_all + fs::read upfront
            cli_serial_cyc = cli_read_cyc + 0.08
        else:
            cli_serial_cyc = cli_read_cyc
        alloc_zero_cyc += cli_read_cyc

    # --- 5. DRAM traffic ---
    raw_in_b = 1.0 / corpus.comp_ratio
    if input_passes <= 1.0:
        dram_in = raw_in_b + finder_dram_b
    else:
        # Second pass re-reads compressed chunk from L3 if chunk_comp * (t+2) fits in L3
        comp_ws = (t + 2) * chunk_comp
        second_miss = 0.15 if comp_ws <= host.l3_bytes * 0.85 else 1.0
        dram_in = raw_in_b * (1.0 + second_miss) + finder_dram_b

    dram_aux_mid += strat.extra_dram_b_per_b + cli_read_dram
    dram_aux_low += strat.extra_dram_b_per_b * 0.8 + cli_read_dram * 0.8
    dram_aux_high += strat.extra_dram_b_per_b * 1.2 + cli_read_dram * 1.2

    dram_out_low = mode.output_dram_b_per_b_low
    dram_out_mid = mode.output_dram_b_per_b
    dram_out_high = mode.output_dram_b_per_b_high
    if strat.nontemporal_output and mode.streaming_reused:
        # Non-temporal streaming stores bypass RFO
        dram_out_low = 1.0
        dram_out_mid = 1.0
        dram_out_high = 1.05

    dram_sink = mode.sink_copy_b_per_b
    total_ws = (t + 2) * (aux_ws_per_core + out_ws_per_core)
    l3_res = total_ws <= host.l3_bytes * 0.90

    # Serial critical path (single-thread work that cannot be split across cores)
    serial_crit = finder_serial_cyc + window_serial_cyc + cli_serial_cyc
    if mode.include_drop:
        # munmap/TLB shootdown is largely serialized on the dropping thread
        serial_crit += drop_cyc * 0.75
    if mode.eager_zero:
        serial_crit += alloc_zero_cyc
    if mode.sink_copy_b_per_b > 0:
        # single-threaded write() syscall to pipe
        serial_crit += mode.sink_cpu_cyc_per_b * 0.85

    stages = StageBreakdown(
        finder_cyc=finder_cyc,
        hdr_build_cyc=hdr_cyc,
        huff_decode_cyc=huff_cyc,
        lz77_copy_cyc=lz77_cyc,
        repr_construct_cyc=repr_cyc,
        window_transfer_cyc=window_cyc,
        pass2_cyc=pass2_cyc,
        crc_combine_cyc=crc_cyc,
        isize_check_cyc=isize_cyc,
        alloc_zero_cyc=alloc_zero_cyc,
        page_fault_cyc=pf_cyc,
        drop_munmap_cyc=drop_cyc,
        sink_cpu_cyc=mode.sink_cpu_cyc_per_b,
        serial_crit_cyc=serial_crit,
        dram_input_b=dram_in,
        dram_aux_b=dram_aux_mid,
        dram_output_b=dram_out_mid,
        dram_sink_b=dram_sink,
        ws_per_core_bytes=aux_ws_per_core + out_ws_per_core,
        ws_total_bytes=total_ws,
        l3_resident=l3_res,
    )

    total_work = stages.total_work_cyc
    par_work = max(0.01, total_work - serial_crit)
    eff_c = host.eff_cores(t, sync_overhead=strat.sync_overhead)
    # Wall time per byte in cycles on the CPU roofline
    cpu_cyc_wall = serial_crit + par_work / eff_c
    gbs_cpu = ghz / cpu_cyc_wall
    gbs_serial = ghz / serial_crit if serial_crit > 1e-9 else float("inf")

    dram_low = dram_in + dram_aux_low + dram_out_low + dram_sink
    dram_mid = stages.total_dram_b
    dram_high = dram_in + dram_aux_high + dram_out_high + dram_sink

    gbs_dram_mid = host.dram_rw_gbs / dram_mid
    gbs_dram_low = host.dram_rw_gbs_low / dram_high
    gbs_dram_high = host.dram_rw_gbs_high / dram_low

    # Serialized page-fault lock ceiling (only active for fresh 4 KiB multi-thread)
    if mode.fresh_pages and mode.page_size == PAGE_4K and mode.lock_contended and t > 1:
        pages_factor = 2.0 if mode.resize_double_defect else 1.0
        gbs_pf_opt = PAGE_4K / (host.pf_4k_lock_ns_opt * pages_factor)
        gbs_pf_mid = PAGE_4K / (host.pf_4k_lock_ns * pages_factor)
        gbs_pf_pess = PAGE_4K / (host.pf_4k_lock_ns_pess * pages_factor)
    else:
        gbs_pf_opt = gbs_pf_mid = gbs_pf_pess = float("inf")

    # Smooth roofline combine (min with slight overlap penalty only when balanced)
    gbs_mid = min(gbs_cpu, gbs_dram_mid, gbs_pf_mid)
    gbs_low = min(gbs_cpu * 0.88, gbs_dram_low, gbs_pf_pess)
    gbs_high = min(gbs_cpu * 1.12, gbs_dram_high, gbs_pf_opt)

    bounds = {
        "cpu": gbs_cpu,
        "dram": gbs_dram_mid,
        "pf_lock": gbs_pf_mid,
        "serial": gbs_serial,
    }
    bottleneck = min(bounds, key=bounds.get)
    ns_per_b = 1.0 / gbs_mid
    wall_cpu_ratio = total_work / (ghz * ns_per_b)

    return Prediction(
        host=host.name,
        corpus=corpus.name,
        mode=mode.name,
        strategy=strat.id,
        threads=t,
        stages=stages,
        gbs_central=gbs_mid,
        gbs_low=gbs_low,
        gbs_high=gbs_high,
        gbs_cpu_bound=gbs_cpu,
        gbs_dram_bound=gbs_dram_mid,
        gbs_fault_lock_bound=gbs_pf_mid,
        gbs_serial_bound=gbs_serial,
        bottleneck=bottleneck,
        eff_cores=eff_c,
        ns_per_b=ns_per_b,
        cpu_cyc_per_b=total_work,
        dram_b_per_b=dram_mid,
        wall_cpu_ratio=wall_cpu_ratio,
    )


# ---------------------------------------------------------------------------
# Explicit 3-5 GB/s and 8-10 GB/s feasibility budgets on i9-10900K
# ---------------------------------------------------------------------------

def derive_target_budget(
    host: HostSpec,
    corpus: CorpusProfile,
    target_gbs: float,
    mode: MemoryMode,
    threads: int = 10,
) -> dict:
    """Derive exact per-byte time, CPU cycles, DRAM B/B, and page-fault budget."""
    ns_per_b = 1.0 / target_gbs
    ghz = host.ghz_at(threads)
    wall_cyc_budget = ghz * ns_per_b
    eff_c = host.eff_cores(threads, sync_overhead=0.014)
    total_cpu_cyc_budget = wall_cyc_budget * eff_c

    # Fixed/mandatory non-decode overhead per byte
    pf_cyc = (
        host.pf_4k_cyc_per_b
        if (mode.fresh_pages and mode.page_size == PAGE_4K)
        else ((host.pf_2m_trap_cyc / PAGE_2M + host.thp_zero_cyc_per_b) if mode.fresh_pages else 0.0)
    )
    drop_cyc = host.munmap_ns_per_b * ghz if mode.include_drop else 0.0
    crc_cyc = 0.25
    finder_cyc = 0.05
    coord_win_cyc = 0.08
    fixed_cpu_cyc = pf_cyc + drop_cyc + crc_cyc + finder_cyc + coord_win_cyc
    decode_cpu_cyc_budget = total_cpu_cyc_budget - fixed_cpu_cyc

    # DRAM budget
    dram_budget_low = host.dram_rw_gbs_low / target_gbs
    dram_budget_mid = host.dram_rw_gbs / target_gbs
    dram_budget_high = host.dram_rw_gbs_high / target_gbs
    input_dram = 1.0 / corpus.comp_ratio
    out_dram_mid = mode.output_dram_b_per_b
    decode_aux_dram_budget = dram_budget_mid - input_dram - out_dram_mid

    # Page-fault budget (4 KiB faults/sec and max ns/fault allowed)
    if mode.fresh_pages and mode.page_size == PAGE_4K:
        faults_per_sec = (target_gbs * 1e9) / PAGE_4K
        max_ns_per_fault = 1e9 / faults_per_sec
        fault_cores_busy = (target_gbs * pf_cyc) / ghz
        pf_lock_feasible_opt = target_gbs <= PAGE_4K / host.pf_4k_lock_ns_opt
        pf_lock_feasible_mid = target_gbs <= PAGE_4K / host.pf_4k_lock_ns
        pf_lock_feasible_pess = target_gbs <= PAGE_4K / host.pf_4k_lock_ns_pess
    else:
        faults_per_sec = (target_gbs * 1e9) / PAGE_2M if mode.fresh_pages else 0.0
        max_ns_per_fault = 1e9 / faults_per_sec if faults_per_sec > 0 else float("inf")
        fault_cores_busy = (target_gbs * pf_cyc) / ghz
        pf_lock_feasible_opt = pf_lock_feasible_mid = pf_lock_feasible_pess = True

    # Critical-path fraction allowed at eff_c (Amdahl limit for 80% of target)
    max_serial_cyc_per_b = wall_cyc_budget * 0.15
    max_serial_frac_of_work = max_serial_cyc_per_b / max(0.01, total_cpu_cyc_budget)

    # Compare decode CPU budget vs single-thread libdeflate baseline
    libdef_cyc = corpus.libdef_cyc_per_b
    max_passes_or_tax = decode_cpu_cyc_budget / libdef_cyc

    return {
        "target_gbs": target_gbs,
        "mode": mode.name,
        "corpus": corpus.name,
        "threads": threads,
        "ns_per_b": round(ns_per_b, 4),
        "wall_cyc_budget": round(wall_cyc_budget, 3),
        "eff_cores": round(eff_c, 2),
        "total_cpu_cyc_budget": round(total_cpu_cyc_budget, 3),
        "fixed_cpu_cyc": round(fixed_cpu_cyc, 3),
        "pf_cyc_per_b": round(pf_cyc, 3),
        "fault_cores_busy": round(fault_cores_busy, 2),
        "decode_cpu_cyc_budget": round(decode_cpu_cyc_budget, 3),
        "libdef_cyc_per_b": round(libdef_cyc, 3),
        "max_decode_cost_x_libdef": round(max_passes_or_tax, 2),
        "dram_budget_b_per_b": round(dram_budget_mid, 3),
        "dram_budget_band": [round(dram_budget_low, 3), round(dram_budget_high, 3)],
        "input_dram_b_per_b": round(input_dram, 3),
        "output_dram_b_per_b": round(out_dram_mid, 3),
        "aux_dram_budget_b_per_b": round(decode_aux_dram_budget, 3),
        "faults_per_sec": round(faults_per_sec, 0),
        "max_ns_per_fault": round(max_ns_per_fault, 1) if math.isfinite(max_ns_per_fault) else None,
        "pf_lock_feasible_opt_mid_pess": [pf_lock_feasible_opt, pf_lock_feasible_mid, pf_lock_feasible_pess],
        "max_serial_cyc_per_b_15pct": round(max_serial_cyc_per_b, 3),
        "max_serial_frac_of_work": round(max_serial_frac_of_work, 4),
        "feasible_on_cpu": decode_cpu_cyc_budget >= 0.80 * libdef_cyc,
        "feasible_on_dram": decode_aux_dram_budget >= 0.0,
        "feasible_under_m0_dram": decode_aux_dram_budget >= 4.0,
    }


# ---------------------------------------------------------------------------
# Break-even constructor price ratios (mibz2 plan.py style)
# ---------------------------------------------------------------------------

def breakeven_analysis(
    host: HostSpec,
    corpus: CorpusProfile,
    mode: MemoryMode,
    threads: int = 10,
) -> List[dict]:
    """Compute pre-registered break-even constructor price ratios vs M0_unchecked."""
    m0 = evaluate(host, corpus, mode, STRATEGIES["M0_unchecked"], threads)
    m0_cpu = m0.cpu_cyc_per_b
    u8_cyc = corpus.libdef_cyc_per_b * 1.01
    results = []

    def add_row(lever: str, target_gbs_vs_m0: float, metric: str,
                breakeven_val: float, current_est: float, unit: str, falsifier: str,
                status: str = "ACTIVE") -> None:
        results.append({
            "lever": lever,
            "status": status,
            "corpus": corpus.name,
            "mode": mode.name,
            "threads": threads,
            "m0_gbs": round(m0.gbs_central, 3),
            "metric": metric,
            "breakeven_threshold": round(breakeven_val, 3),
            "current_estimate": round(current_est, 3),
            "unit": unit,
            "predicted_ratio_vs_m0": round(target_gbs_vs_m0, 3),
            "passes_constructor_first": (
                False if status == "STOPPED"
                else (current_est <= breakeven_val if "max" in metric else current_est >= breakeven_val)
            ),
            "falsifier": falsifier,
        })

    # M1: <=192 KiB L2-resident u16 rewind ring + byte re-decode
    m0_huff_u16 = (m0.stages.huff_decode_cyc + m0.stages.lz77_copy_cyc + m0.stages.hdr_build_cyc)
    m0_p2_cyc = m0.stages.pass2_cyc
    m1_max_p1_ratio = (m0_huff_u16 + m0_p2_cyc - u8_cyc) / u8_cyc
    m1_pred = evaluate(host, corpus, mode, STRATEGIES["M1_unchecked"], threads)
    add_row(
        "M1 (<=192K ring + re-decode)",
        m1_pred.gbs_central / m0.gbs_central,
        "max_p1_ratio_vs_u8_for_cpu_parity",
        m1_max_p1_ratio,
        STRATEGIES["M1_unchecked"].p1_ratio_vs_byte,
        "x_u8_decode",
        f"Measured s_m1_linring=1.171x u8_direct (wd-64); re-verify at <=192 KiB L2 ring on i9 vs M0_repaired_branchless.",
        status="ACTIVE",
    )

    # M2a: direct u8 + 1-bit bitmap + sparse marker patch [STOPPED by sparse-direct #11]
    m2_pred = evaluate(host, corpus, mode, STRATEGIES["M2_bitmap_sparse"], threads)
    add_row(
        "M2a (u8 + bitmap + sparse)",
        m2_pred.gbs_central / m0.gbs_central,
        "max_ctor_ratio_vs_u8",
        1.50,
        STRATEGIES["M2_bitmap_sparse"].p1_ratio_vs_byte,
        "x_u8_decode",
        "STOPPED: sparse-direct measured constructor 3.477x u8_direct (206.9 ms vs 59.5 ms), 1.638x slower than M0 total.",
        status="STOPPED",
    )

    # M2b: dead-marker switch [STOPPED by sparse-direct #11]
    m2b_pred = evaluate(host, corpus, mode, STRATEGIES["M2b_dead_switch"], threads)
    live_frac = 1.0 if not corpus.markers_die else min(1.0, (corpus.marker_death_mib * 1024 * 1024) / corpus.chunk_raw_bytes)
    add_row(
        "M2b (dead-marker switch)",
        m2b_pred.gbs_central / m0.gbs_central,
        "max_live_chunk_frac_to_beat_m2a",
        0.65,
        live_frac,
        "frac_of_chunk",
        "STOPPED: fired on 0.00% of wd-64 chunks with +13.9% overhead (3.960x u8_direct constructor).",
        status="STOPPED",
    )

    # M2c: sparse span patch log [STOPPED by sparse-direct #11]
    m2c_pred = evaluate(host, corpus, mode, STRATEGIES["M2c_span_log"], threads)
    add_row(
        "M2c (sparse span patch log)",
        m2c_pred.gbs_central / m0.gbs_central,
        "min_mean_marker_run_bytes",
        4.0,
        corpus.mean_marker_run_b,
        "bytes/run",
        "STOPPED: mean marker run 2.995 < 4.0 on wd-64 1 MiB; +6.2M indirect branches from copy_from_slice.",
        status="STOPPED",
    )

    # M3a-lin: token-level summary (Huffman once + <=192K ring + split tokens + w5 replay)
    m3_pred = evaluate(host, corpus, mode, STRATEGIES["M3_tokens"], threads)
    m3_max_tok_b = 4.0 / 2.0  # break-even aux B/B vs M0 u16 (4.0 B/B DRAM)
    cur_tok_b = corpus.tok_b_per_b if corpus.tok_b_per_b is not None else (2.0 * corpus.symbols_per_byte)
    add_row(
        "M3a-lin (<=192K ring + tokens + replay)",
        m3_pred.gbs_central / m0.gbs_central,
        "max_token_bytes_per_out_byte",
        m3_max_tok_b,
        cur_tok_b,
        "B/B",
        f"Measured 0.2347 B/B wd-64 (0.4169 source, 0.4108 binary); add +0.5 B/B fresh-output RFO (~2.12 B/B DRAM vs 5.66 B/B M0).",
        status="ACTIVE",
    )

    # M3c: tokens-only + jump-backward Phi_k [STOPPED by w2-m3c-jump-phi 096e0824]
    m3c_pred = evaluate(host, corpus, mode, STRATEGIES["M3c_jump_phi"], threads)
    add_row(
        "M3c (tokens-only + jump-backward Phi_k)",
        m3c_pred.gbs_central / m0.gbs_central,
        "max_rev4k_ratio_vs_m3a_lin_ctor",
        1.00,
        1.100 if corpus.name == "wikidata_6" else (3.098 if corpus.name == "source_6" else 1.456),
        "x_m3a_ctor",
        "STOPPED: w2-m3c-jump-phi rev4k lost to m3a_lin_ctor_192k on all 4 corpora (wd-64 1.100x, wd-256 1.176x, source 3.098x, binary 1.456x).",
        status="STOPPED",
    )

    # M4: composable window monoid tree prefix scan [STOPPED at 1 MiB chunking]
    m4_pred = evaluate(host, corpus, mode, STRATEGIES["M4_monoid_tree"], threads)
    m4_win_cyc = WINDOW_BYTES * (0.4 + 1.2 * corpus.marker_frac)
    max_chunk_raw_for_5pct = m4_win_cyc / (0.05 * (m0_cpu / host.eff_cores(threads)))
    add_row(
        "M4 (tree WindowMap scan)",
        m4_pred.gbs_central / m0.gbs_central,
        "max_chunk_raw_bytes_for_5pct_serial_win",
        max_chunk_raw_for_5pct,
        corpus.chunk_raw_bytes,
        "bytes",
        f"STOPPED at 1 MiB chunking: serial_dense is 0.25% of decode (0.37 ms); 4T parallel scan 0.45-0.83x.",
        status="STOPPED",
    )

    # M5: SIMD/safe kernel improvements
    m5_pred = evaluate(host, corpus, mode, STRATEGIES["M5_kernel_m0"], threads)
    add_row(
        "M5 (SIMD + no safe tax + table build)",
        m5_pred.gbs_central / m0.gbs_central,
        "max_kernel_vs_libdeflate",
        0.95,
        STRATEGIES["M5_kernel_m0"].kernel_vs_libdef,
        "x_libdeflate",
        "Must beat 0.95x libdeflate (safe+unchecked) and cut table build from ~23K to ~13K insn/block to justify complexity.",
        status="ACTIVE",
    )

    # M6: Pipelined LUT finder
    m6_pred = evaluate(host, corpus, mode, STRATEGIES["M6_finder_m0"], threads)
    add_row(
        "M6 (pipelined LUT finder)",
        m6_pred.gbs_central / m0.gbs_central,
        "max_finder_cyc_per_b",
        0.06,
        0.045 * (6.694 / corpus.comp_ratio),
        "cyc/B",
        "Finder is only 0.4% Ir in par_t1 (6.2M Ir); M6 pays mainly by removing the phase barrier or on low-ratio files.",
        status="ACTIVE",
    )

    return results


# ---------------------------------------------------------------------------
# Validation against recorded repository benchmarks
# ---------------------------------------------------------------------------

def validate_against_repo() -> List[dict]:
    """Compare model predictions against recorded runs/*.txt and bench-results JSON."""
    checks = []

    def check(name: str, measured_gbs: float, pred: Prediction, tol_frac: float) -> None:
        rel_err = (pred.gbs_central - measured_gbs) / measured_gbs
        checks.append({
            "case": name,
            "measured_gbs": round(measured_gbs, 3),
            "predicted_gbs": round(pred.gbs_central, 3),
            "rel_err_pct": round(100.0 * rel_err, 1),
            "tol_pct": round(100.0 * tol_frac, 1),
            "ok": abs(rel_err) <= tol_frac,
            "host": pred.host,
            "mode": pred.mode,
            "bottleneck": pred.bottleneck,
        })

    s1 = HOSTS["research_host_s1"]
    s2 = HOSTS["research_host_s2"]
    epyc = HOSTS["ci_epyc_7763"]

    # 1. Single-thread in-memory warm baselines (runs/sota-*.txt, pre-restart 2.1 GHz, no CRC)
    ld_nocrc = dataclasses.replace(STRATEGIES["libdeflate_1t"], checks_crc=False)
    check("sota-wikidata libdeflate 1t", 1.106,
          evaluate(s1, CORPORA["wikidata_6"], MEMORY_MODES["in_memory_warm"], ld_nocrc, 1), 0.10)
    check("sota-source libdeflate 1t", 0.657,
          evaluate(s1, CORPORA["source_6"], MEMORY_MODES["in_memory_warm"], ld_nocrc, 1), 0.10)
    check("sota-binary libdeflate 1t", 0.546,
          evaluate(s1, CORPORA["binary_6"], MEMORY_MODES["in_memory_warm"], ld_nocrc, 1), 0.10)

    # 2. par-big.txt (1.34 GB Wikidata, pre-restart, warm in-memory, no CRC)
    m_nocrc_m0 = dataclasses.replace(STRATEGIES["M0_safe"], checks_crc=False)
    check("par-big fast 1t (no CRC)", 1.032,
          evaluate(s1, CORPORA["wikidata_6"], MEMORY_MODES["in_memory_warm"],
                   dataclasses.replace(ld_nocrc, kernel_vs_libdef=1.12, hdr_build_factor=1.0), 1), 0.12)
    check("par-big par-t1 (no CRC)", 0.473,
          evaluate(s1, CORPORA["wikidata_6"], MEMORY_MODES["in_memory_warm"],
                   dataclasses.replace(m_nocrc_m0, parallel=True), 1), 0.20)
    check("par-big par-t2 (no CRC)", 0.906,
          evaluate(s1, CORPORA["wikidata_6"], MEMORY_MODES["in_memory_warm"], m_nocrc_m0, 2), 0.20)
    check("par-big par-t3 (no CRC)", 1.270,
          evaluate(s1, CORPORA["wikidata_6"], MEMORY_MODES["in_memory_warm"], m_nocrc_m0, 3), 0.20)
    check("par-big par-t4 (no CRC)", 1.693,
          evaluate(s1, CORPORA["wikidata_6"], MEMORY_MODES["in_memory_warm"], m_nocrc_m0, 4), 0.20)

    # 3. race-safe.txt (1.34 GB Wikidata, pre-restart, streaming CLI)
    check("race-safe upigz-P4-safe", 1.148,
          evaluate(s1, CORPORA["wikidata_6"], MEMORY_MODES["streaming_cli"], STRATEGIES["M0_safe"], 4, 1342125409), 0.20)
    check("race-safe upigz-P4-unchecked", 1.190,
          evaluate(s1, CORPORA["wikidata_6"], MEMORY_MODES["streaming_cli"], STRATEGIES["M0_unchecked"], 4, 1342125409), 0.20)

    # 4. zbmath-race.txt (10.77 GB zbMATH, post-restart ~2.85 GHz, streaming CLI)
    check("zbmath igzip-1t", 1.449,
          evaluate(s2, CORPORA["zbmath"], MEMORY_MODES["streaming_reused"], STRATEGIES["igzip_1t"], 1, 10765271040), 0.15)
    check("zbmath upigz-P4 safe", 1.487,
          evaluate(s2, CORPORA["zbmath"], MEMORY_MODES["streaming_cli"], STRATEGIES["M0_safe"], 4, 10765271040), 0.22)
    check("zbmath upigz-P4 unchecked", 1.645,
          evaluate(s2, CORPORA["zbmath"], MEMORY_MODES["streaming_cli"], STRATEGIES["M0_unchecked"], 4, 10765271040), 0.22)

    # 5. CI bench-results 7e092a6 (wd-256, 268 MB, EPYC 7763)
    # Note: EPYC 7763 1t runs cleanly, while t=4 on 40 chunks in shared CI VM shows
    # Vec doubling + contention anomaly (rapidgzip also regresses 0.833 -> 0.702 GB/s).
    check("CI 7e092a6 upigz t=1 (main.rs:531 defect)", 0.515,
          evaluate(epyc, CORPORA["wikidata_6"], MEMORY_MODES["fresh_4k_main_rs_531"],
                   dataclasses.replace(STRATEGIES["M0_safe"], parallel=False), 1, 268385295), 0.25)
    check("CI 7e092a6 libdeflate t=1 (fresh 4k)", 0.814,
          evaluate(epyc, CORPORA["wikidata_6"], MEMORY_MODES["fresh_4k_call_only"],
                   STRATEGIES["libdeflate_1t"], 1, 268385295), 0.28)
    check("CI 7e092a6 igzip t=1 (streaming)", 1.052,
          evaluate(epyc, CORPORA["wikidata_6"], MEMORY_MODES["streaming_reused"],
                   STRATEGIES["igzip_1t"], 1, 268385295), 0.25)

    return checks


# ---------------------------------------------------------------------------
# Export & CLI
# ---------------------------------------------------------------------------

def build_export_payload() -> dict:
    i9 = HOSTS["i9_10900k"]
    threads_list = [1, 4, 8, 10, 20]
    strats_list = list(STRATEGIES.keys())
    modes_list = ["streaming_reused", "fresh_4k_call_only", "fresh_4k_drop_included", "fresh_thp_2m"]

    ceilings = {}
    for c_name, corpus in CORPORA.items():
        ceilings[c_name] = {}
        for m_name in modes_list:
            mode = MEMORY_MODES[m_name]
            ceilings[c_name][m_name] = {}
            for s_id in strats_list:
                strat = STRATEGIES[s_id]
                rows = []
                for t in threads_list:
                    if not strat.parallel and t != 1:
                        continue
                    p = evaluate(i9, corpus, mode, strat, t)
                    rows.append({
                        "t": t,
                        "gbs_central": round(p.gbs_central, 3),
                        "gbs_low": round(p.gbs_low, 3),
                        "gbs_high": round(p.gbs_high, 3),
                        "gbs_cpu": round(p.gbs_cpu_bound, 3),
                        "gbs_dram": round(p.gbs_dram_bound, 3),
                        "gbs_pf_lock": round(p.gbs_fault_lock_bound, 3) if math.isfinite(p.gbs_fault_lock_bound) else None,
                        "bottleneck": p.bottleneck,
                        "cpu_cyc_per_b": round(p.cpu_cyc_per_b, 3),
                        "dram_b_per_b": round(p.dram_b_per_b, 3),
                        "ns_per_b": round(p.ns_per_b, 4),
                        "l3_resident": p.stages.l3_resident,
                    })
                ceilings[c_name][m_name][s_id] = rows

    budgets = []
    for target in (3.0, 4.0, 5.0, 8.0, 10.0):
        for m_name in ("streaming_reused", "fresh_4k_call_only", "fresh_4k_drop_included", "fresh_thp_2m"):
            budgets.append(derive_target_budget(i9, CORPORA["wikidata_6"], target, MEMORY_MODES[m_name], 10))

    breakeven = {
        c_name: breakeven_analysis(i9, corpus, MEMORY_MODES["fresh_4k_call_only"], 10)
        for c_name, corpus in CORPORA.items()
    }
    breakeven_stream = {
        c_name: breakeven_analysis(i9, corpus, MEMORY_MODES["streaming_reused"], 10)
        for c_name, corpus in CORPORA.items()
    }

    return {
        "schema": "upigz-cost-model/v1",
        "base_commit": "7e092a6ea42377f0f127aa970f9f35c1b10dabfc",
        "wave3_integration_commit": "ca4c8a7ccd3d912e8ec756021af84e4e25f09c7d",
        "wave3_cloud_vm_ablation_ratios": {
            "wd256_stream_1t": 0.9041,
            "wd256_stream_2t": 0.8569,
            "wd256_stream_4t": 0.9175,
            "wd64_stream_4t": 0.8799,
            "binary_stream_4t": 0.9409,
            "source_stream_4t": 0.8642,
            "wd256_fresh_4t": 0.8901,
            "wd64_fresh_4t": 0.8856,
            "caveat": "Shared 4-vCPU cloud VM (indicative only); not i9-10900K acceptance evidence.",
        },
        "i9_4k_fault_lock_uncertainty": {
            "pf_4k_lock_ns_opt": i9.pf_4k_lock_ns_opt,
            "pf_4k_lock_ns_mid": i9.pf_4k_lock_ns,
            "pf_4k_lock_ns_pess": i9.pf_4k_lock_ns_pess,
            "ceiling_4k_opt_gbs": round(PAGE_4K / i9.pf_4k_lock_ns_opt, 2),
            "ceiling_4k_mid_gbs": round(PAGE_4K / i9.pf_4k_lock_ns, 2),
            "ceiling_4k_pess_gbs": round(PAGE_4K / i9.pf_4k_lock_ns_pess, 2),
            "thp_madvise_note": (
                "Cloud VM MADV_HUGEPAGE showed 100% promotion and 12.1x faster munmap "
                "(11.8 vs 142.7 ns/4 KiB) but bimodal sys spikes (262 -> 5,318 ms, compact_stall=0); "
                "must test calloc_4k vs MADV_HUGEPAGE vs pre-reserved MAP_HUGETLB on bare-metal i9."
            ),
        },
        "stopped_mechanisms": [
            "M2a (direct u8 + 1-bit bitmap + u16 idx): ctor 3.477x u8_direct, 1.638x M0 total",
            "M2b (dead-marker fast switch): 0.00% fires on wd-64/source, +13.9% overhead",
            "M2c (sparse span patch log): mean run 2.995 < 4.0, 1.839-2.258 B/B, +6.21M indirect br",
            "M3a-Ring64k (strict 64 KiB modulo ring): 35-50% slower than RingLinear",
            "M3c (rev4k/rev8k jump-backward Phi_k): 1.100-3.098x slower than m3a_lin_ctor_192k",
            "M4 (parallel tree WindowMap scans @ 1 MiB): 0.45-0.83x vs serial_dense (0.25% of decode)",
            "2-lit multi-literal Huffman entries: 1.1545x regression (2.46x build, +2.71M Bcm)",
            "unsafe MaybeUninit fresh-output buffer: 1.072x vs safe calloc (0% gain)",
        ],
        "hosts": {k: dataclasses.asdict(v) for k, v in HOSTS.items()},
        "corpora": {k: dataclasses.asdict(v) for k, v in CORPORA.items()},
        "validation": validate_against_repo(),
        "ceilings_i9_10900k": ceilings,
        "target_budgets_wikidata_i9_10t": budgets,
        "breakeven_fresh_4k_10t": breakeven,
        "breakeven_streaming_10t": breakeven_stream,
    }


def _fmt_ceil(val: float) -> str:
    return "inf" if not math.isfinite(val) else f"{val:5.2f}"


_DISPLAY_STRATS = (
    "libdeflate_1t", "igzip_1t", "rapidgzip_0_16_2", "libdeflate_mt_members",
    "M0_safe", "M0_unchecked", "M0_repaired_branchless",
    "M1_unchecked", "M2_bitmap_sparse", "M2b_dead_switch", "M2c_span_log",
    "M3_tokens", "M3a_lin_w2_safe", "M3a_lin_w3_composed", "M3c_jump_phi", "M4_monoid_tree",
    "M5_kernel_m0", "M6_finder_m0",
    "M1_M5_M6", "M2b_M5_M6", "M3_M5_M6",
)

_CENSUS_ALIASES = {
    "wikidata_6": ("wd-256", "wd-64"),
    "source_6": ("source",),
    "binary_6": ("binary",),
    "zbmath": ("zbmath",),
}


def load_census_entry(data: object, corpus_name: str, chunk_bytes: Optional[int] = None) -> dict:
    """Resolve a corpus census dict from flat dict, keyed dict, or census.json list format."""
    if isinstance(data, dict):
        if corpus_name in data and isinstance(data[corpus_name], dict):
            return data[corpus_name]
        return data
    if isinstance(data, list):
        candidates = _CENSUS_ALIASES.get(corpus_name, (corpus_name,))
        for alias in candidates:
            matches = [
                row for row in data
                if isinstance(row, dict)
                and row.get("corpus") == alias
                and row.get("chunks_speculative", 0) > 0
            ]
            if not matches:
                continue
            if chunk_bytes is not None:
                exact = [r for r in matches if r.get("chunk_bytes") == chunk_bytes]
                if exact:
                    return exact[0]
            # Prefer 1 MiB chunk if available, otherwise largest speculative chunk
            one_mib = [r for r in matches if r.get("chunk_bytes") == 1024 * 1024]
            if one_mib:
                return one_mib[0]
            return max(matches, key=lambda r: int(r.get("chunk_bytes", 0)))
        raise ValueError(f"No speculative census entry found in list for corpus '{corpus_name}'")
    raise ValueError(f"Unsupported census JSON type: {type(data).__name__}")


def cmd_summary(args: argparse.Namespace) -> None:
    i9 = HOSTS["i9_10900k"]
    corpus = CORPORA[args.corpus]
    mode = MEMORY_MODES[args.mode]
    print(f"=== upigz cost model summary | {i9.name} | {corpus.name} | {mode.name} ===")
    print(f"Corpus: ratio={corpus.comp_ratio:.3f}x, sym/B={corpus.symbols_per_byte:.4f}, "
          f"libdeflate={corpus.libdef_insn_per_b:.2f} insn/B ({corpus.libdef_cyc_per_b:.2f} cyc/B), "
          f"markers={corpus.marker_frac*100:.1f}% (die={corpus.markers_die}), "
          f"reach_b={corpus.backward_reach_byte_frac*100:.2f}%")
    print(f"{'strategy':24s} {'status':9s} {'t':>2s} {'GB/s':>6s} {'[low,high]':>13s} {'cyc/B':>6s} {'DRAM':>5s} {'bound':>8s} {'L3?'}")
    for s_id in _DISPLAY_STRATS:
        if s_id == "libdeflate_mt_members":
            continue
        strat = STRATEGIES[s_id]
        t = 1 if not strat.parallel else args.threads
        p = evaluate(i9, corpus, mode, strat, t)
        print(f"{s_id:24s} {strat.status:9s} {t:2d} {p.gbs_central:6.2f} [{p.gbs_low:4.2f},{p.gbs_high:5.2f}] "
              f"{p.cpu_cyc_per_b:6.2f} {p.dram_b_per_b:5.2f} {p.bottleneck:>8s} {'yes' if p.stages.l3_resident else 'no'}")


def cmd_ceilings(args: argparse.Namespace) -> None:
    i9 = HOSTS["i9_10900k"]
    corpus = CORPORA[args.corpus]
    for m_name in ("streaming_reused", "fresh_4k_call_only", "fresh_thp_2m"):
        mode = MEMORY_MODES[m_name]
        print(f"\n=== i9-10900K ceilings | {corpus.name} | {m_name} ===")
        print(f"{'strategy':24s} {'status':9s} {'t=1':>6s} {'t=4':>6s} {'t=8':>6s} {'t=10':>6s} {'t=20':>6s}  {'10t bound':>9s} {'10t DRAM':>8s}")
        for s_id in _DISPLAY_STRATS:
            strat = STRATEGIES[s_id]
            vals = []
            p10 = None
            for t in (1, 4, 8, 10, 20):
                if not strat.parallel and t != 1:
                    vals.append("   -  ")
                else:
                    p = evaluate(i9, corpus, mode, strat, t)
                    vals.append(f"{p.gbs_central:6.2f}")
                    if t == 10:
                        p10 = p
            b_str = p10.bottleneck if p10 else "-"
            d_str = f"{p10.dram_b_per_b:5.2f}B/B" if p10 else "   -    "
            print(f"{s_id:24s} {strat.status:9s} {' '.join(vals)}  {b_str:>9s} {d_str:>8s}")


def cmd_breakeven(args: argparse.Namespace) -> None:
    i9 = HOSTS["i9_10900k"]
    corpus = CORPORA[args.corpus]
    if args.census:
        data = json.loads(Path(args.census).read_text())
        entry = load_census_entry(data, args.corpus, getattr(args, "chunk_bytes", None))
        corpus = corpus.apply_census(entry)
    mode = MEMORY_MODES[args.mode]
    rows = breakeven_analysis(i9, corpus, mode, args.threads)
    print(f"=== Break-even constructor ratios | {corpus.name} | {mode.name} | t={args.threads} ===")
    for r in rows:
        flag = "STOP" if r.get("status") == "STOPPED" else ("PASS" if r["passes_constructor_first"] else "FAIL")
        print(f"[{flag:4s}] {r['lever']:40s} {r['metric']}={r['breakeven_threshold']:.3f} "
              f"(cur={r['current_estimate']:.3f} {r['unit']}) -> {r['predicted_ratio_vs_m0']:.2f}x M0")


def cmd_budgets(args: argparse.Namespace) -> None:
    i9 = HOSTS["i9_10900k"]
    corpus = CORPORA[args.corpus]
    print(f"=== 3-5 vs 8-10 GB/s feasibility budgets | {corpus.name} | i9-10900K (10T) ===")
    print(f"{'target':>6s} {'mode':23s} {'ns/B':>6s} {'CPU_bud':>7s} {'dec_bud':>7s} {'x_ld':>5s} {'DRAM_b':>6s} {'aux_b':>6s} {'pf_opt/mid/pess'}")
    for target in (3.0, 4.0, 5.0, 8.0, 10.0):
        for m_name in ("streaming_reused", "fresh_4k_call_only", "fresh_4k_drop_included", "fresh_thp_2m"):
            b = derive_target_budget(i9, corpus, target, MEMORY_MODES[m_name], 10)
            pf_s = "/".join("Y" if x else "N" for x in b["pf_lock_feasible_opt_mid_pess"])
            print(f"{target:5.1f}G {m_name:23s} {b['ns_per_b']:6.3f} {b['total_cpu_cyc_budget']:7.2f} "
                  f"{b['decode_cpu_cyc_budget']:7.2f} {b['max_decode_cost_x_libdef']:5.2f} "
                  f"{b['dram_budget_b_per_b']:6.2f} {b['aux_dram_budget_b_per_b']:6.2f} {pf_s}")


def cmd_validate(args: argparse.Namespace) -> None:
    rows = validate_against_repo()
    print("=== Validation against recorded repo benchmarks ===")
    passed = 0
    for r in rows:
        tag = "OK  " if r["ok"] else "MISS"
        passed += int(r["ok"])
        print(f"[{tag}] {r['case']:42s} meas={r['measured_gbs']:6.3f} pred={r['predicted_gbs']:6.3f} "
              f"err={r['rel_err_pct']:+5.1f}% (tol ±{r['tol_pct']:.0f}%) [{r['bottleneck']}]")
    print(f"Summary: {passed}/{len(rows)} checks within tolerance.")


def cmd_export(args: argparse.Namespace) -> None:
    payload = build_export_payload()
    out = Path(args.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(payload, indent=2) + "\n")
    print(f"Wrote {out} ({len(json.dumps(payload))} bytes)")


def main() -> None:
    ap = argparse.ArgumentParser(description="upigz quantitative cost model")
    sub = ap.add_subparsers(dest="cmd", required=True)

    p_sum = sub.add_parser("summary")
    p_sum.add_argument("--corpus", default="wikidata_6", choices=sorted(CORPORA))
    p_sum.add_argument("--mode", default="fresh_4k_call_only", choices=sorted(MEMORY_MODES))
    p_sum.add_argument("--threads", type=int, default=10)
    p_sum.set_defaults(func=cmd_summary)

    p_ceil = sub.add_parser("ceilings")
    p_ceil.add_argument("--corpus", default="wikidata_6", choices=sorted(CORPORA))
    p_ceil.set_defaults(func=cmd_ceilings)

    p_be = sub.add_parser("breakeven")
    p_be.add_argument("--corpus", default="wikidata_6", choices=sorted(CORPORA))
    p_be.add_argument("--mode", default="fresh_4k_call_only", choices=sorted(MEMORY_MODES))
    p_be.add_argument("--threads", type=int, default=10)
    p_be.add_argument("--census", default=None)
    p_be.add_argument("--chunk-bytes", type=int, default=None)
    p_be.set_defaults(func=cmd_breakeven)

    p_bud = sub.add_parser("budgets")
    p_bud.add_argument("--corpus", default="wikidata_6", choices=sorted(CORPORA))
    p_bud.set_defaults(func=cmd_budgets)

    p_val = sub.add_parser("validate")
    p_val.set_defaults(func=cmd_validate)

    p_exp = sub.add_parser("export")
    p_exp.add_argument("--out", default="research/cost_model/baseline_predictions.json")
    p_exp.set_defaults(func=cmd_export)

    args = ap.parse_args()
    args.func(args)


if __name__ == "__main__":
    main()
