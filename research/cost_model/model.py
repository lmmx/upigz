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
        """Override fields cleanly from a Wave 1 census JSON dict."""
        allowed = {f.name for f in dataclasses.fields(self)}
        updates = {k: v for k, v in census.items() if k in allowed and k != "name"}
        updates["provenance"] = f"{self.provenance} + {PARAMETRIC_CENSUS}(wave1)"
        return dataclasses.replace(self, **updates)


CORPORA: Dict[str, CorpusProfile] = {
    "wikidata_6": CorpusProfile(
        name="wikidata_6",
        comp_ratio=6.694,              # wd-256: 268385295 / 40095641
        symbols_per_byte=0.121,        # journal interleaved-inflate census
        literal_share=0.695,
        mean_match_len=24.7,
        match_bytes_share=0.916,
        dist_lt8_share=0.014,
        raw_bytes_per_block=55000.0,   # journal kernel-and-parallel: 30-60 KB
        libdef_hot_insn_per_b=278e6 / 67098933.0,  # 4.143 insn/B (cachegrind)
        libdef_hdr_insn_per_b=17e6 / 67098933.0,   # 0.253 insn/B (cachegrind)
        libdef_ipc=2.32,               # 4.396 / (2.1 / 1.106) from sota-wikidata
        marker_frac=0.25,              # midpoint of measured 7-48%
        markers_die=False,             # never dies in 16 MiB samples
        marker_death_mib=1024.0,
        mean_marker_run_b=2.0,         # journal kernel-and-parallel
        distinct_win_refs=3500,        # midpoint of measured 1K-6K
        chunk_comp_bytes=1024 * 1024,
        igzip_vs_libdef_speed=0.856,   # sota-wikidata: 0.947 / 1.106
        provenance=f"{MEASURED_REPO} (sota-wikidata, k1, cachegrind, wd-256 CI)",
    ),
    "zbmath": CorpusProfile(
        name="zbmath",
        comp_ratio=6.641,              # 10765271040 / 1621106686
        symbols_per_byte=0.095,        # INFERRED placeholder (pending W1 census)
        literal_share=0.68,            # INFERRED placeholder
        mean_match_len=31.0,           # INFERRED placeholder
        match_bytes_share=0.935,       # INFERRED placeholder
        dist_lt8_share=0.012,          # INFERRED placeholder
        raw_bytes_per_block=55000.0,   # INFERRED placeholder
        libdef_hot_insn_per_b=3.20,    # INFERRED from zbmath-race igzip 1.449 GB/s
        libdef_hdr_insn_per_b=0.22,
        libdef_ipc=2.35,
        marker_frac=0.22,              # INFERRED placeholder (pending W1 census)
        markers_die=False,
        marker_death_mib=1024.0,
        mean_marker_run_b=2.2,
        distinct_win_refs=3500,
        chunk_comp_bytes=1024 * 1024,
        igzip_vs_libdef_speed=0.95,    # TTL text, high match density
        provenance=f"{MEASURED_REPO} (zbmath-race ratio) + {INFERRED} (pending W1 census)",
    ),
    "source_6": CorpusProfile(
        name="source_6",
        comp_ratio=4.5,                # INFERRED placeholder (typical C/Py source -6)
        symbols_per_byte=0.237,        # journal interleaved-inflate census
        literal_share=0.623,
        mean_match_len=9.6,
        match_bytes_share=0.853,
        dist_lt8_share=0.032,
        raw_bytes_per_block=45000.0,   # journal: 30-60 KB
        libdef_hot_insn_per_b=569e6 / 67108864.0,  # 8.479 insn/B (cachegrind)
        libdef_hdr_insn_per_b=14e6 / 67108864.0,   # 0.209 insn/B (cachegrind)
        libdef_ipc=2.72,               # 8.687 / (2.1 / 0.657) from sota-source
        marker_frac=0.06,              # dies median 1.6 MiB
        markers_die=True,
        marker_death_mib=1.6,          # journal kernel-and-parallel
        mean_marker_run_b=2.0,
        distinct_win_refs=2500,
        chunk_comp_bytes=1024 * 1024,
        igzip_vs_libdef_speed=0.886,   # sota-source: 0.582 / 0.657
        provenance=f"{MEASURED_REPO} (sota-source, k1, cachegrind) + {INFERRED} (comp_ratio)",
    ),
    "binary_6": CorpusProfile(
        name="binary_6",
        comp_ratio=3.0,                # INFERRED placeholder (typical ELF -6)
        symbols_per_byte=0.249,        # journal interleaved-inflate census
        literal_share=0.642,
        mean_match_len=9.4,
        match_bytes_share=0.840,
        dist_lt8_share=0.030,
        raw_bytes_per_block=30000.0,   # journal: higher hdr/build share on binaries
        libdef_hot_insn_per_b=589e6 / 67108864.0,  # 8.777 insn/B (cachegrind)
        libdef_hdr_insn_per_b=29e6 / 67108864.0,   # 0.432 insn/B (cachegrind)
        libdef_ipc=2.39,               # 9.209 / (2.1 / 0.546) from sota-binary
        marker_frac=0.10,              # dies median 4.4 MiB
        markers_die=True,
        marker_death_mib=4.4,          # journal kernel-and-parallel
        mean_marker_run_b=2.0,
        distinct_win_refs=2500,
        chunk_comp_bytes=1024 * 1024,
        igzip_vs_libdef_speed=0.870,   # sota-binary: 0.475 / 0.546
        provenance=f"{MEASURED_REPO} (sota-binary, k1, cachegrind) + {INFERRED} (comp_ratio)",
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


STRATEGIES: Dict[str, StrategyConfig] = {
    # Control baselines
    "libdeflate_1t": StrategyConfig(
        id="libdeflate_1t", label="libdeflate 1t (control)", parallel=False, safe_build=False,
        kernel_vs_libdef=1.00, hdr_build_factor=1.80, kind="none", p1_ratio_vs_byte=1.0,
        window_chain="none", finder_mode="none", crc_cyc_per_b=0.25,
    ),
    "igzip_1t": StrategyConfig(
        id="igzip_1t", label="igzip/ISA-L 1t (control)", parallel=False, safe_build=False,
        kernel_vs_libdef=1.168, hdr_build_factor=1.50, kind="none", p1_ratio_vs_byte=1.0,
        window_chain="none", finder_mode="none", crc_cyc_per_b=0.22,
    ),
    "rapidgzip_0_16_2": StrategyConfig(
        id="rapidgzip_0_16_2", label="rapidgzip 0.16.2 (--verify)", parallel=True, safe_build=False,
        kernel_vs_libdef=1.22, hdr_build_factor=1.0, kind="u16_full", p1_ratio_vs_byte=1.95,
        window_chain="serial", finder_mode="barrier", sync_overhead=0.045,
        crc_cyc_per_b=0.35, cpu_overhead_mult=1.28, extra_dram_b_per_b=0.5,
    ),
    "libdeflate_mt_members": StrategyConfig(
        id="libdeflate_mt_members", label="libdeflate MT (multi-member oracle)", parallel=True,
        safe_build=False, kernel_vs_libdef=1.00, hdr_build_factor=1.80, kind="none",
        p1_ratio_vs_byte=1.0, window_chain="none", finder_mode="none", sync_overhead=0.010,
        crc_cyc_per_b=0.25,
    ),

    # M0: Current src/par.rs u16 marker-resolve
    "M0_safe": StrategyConfig(
        id="M0_safe", label="M0: src/par.rs u16 resolve (safe)", parallel=True, safe_build=True,
        kernel_vs_libdef=1.13, hdr_build_factor=1.0, kind="u16_full", p1_ratio_vs_byte=1.58,
        window_chain="serial", finder_mode="barrier", sync_overhead=0.018,
    ),
    "M0_unchecked": StrategyConfig(
        id="M0_unchecked", label="M0: src/par.rs u16 resolve (unchecked)", parallel=True,
        safe_build=False, kernel_vs_libdef=1.01, hdr_build_factor=1.0, kind="u16_full",
        p1_ratio_vs_byte=1.58, window_chain="serial", finder_mode="barrier", sync_overhead=0.018,
    ),

    # M1: Bounded 64 KiB u16 ring Pass-1 + known-window byte re-decode Pass-2
    "M1_safe": StrategyConfig(
        id="M1_safe", label="M1: 64 KiB u16 ring + byte re-decode (safe)", parallel=True,
        safe_build=True, kernel_vs_libdef=1.13, hdr_build_factor=1.0, kind="u16_ring_redecode",
        p1_ratio_vs_byte=1.22, window_chain="serial", finder_mode="barrier",
        input_passes=2.0, sync_overhead=0.015,
    ),
    "M1_unchecked": StrategyConfig(
        id="M1_unchecked", label="M1: 64 KiB u16 ring + byte re-decode (unchecked)", parallel=True,
        safe_build=False, kernel_vs_libdef=1.01, hdr_build_factor=1.0, kind="u16_ring_redecode",
        p1_ratio_vs_byte=1.22, window_chain="serial", finder_mode="barrier",
        input_passes=2.0, sync_overhead=0.015,
    ),

    # M2: Direct u8 + rolling 32 KiB 1-bit marker bitmap + sparse marker high-byte stream
    "M2_bitmap_sparse": StrategyConfig(
        id="M2_bitmap_sparse", label="M2: u8 + 1-bit bitmap + sparse patch", parallel=True,
        safe_build=False, kernel_vs_libdef=1.01, hdr_build_factor=1.0, kind="u8_bitmap_sparse",
        p1_ratio_vs_byte=1.25, window_chain="serial", finder_mode="barrier",
        sync_overhead=0.015, chunk_comp_override=256 * 1024,
    ),

    # M2b: M2 + dead-marker switch (zero-marker absorption theorem)
    "M2b_dead_switch": StrategyConfig(
        id="M2b_dead_switch", label="M2b: M2 + dead-marker switch", parallel=True,
        safe_build=False, kernel_vs_libdef=1.01, hdr_build_factor=1.0, kind="u8_bitmap_dead",
        p1_ratio_vs_byte=1.25, window_chain="serial", finder_mode="barrier",
        sync_overhead=0.015, chunk_comp_override=256 * 1024,
    ),

    # M3: Token-level summary (Huffman once, compact split-lane tokens, LZ77 replay)
    "M3_tokens": StrategyConfig(
        id="M3_tokens", label="M3: Huffman-once compact tokens + LZ77 replay", parallel=True,
        safe_build=False, kernel_vs_libdef=1.01, hdr_build_factor=1.0, kind="tokens",
        p1_ratio_vs_byte=0.72, window_chain="serial", finder_mode="barrier",
        sync_overhead=0.015, chunk_comp_override=256 * 1024,
    ),

    # M4: Composable window monoid parallel prefix scan (tree scan, small chunks)
    "M4_monoid_tree": StrategyConfig(
        id="M4_monoid_tree", label="M4: M2 + tree WindowMap prefix scan (128 KiB)", parallel=True,
        safe_build=False, kernel_vs_libdef=1.01, hdr_build_factor=1.0, kind="u8_bitmap_dead",
        p1_ratio_vs_byte=1.25, window_chain="tree", finder_mode="pipelined_lut",
        sync_overhead=0.014, chunk_comp_override=128 * 1024,
    ),

    # M5: Kernel improvements (no safe tax, faster table build, multi-literal entries, AVX2)
    "M5_kernel_m0": StrategyConfig(
        id="M5_kernel_m0", label="M5: AVX2/multi-lit kernel on M0", parallel=True,
        safe_build=False, kernel_vs_libdef=0.84, hdr_build_factor=1.90, kind="u16_full",
        p1_ratio_vs_byte=1.35, window_chain="serial", finder_mode="barrier",
        simd_resolve=True, sync_overhead=0.015,
    ),

    # M6: Pipelined LUT-prefiltered block finder overlapped with Pass 1
    "M6_finder_m0": StrategyConfig(
        id="M6_finder_m0", label="M6: LUT pipelined finder on M0 (unchecked)", parallel=True,
        safe_build=False, kernel_vs_libdef=1.01, hdr_build_factor=1.0, kind="u16_full",
        p1_ratio_vs_byte=1.58, window_chain="serial", finder_mode="pipelined_lut",
        sync_overhead=0.015,
    ),

    # Combined frontiers
    "M1_M5_M6": StrategyConfig(
        id="M1_M5_M6", label="M1+M5+M6: 64 KiB ring + re-decode + SIMD + LUT finder", parallel=True,
        safe_build=False, kernel_vs_libdef=0.84, hdr_build_factor=1.90, kind="u16_ring_redecode",
        p1_ratio_vs_byte=1.12, window_chain="tree", finder_mode="pipelined_lut",
        input_passes=2.0, simd_resolve=True, sync_overhead=0.012,
    ),
    "M2b_M5_M6": StrategyConfig(
        id="M2b_M5_M6", label="M2b+M5+M6: u8+bitmap+dead + SIMD + LUT finder", parallel=True,
        safe_build=False, kernel_vs_libdef=0.84, hdr_build_factor=1.90, kind="u8_bitmap_dead",
        p1_ratio_vs_byte=1.14, window_chain="tree", finder_mode="pipelined_lut",
        simd_resolve=True, sync_overhead=0.012, chunk_comp_override=256 * 1024,
    ),
    "M3_M5_M6": StrategyConfig(
        id="M3_M5_M6", label="M3+M5+M6: token summary + SIMD + LUT finder", parallel=True,
        safe_build=False, kernel_vs_libdef=0.84, hdr_build_factor=1.90, kind="tokens",
        p1_ratio_vs_byte=0.66, window_chain="tree", finder_mode="pipelined_lut",
        simd_resolve=True, sync_overhead=0.012, chunk_comp_override=256 * 1024,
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
        # M0 / rapidgzip: Pass 1 writes full u16 symbols (2 B/B), Pass 2 resolves u16 -> u8.
        # Decomposed from real code (src/fast.rs:377-406, src/par.rs:421-428):
        # - Huffman bit-chain does slightly more work in u16 (~1.12x)
        # - LZ77 copy uses PW=4 symbols/word (half of u8's PW=8!), ~1.65x more loop/copy work
        # - Pass-2 resolve is safe bounds-checked scalar loop with random 32 KiB gather (~1.45 cyc/B @ 25% markers)
        p1_scale_base = (strat.p1_ratio_vs_byte / 1.58) * strat.cpu_overhead_mult
        hdr_cyc = hdr_u8
        huff_cyc = huff_u8 * (1.12 * p1_scale_base)
        lz77_cyc = lz77_u8 * (1.65 * p1_scale_base)
        # 64 KiB marker init per chunk (32768 * 2 B)
        repr_cyc = 0.04 + (WINDOW_BYTES * 2.0 * 0.25) / chunk_raw
        # Pass-2 resolve: reads 2 B/B u16, lookup into 32 KiB window (L1/L2) for markers, writes 1 B/B u8
        if strat.simd_resolve:
            pass2_cyc = 0.32 + 0.65 * corpus.marker_frac
        else:
            # Safe bounds-checked scalar loop in src/par.rs:421-428
            pass2_cyc = 0.90 + 2.20 * corpus.marker_frac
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
        # M1: Pass 1 decodes into a 64 KiB u16 ring (128 KiB -> fits in 256 KiB L2!),
        # keeping only the final 32 KiB window map. Pass 2 re-decodes straight to u8!
        p1_scale = strat.p1_ratio_vs_byte * strat.cpu_overhead_mult
        hdr_cyc = hdr_u8 * 2.0
        huff_cyc = huff_u8 * (p1_scale + 1.0)
        lz77_cyc = lz77_u8 * (p1_scale + 1.0)
        # Ring wrap arithmetic + final 32 KiB snapshot
        repr_cyc = 0.08 + (WINDOW_BYTES * 1.2) / chunk_raw
        # Pass 2 is already counted inside hdr/huff/lz77 above; report marginal note 0
        pass2_cyc = 0.0
        aux_ws_per_core = 64 * 1024 * 2  # 128 KiB ring -> L2-resident!
        # Only ring tail (32 KiB) leaves L2; input re-read mostly hits L3
        dram_aux_low, dram_aux_mid, dram_aux_high = 0.0, 0.05, 0.15
        window_cyc = (WINDOW_BYTES * 1.2) / chunk_raw
        window_serial_cyc = window_cyc if strat.window_chain == "serial" else window_cyc * 0.15
        input_passes = strat.input_passes
    elif strat.kind in ("u8_bitmap_sparse", "u8_bitmap_dead"):
        # M2 / M2b: Pass 1 writes u8 directly into chunk buffer, maintains a rolling
        # 32 KiB 1-bit marker bitmap (4 KiB, L1d-resident!) plus a chunk bitmap (0.125 B/B)
        # and sparse marker high-byte stream (1 B per marker, since low 8 bits sit in u8 output).
        eff_m = corpus.marker_frac * live_frac
        p1_scale = 1.0 + (strat.p1_ratio_vs_byte - 1.0) * live_frac
        hdr_cyc = hdr_u8
        huff_cyc = huff_u8 * p1_scale
        lz77_cyc = lz77_u8 * p1_scale
        # Maintain rolling 4 KiB L1d bitmap + emit chunk bitmap & high byte for markers
        if strat.simd_resolve:
            repr_cyc = (0.12 + 0.45 * eff_m) * live_frac + 0.03 * (1.0 - live_frac)
            pass2_cyc = (0.14 + 0.70 * eff_m) * live_frac
        else:
            repr_cyc = (0.22 + 0.85 * eff_m) * live_frac + 0.05 * (1.0 - live_frac)
            pass2_cyc = (0.25 + 1.15 * eff_m) * live_frac
        if strat.p2_cpu_override is not None:
            pass2_cyc = strat.p2_cpu_override
        # Auxiliary buffers per chunk: 1-bit bitmap (0.125 B/B) + high byte stream (eff_m B/B)
        aux_b_per_b = (0.125 + eff_m) * live_frac
        aux_ws_per_core = 4096 + aux_b_per_b * chunk_raw
        total_ws = (t + 2) * (aux_ws_per_core + out_ws_per_core)
        if total_ws <= host.l3_bytes * 0.90:
            # L3-resident chunk: aux write + read stay inside 20 MiB L3!
            dram_aux_low = 0.0
            dram_aux_mid = 0.10 * aux_b_per_b
            dram_aux_high = 0.35 * aux_b_per_b
        else:
            # Spills L3 -> 2x aux (write + read) + RFO on sparse u8 patch
            dram_aux_low = 1.8 * aux_b_per_b
            dram_aux_mid = 2.2 * aux_b_per_b
            dram_aux_high = 2.8 * aux_b_per_b
        # Window transfer: 32 KiB tail with bitmap-guided resolution
        window_cyc = (WINDOW_BYTES * (0.4 + 1.2 * corpus.marker_frac)) / chunk_raw
        if strat.window_chain == "tree":
            # Blelloch parallel prefix scan: O(log n) span; small parallel work overhead
            window_cyc *= 1.8
            window_serial_cyc = (WINDOW_BYTES * 0.8 * math.log2(max(2, n_chunks))) / max(1.0, stream_bytes)
        else:
            window_serial_cyc = window_cyc
        input_passes = 1.0
    elif strat.kind == "tokens":
        # M3: Huffman decode ONCE into compact split-lane tokens:
        # ~3 bytes/token avg (1B tag/lit, or len+dist u16/u24 packed) -> ~3 * symbols_per_byte B/B.
        # Constructor-first rule: Pass 1 MUST also maintain a 32 KiB L2-resident WindowMap ring
        # (or replay tail after window arrives) so chunk k+1 gets its exact boundary window!
        # Pass 2 replays LZ77 copies from known window straight to u8 (no Huffman, but still
        # pays per-token literal-vs-match branch + token load/unpack).
        tok_b_per_b = 3.0 * corpus.symbols_per_byte  # ~0.36 B/B on wikidata, ~0.75 B/B on binary!
        p1_scale = strat.p1_ratio_vs_byte
        hdr_cyc = hdr_u8
        huff_cyc = huff_u8 * (1.05 * (p1_scale / 0.72))  # Huffman once
        lz77_cyc = 0.0  # full output replay deferred to Pass 2
        # Split-lane token pack + 32 KiB WindowMap ring maintenance (constructor cost!)
        repr_cyc = 0.35 + 2.2 * corpus.symbols_per_byte
        if strat.simd_resolve:
            repr_cyc *= 0.80
        # Pass 2: token dispatch + LZ77 replay straight into u8 (no bit-reading, no Huffman)
        replay_mult = 0.82 if strat.simd_resolve else 1.00
        pass2_cyc = lz77_u8 * replay_mult + (0.95 if strat.simd_resolve else 1.45) * corpus.symbols_per_byte
        if strat.p2_cpu_override is not None:
            pass2_cyc = strat.p2_cpu_override
        aux_ws_per_core = tok_b_per_b * chunk_raw + 64 * 1024
        total_ws = (t + 2) * (aux_ws_per_core + out_ws_per_core)
        if total_ws <= host.l3_bytes * 0.90:
            dram_aux_low = 0.0
            dram_aux_mid = 0.15 * tok_b_per_b
            dram_aux_high = 0.45 * tok_b_per_b
        else:
            dram_aux_low = 1.8 * tok_b_per_b
            dram_aux_mid = 2.2 * tok_b_per_b
            dram_aux_high = 2.8 * tok_b_per_b
        window_cyc = (WINDOW_BYTES * 0.9) / chunk_raw
        if strat.window_chain == "tree":
            window_cyc *= 1.8
            window_serial_cyc = (WINDOW_BYTES * 0.8 * math.log2(max(2, n_chunks))) / max(1.0, stream_bytes)
        else:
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
    m0_dram = m0.dram_b_per_b
    u8_cyc = corpus.libdef_cyc_per_b * 1.01
    hdr_cyc = (corpus.libdef_hdr_insn_per_b / corpus.libdef_ipc) * 1.77
    m0_p1_cyc = u8_cyc * 1.58
    m0_p2_cyc = 0.55 + 1.35 * corpus.marker_frac
    results = []

    def add_row(lever: str, target_gbs_vs_m0: float, metric: str,
                breakeven_val: float, current_est: float, unit: str, falsifier: str) -> None:
        results.append({
            "lever": lever,
            "corpus": corpus.name,
            "mode": mode.name,
            "threads": threads,
            "m0_gbs": round(m0.gbs_central, 3),
            "metric": metric,
            "breakeven_threshold": round(breakeven_val, 3),
            "current_estimate": round(current_est, 3),
            "unit": unit,
            "predicted_ratio_vs_m0": round(target_gbs_vs_m0, 3),
            "passes_constructor_first": current_est <= breakeven_val if "max" in metric else current_est >= breakeven_val,
            "falsifier": falsifier,
        })

    # M1: 64 KiB u16 ring + byte re-decode
    # CPU break-even: p1_ratio * u8_cyc + u8_cyc <= m0_p1_cyc + m0_p2_cyc
    m0_huff_u16 = (m0.stages.huff_decode_cyc + m0.stages.lz77_copy_cyc + m0.stages.hdr_build_cyc)
    m0_p2_cyc = m0.stages.pass2_cyc
    m1_max_p1_ratio = (m0_huff_u16 + m0_p2_cyc - u8_cyc) / u8_cyc
    m1_pred = evaluate(host, corpus, mode, STRATEGIES["M1_unchecked"], threads)
    add_row(
        "M1 (ring + re-decode)",
        m1_pred.gbs_central / m0.gbs_central,
        "max_p1_ratio_vs_u8_for_cpu_parity",
        m1_max_p1_ratio,
        STRATEGIES["M1_unchecked"].p1_ratio_vs_byte,
        "x_u8_decode",
        f"Abort CPU-win claim if F2 isolated 64 KiB ring Pass-1 exceeds {m1_max_p1_ratio:.2f}x u8 kernel (still wins on DRAM when M0 is BW-bound).",
    )

    # M2: direct u8 + 1-bit bitmap + sparse marker patch
    # On DRAM, M2 aux (2.2*(0.125 + m) = 0.275 + 2.2*m) < M0's 4.0 B/B for ALL m in [0, 1].
    # So compute the CPU break-even marker fraction where M2's repr+patch <= M0's extra u16+resolve CPU:
    m0_extra_cpu = max(0.0, (m0_huff_u16 - u8_cyc) + m0_p2_cyc)
    # M2 extra CPU ~= (0.25 * u8_cyc + 0.22 + 0.25) + m * (0.85 + 1.15)
    m2_fixed_cpu = 0.25 * u8_cyc + 0.47
    m2_max_m_cpu = min(1.0, max(0.0, (m0_extra_cpu - m2_fixed_cpu) / 2.00))
    m2_pred = evaluate(host, corpus, mode, STRATEGIES["M2_bitmap_sparse"], threads)
    add_row(
        "M2 (u8 + bitmap + sparse)",
        m2_pred.gbs_central / m0.gbs_central,
        "max_marker_frac_for_cpu_win",
        m2_max_m_cpu,
        corpus.marker_frac,
        "frac_of_bytes",
        f"DRAM always beats M0 u16 for all m in [0,1]; CPU breaks even around m={m2_max_m_cpu:.2f} (re-plug Wave 1 census marker_frac).",
    )

    # M2b: dead-marker switch
    # Only pays off if live_frac <= 0.65 (markers die well inside chunk)
    m2b_pred = evaluate(host, corpus, mode, STRATEGIES["M2b_dead_switch"], threads)
    live_frac = 1.0 if not corpus.markers_die else min(1.0, (corpus.marker_death_mib * 1024 * 1024) / corpus.chunk_raw_bytes)
    add_row(
        "M2b (dead-marker switch)",
        m2b_pred.gbs_central / m0.gbs_central,
        "max_live_chunk_frac_to_beat_m2",
        0.65,
        live_frac,
        "frac_of_chunk",
        "Confirmed ineffective on Wikidata (markers never die in 16 MiB samples); only pays on source/binary or >16 MiB chunks.",
    )

    # M3: token-level summary (Huffman once + compact split-lane tokens + LZ77 replay)
    # Break-even token cost: (token_encode + replay) <= m0_p1_lz77 + m0_p2_resolve
    m3_pred = evaluate(host, corpus, mode, STRATEGIES["M3_tokens"], threads)
    # Approximate token bytes/byte break-even vs M0 u16 (4 B/B DRAM)
    m3_max_tok_b = 4.0 / 2.2
    cur_tok_b = 3.0 * corpus.symbols_per_byte
    add_row(
        "M3 (compact tokens + replay)",
        m3_pred.gbs_central / m0.gbs_central,
        "max_token_bytes_per_out_byte",
        m3_max_tok_b,
        cur_tok_b,
        "B/B",
        f"If symbols/byte > {m3_max_tok_b / 3.0:.2f} with 3B/token encoding, token traffic exceeds DRAM budget when spilling L3.",
    )

    # M4: composable window monoid tree prefix scan
    # Break-even chunk size where serial 32 KiB window handoff exceeds 5% of 10-core wall time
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
        f"Serial window handoff is <5% of wall time for chunks > {max_chunk_raw_for_5pct / 1024:.0f} KiB; tree scan pays only for small L3-fit chunks or t >= 10.",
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
        "Finder is only 0.12 cyc/B on Wikidata (1-3% of wall at 10t); M6 pays mainly by eliminating the phase barrier or on low-ratio/dynamic-sparse files.",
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


def cmd_summary(args: argparse.Namespace) -> None:
    i9 = HOSTS["i9_10900k"]
    corpus = CORPORA[args.corpus]
    mode = MEMORY_MODES[args.mode]
    print(f"=== upigz cost model summary | {i9.name} | {corpus.name} | {mode.name} ===")
    print(f"Corpus: ratio={corpus.comp_ratio:.3f}x, sym/B={corpus.symbols_per_byte:.3f}, "
          f"libdeflate={corpus.libdef_insn_per_b:.2f} insn/B ({corpus.libdef_cyc_per_b:.2f} cyc/B), "
          f"markers={corpus.marker_frac*100:.0f}% (die={corpus.markers_die})")
    print(f"{'strategy':24s} {'t':>2s} {'GB/s':>6s} {'[low,high]':>13s} {'cyc/B':>6s} {'DRAM':>5s} {'bound':>8s} {'L3?'}")
    for s_id in ("libdeflate_1t", "igzip_1t", "rapidgzip_0_16_2",
                 "M0_safe", "M0_unchecked", "M1_unchecked",
                 "M2_bitmap_sparse", "M2b_dead_switch", "M3_tokens",
                 "M4_monoid_tree", "M5_kernel_m0", "M6_finder_m0",
                 "M1_M5_M6", "M2b_M5_M6", "M3_M5_M6"):
        strat = STRATEGIES[s_id]
        t = 1 if not strat.parallel else args.threads
        p = evaluate(i9, corpus, mode, strat, t)
        print(f"{s_id:24s} {t:2d} {p.gbs_central:6.2f} [{p.gbs_low:4.2f},{p.gbs_high:5.2f}] "
              f"{p.cpu_cyc_per_b:6.2f} {p.dram_b_per_b:5.2f} {p.bottleneck:>8s} {'yes' if p.stages.l3_resident else 'no'}")


def cmd_ceilings(args: argparse.Namespace) -> None:
    i9 = HOSTS["i9_10900k"]
    corpus = CORPORA[args.corpus]
    for m_name in ("streaming_reused", "fresh_4k_call_only", "fresh_thp_2m"):
        mode = MEMORY_MODES[m_name]
        print(f"\n=== i9-10900K ceilings | {corpus.name} | {m_name} ===")
        print(f"{'strategy':22s} {'t=1':>6s} {'t=4':>6s} {'t=8':>6s} {'t=10':>6s} {'t=20':>6s}  {'10t bound':>9s} {'10t DRAM':>8s}")
        for s_id in ("libdeflate_1t", "igzip_1t", "rapidgzip_0_16_2", "libdeflate_mt_members",
                     "M0_safe", "M0_unchecked", "M1_unchecked", "M2_bitmap_sparse",
                     "M2b_dead_switch", "M3_tokens", "M4_monoid_tree", "M5_kernel_m0",
                     "M6_finder_m0", "M1_M5_M6", "M2b_M5_M6", "M3_M5_M6"):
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
            print(f"{s_id:22s} {' '.join(vals)}  {b_str:>9s} {d_str:>8s}")


def cmd_breakeven(args: argparse.Namespace) -> None:
    i9 = HOSTS["i9_10900k"]
    corpus = CORPORA[args.corpus]
    if args.census:
        data = json.loads(Path(args.census).read_text())
        corpus = corpus.apply_census(data.get(args.corpus, data))
    mode = MEMORY_MODES[args.mode]
    rows = breakeven_analysis(i9, corpus, mode, args.threads)
    print(f"=== Break-even constructor ratios | {corpus.name} | {mode.name} | t={args.threads} ===")
    for r in rows:
        flag = "PASS" if r["passes_constructor_first"] else "FAIL"
        print(f"[{flag}] {r['lever']:36s} {r['metric']}={r['breakeven_threshold']:.3f} "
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
