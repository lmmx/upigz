#!/usr/bin/env python3
"""Independently calibrated CFAR primitive-price model (v3) for upigz.

Key v3 improvements (STRICT ZERO REFIT on physical i9 receipts 832366c2 / 269128ff):
  1. Dual-geometry Cachegrind (`--cache-sim=yes --branch-sim=yes`, dynamic `events:` parsing):
       - `--LL=262144,8,64`   -> `L2m_256K` (DLmr + DLmw)
       - `--LL=20971520,20,64` -> `Ir`, `Bcm` (Bcm + Bim), `DLm_20M` (DLmr + DLmw)
  2. Four independent nonnegative additive price vectors per arm family (`Ir`, `Bcm`,
     `L2m_256K`, `DLm_20M`) via column-normalized NNLS, with `ir_call_base` anchored
     to measured `tiny_1b_startup` probe per binary (`master`, `w3`, `w5`, `w6`).
  3. 16 dedicated arm families (12 v2 families + `w3_m0_branchless_composed`,
     `w5_highthread_fresh`, `w6_stream_ht`, `w6_fresh_w3_swar`).
  4. Shared synthetic probes including `finder_w6_swar_b0` (`upigz_w6_candidate`).
  5. Per-family `ipc_base_skylake` derived from `core.json` non-mispredicted
     `insns_per_iter / mca_cycles` (no branch double-counting).
  6. TRIPLE zero-leakage guard blocking validation `name`, `gz_sha256`, AND `raw_sha256`
     across ALL THREE splits (`corpus_split.json`, `corpus_split_v2.json`, `corpus_split_v3.json`).

Output:
  - research/perf_interface/evidence/frozen_primitive_prices_v3.json
"""
from __future__ import annotations

import concurrent.futures
import gzip
import hashlib
import json
import random
import subprocess
import tempfile
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parent
EV = ROOT / "evidence"
EV.mkdir(parents=True, exist_ok=True)
CORP = Path("/home/antigravity/upigz-perf-corpora")
DISTILLATE = ROOT / "distillate" / "target" / "release" / "upigz_distillate"
OUT_JSON = EV / "frozen_primitive_prices_v3.json"

REF_MASTER_SAFE = Path("/home/antigravity/wt/ref-master/target-safe/release/upigz")
REF_W3 = Path("/home/antigravity/wt/ref-w3/target/release/upigz_integration_candidate")
REF_W5 = Path("/home/antigravity/wt/ref-w5-cc8d/target/release/upigz_w5_candidate")
REF_W6 = Path("/home/antigravity/wt/ref-w6-08209bd/research/w6_candidate/target/release/upigz_w6_candidate")

LL_256K = "262144,8,64"
LL_20M = "20971520,20,64"
W5_BYPASS_B2_BYTES = 1024 * 1024
METRICS = ("Ir", "Bcm", "L2m_256K", "DLm_20M")


def sha256_file(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def sha256_bytes(b: bytes) -> str:
    return hashlib.sha256(b).hexdigest()


def parse_cg_file(txt: str) -> dict[str, int]:
    """Dynamically parse Cachegrind `events:` + `summary:` lines (Valgrind >=3.22 safe)."""
    events: list[str] = []
    summary: list[int] = []
    for line in txt.splitlines():
        if line.startswith("events:"):
            events = line.split()[1:]
        elif line.startswith("summary:"):
            summary = [int(x.replace(",", "")) for x in line.split()[1:]]
    if not events or not summary:
        raise ValueError("Missing events:/summary: line in Cachegrind output")
    d = dict(zip(events, summary))
    for req in ("Ir", "DLmr", "DLmw", "Bcm"):
        if req not in d:
            raise ValueError(f"Cachegrind output missing required event '{req}' (events={events})")
    return {
        "Ir": int(d.get("Ir", 0)),
        "Bcm": int(d.get("Bcm", 0)) + int(d.get("Bim", 0)),
        "DLm": int(d.get("DLmr", 0)) + int(d.get("DLmw", 0)),
        "D1m": int(d.get("D1mr", 0)) + int(d.get("D1mw", 0)),
    }


def run_cg_single(cmd: list[str], ll: str) -> dict[str, int]:
    with tempfile.TemporaryDirectory() as td:
        cg_out = Path(td) / "cg.out"
        full = [
            "valgrind", "--tool=cachegrind",
            "--I1=32768,8,64", "--D1=32768,8,64", f"--LL={ll}",
            "--cache-sim=yes", "--branch-sim=yes",
            f"--cachegrind-out-file={cg_out}",
        ] + cmd
        subprocess.run(full, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True)
        return parse_cg_file(cg_out.read_text())


def run_cg_dual(cmd: list[str]) -> dict[str, int]:
    r20 = run_cg_single(cmd, LL_20M)
    r256 = run_cg_single(cmd, LL_256K)
    return {
        "Ir": r20["Ir"],
        "Bcm": r20["Bcm"],
        "L2m_256K": r256["DLm"],
        "DLm_20M": r20["DLm"],
    }


def subtract_cg_dual(obs: dict[str, int], base: dict[str, int]) -> dict[str, int]:
    return {m: max(0, int(obs.get(m, 0)) - int(base.get(m, 0))) for m in METRICS}


def get_cost_ops_full(impl_k: str, arm: str, mode: str, t: int, cb: int, path: Path) -> dict:
    with tempfile.TemporaryDirectory() as td:
        dag_p = Path(td) / "x.dag"
        out = subprocess.check_output([
            str(DISTILLATE), "record", "--impl", impl_k, "--arm", arm, "--mode", mode,
            "--threads", str(t), "--chunk-bytes", str(cb),
            "--input", str(path), "--dag-out", str(dag_p),
        ], text=True)
        return json.loads(out)


def assert_calibration_only_v3(
    corpora_names: list[str],
    split_v1: dict,
    split_v2: dict | None = None,
    split_v3: dict | None = None,
    corpora_gz_sha256: dict[str, str] | None = None,
    corpora_raw_sha256: dict[str, str] | None = None,
) -> None:
    """Hard TRIPLE zero-leakage guard across v1, v2, and v3 splits."""
    v1_bad = {n for n, m in split_v1["corpora"].items() if m["split"] != "calibration"}
    v2_bad = set(split_v2["corpora"].keys()) if split_v2 else set()
    v3_bad = set(split_v3["corpora"].keys()) if split_v3 else set()

    val_gz = {m["gz_sha256"] for m in split_v1["corpora"].values() if m["split"] != "calibration"}
    val_raw = {m["raw_sha256"] for m in split_v1["corpora"].values() if m["split"] != "calibration" and m.get("raw_sha256")}
    if split_v2:
        val_gz |= {m["gz_sha256"] for m in split_v2["corpora"].values() if m.get("gz_sha256")}
        val_raw |= {m["raw_sha256"] for m in split_v2["corpora"].values() if m.get("raw_sha256")}
    if split_v3:
        val_gz |= {m["gz_sha256"] for m in split_v3["corpora"].values() if m.get("gz_sha256")}
        val_raw |= {m["raw_sha256"] for m in split_v3["corpora"].values() if m.get("raw_sha256")}

    for name in corpora_names:
        if name in v3_bad:
            raise ValueError(f"VALIDATION_V3 LEAKAGE GUARD: corpus '{name}' is in corpus_split_v3.json")
        if name in v2_bad:
            raise ValueError(f"VALIDATION_V2 LEAKAGE GUARD: corpus '{name}' is in corpus_split_v2.json")
        if name in v1_bad:
            raise ValueError(f"VALIDATION_V1 LEAKAGE GUARD: corpus '{name}' has split != 'calibration'")
        if name not in split_v1["corpora"]:
            raise ValueError(f"VALIDATION LEAKAGE GUARD: unknown corpus '{name}'")
        if corpora_gz_sha256 and name in corpora_gz_sha256:
            if corpora_gz_sha256[name] in val_gz:
                raise ValueError(f"GZ_SHA256 LEAKAGE GUARD: '{name}' matches a validation gz_sha256")
        if corpora_raw_sha256 and name in corpora_raw_sha256:
            if corpora_raw_sha256[name] in val_raw:
                raise ValueError(f"RAW_SHA256 LEAKAGE GUARD: '{name}' matches a validation raw_sha256")


def nnls_coord(rows: list[tuple[list[float], float]], ridge: float = 1e-6, iters: int = 1200) -> list[float]:
    if not rows:
        return []
    d = len(rows[0][0])
    scales = [max(abs(xs[j]) for xs, _ in rows) or 1.0 for j in range(d)]
    srows = [([xs[j] / scales[j] for j in range(d)], y) for xs, y in rows]
    w = [0.0] * d
    for _ in range(iters):
        for j in range(d):
            num = 0.0
            den = ridge
            for xs, y in srows:
                xj = xs[j]
                if xj == 0.0:
                    continue
                pred_other = sum(w[k] * xs[k] for k in range(d) if k != j)
                num += xj * (y - pred_other)
                den += xj * xj
            w[j] = max(0.0, num / den) if den > 1e-18 else 0.0
    return [w[j] / scales[j] for j in range(d)]


def _wrap_gz_raw(defl: bytes, raw: bytes) -> bytes:
    return (
        b"\x1f\x8b\x08\x00\x00\x00\x00\x00\x00\x03"
        + defl
        + (zlib.crc32(raw) & 0xffffffff).to_bytes(4, "little")
        + (len(raw) & 0xffffffff).to_bytes(4, "little")
    )


def _deflate_n_blocks(raw_chunk: bytes, n_blocks: int, level: int) -> bytes:
    co = zlib.compressobj(level, zlib.DEFLATED, -15)
    parts = []
    full_raw = bytearray()
    for i in range(n_blocks):
        parts.append(co.compress(raw_chunk))
        full_raw.extend(raw_chunk)
        if i + 1 < n_blocks:
            parts.append(co.flush(zlib.Z_FULL_FLUSH))
    parts.append(co.flush())
    return _wrap_gz_raw(b"".join(parts), bytes(full_raw))


def _stored_gz(seed: int, n_bytes: int) -> bytes:
    return gzip.compress(random.Random(seed).randbytes(n_bytes), compresslevel=0, mtime=0)


def _fixed_chain_gz(n_empty: int) -> bytes:
    bits = nb = 0
    out = bytearray()
    def push(val: int, k: int) -> None:
        nonlocal bits, nb
        bits |= val << nb
        nb += k
        while nb >= 8:
            out.append(bits & 0xff)
            bits >>= 8
            nb -= 8
    for _ in range(n_empty):
        push(0b010, 3)
        push(0, 7)
    push(0b011, 3)
    push(0, 7)
    if nb > 0:
        out.append(bits & 0xff)
    return _wrap_gz_raw(bytes(out), b"")


def measure_micro_probes_v3() -> dict:
    """Measure shared synthetic primitives (dual geometry) across master/w3/w5/w6."""
    print("=== Measuring Calibration-Only Synthetic Micro-Probes (v3, dual geometry) ===")
    with tempfile.TemporaryDirectory() as td:
        tp = Path(td)
        p_1b = tp / "probe_1b.gz"
        p_1b.write_bytes(gzip.compress(b"x", compresslevel=6, mtime=0))

        # 1. Tiny 1-byte startup probes per binary family
        startup = {
            "master": run_cg_dual([str(REF_MASTER_SAFE), "zcat", str(p_1b), "1", "1024"]),
            "w3": subtract_cg_dual(
                run_cg_dual([str(REF_W3), "cg", "stream", "m3a_lin_composed", str(p_1b), "1048576", "1"]),
                run_cg_dual([str(REF_W3), "cg", "none", "m3a_lin_composed", str(p_1b), "1048576", "1"]),
            ),
            "w5": subtract_cg_dual(
                run_cg_dual([str(REF_W5), "cg", "stream", "w5_direct_1t", str(p_1b), "1048576", "1"]),
                run_cg_dual([str(REF_W5), "cg", "none", "w5_direct_1t", str(p_1b), "1048576", "1"]),
            ),
            "w6": subtract_cg_dual(
                run_cg_dual([str(REF_W6), "cg", "stream", "w5_direct_1t", str(p_1b), "1048576", "1"]),
                run_cg_dual([str(REF_W6), "cg", "none", "w5_direct_1t", str(p_1b), "1048576", "1"]),
            ),
        }

        # 2. Stored + CRC slope (256 KiB vs 1 MiB)
        p_st_256 = tp / "st_256.gz"
        p_st_1m = tp / "st_1m.gz"
        p_st_256.write_bytes(_stored_gz(101, 256 * 1024))
        p_st_1m.write_bytes(_stored_gz(102, 1024 * 1024))
        n_256 = run_cg_dual([str(REF_W5), "cg", "none", "w5_direct_1t", str(p_st_256), "1048576", "1"])
        n_1m = run_cg_dual([str(REF_W5), "cg", "none", "w5_direct_1t", str(p_st_1m), "1048576", "1"])
        c_256 = subtract_cg_dual(run_cg_dual([str(REF_W5), "cg", "stream", "w5_direct_1t", str(p_st_256), "1048576", "1"]), n_256)
        c_1m = subtract_cg_dual(run_cg_dual([str(REF_W5), "cg", "stream", "w5_direct_1t", str(p_st_1m), "1048576", "1"]), n_1m)
        d_st = 768 * 1024
        stored_crc_per_b = {m: round(max(0.0, (c_1m[m] - c_256[m]) / d_st), 6) for m in METRICS}

        # 3. Dynamic block header delta (32 vs 1)
        pat = b"microprobe_dynamic_header_pattern_0123456789abcdef\n" * 80
        p_d1 = tp / "d1.gz"
        p_d32 = tp / "d32.gz"
        p_d1.write_bytes(_deflate_n_blocks(pat * 32, 1, 6))
        p_d32.write_bytes(_deflate_n_blocks(pat, 32, 6))
        ops_d1 = get_cost_ops_full("w5", "direct_1t", "stream", 1, 1048576, p_d1)["cost_ops"]
        ops_d32 = get_cost_ops_full("w5", "direct_1t", "stream", 1, 1048576, p_d32)["cost_ops"]
        n_d1 = run_cg_dual([str(REF_W5), "cg", "none", "w5_direct_1t", str(p_d1), "1048576", "1"])
        n_d32 = run_cg_dual([str(REF_W5), "cg", "none", "w5_direct_1t", str(p_d32), "1048576", "1"])
        c_d1 = subtract_cg_dual(run_cg_dual([str(REF_W5), "cg", "stream", "w5_direct_1t", str(p_d1), "1048576", "1"]), n_d1)
        c_d32 = subtract_cg_dual(run_cg_dual([str(REF_W5), "cg", "stream", "w5_direct_1t", str(p_d32), "1048576", "1"]), n_d32)
        dd_blk = max(1, ops_d32["blocks_dynamic"] - ops_d1["blocks_dynamic"])
        dyn_blk_per = {m: round(max(0.0, (c_d32[m] - c_d1[m]) / dd_blk), 4) for m in METRICS}

        # 4. Fixed block header delta (65 vs 1)
        p_f1 = tp / "f1.gz"
        p_f65 = tp / "f65.gz"
        p_f1.write_bytes(_fixed_chain_gz(1))
        p_f65.write_bytes(_fixed_chain_gz(65))
        n_f1 = run_cg_dual([str(REF_W5), "cg", "none", "w5_direct_1t", str(p_f1), "1048576", "1"])
        n_f65 = run_cg_dual([str(REF_W5), "cg", "none", "w5_direct_1t", str(p_f65), "1048576", "1"])
        c_f1 = subtract_cg_dual(run_cg_dual([str(REF_W5), "cg", "stream", "w5_direct_1t", str(p_f1), "1048576", "1"]), n_f1)
        c_f65 = subtract_cg_dual(run_cg_dual([str(REF_W5), "cg", "stream", "w5_direct_1t", str(p_f65), "1048576", "1"]), n_f65)
        fix_blk_per = {m: round(max(0.0, (c_f65[m] - c_f1[m]) / 64.0), 4) for m in METRICS}

        # 5. Stored-block finder scan slopes: W3 LUT, W5 repaired, W6 SWAR b0
        p_st3 = tp / "st_3m.gz"
        p_st3.write_bytes(_stored_gz(103, 3 * 1024 * 1024))
        n_w3 = run_cg_dual([str(REF_W3), "cg", "none", "m3a_lin_composed", str(p_st3), "1048576", "1"])
        n_w5 = run_cg_dual([str(REF_W5), "cg", "none", "w5_direct_1t", str(p_st3), "1048576", "1"])
        n_w6 = run_cg_dual([str(REF_W6), "cg", "none", "w5_direct_1t", str(p_st3), "1048576", "1"])

        w3_4m = subtract_cg_dual(run_cg_dual([str(REF_W3), "cg", "stream", "m3a_lin_composed", str(p_st3), "4194304", "4"]), n_w3)
        w3_1m = subtract_cg_dual(run_cg_dual([str(REF_W3), "cg", "stream", "m3a_lin_composed", str(p_st3), "1048576", "4"]), n_w3)
        ops_w3 = get_cost_ops_full("w3", "m3a_lin_composed", "stream", 4, 1048576, p_st3)["cost_ops"]
        sc_w3 = max(1, ops_w3["finder_scan_bytes"])
        finder_w3 = {m: round(max(0.0, (w3_1m[m] - w3_4m[m]) / sc_w3), 6) for m in METRICS}

        w5_4m = subtract_cg_dual(run_cg_dual([str(REF_W5), "cg", "stream", "w5_highthread", str(p_st3), "4194304", "4"]), n_w5)
        w5_1m = subtract_cg_dual(run_cg_dual([str(REF_W5), "cg", "stream", "w5_highthread", str(p_st3), "1048576", "4"]), n_w5)
        ops_w5 = get_cost_ops_full("w5", "highthread", "stream", 4, 1048576, p_st3)["cost_ops"]
        sc_w5 = max(1, ops_w5["finder_scan_bytes"])
        finder_repaired = {m: round(max(0.0, (w5_1m[m] - w5_4m[m]) / sc_w5), 6) for m in METRICS}

        w6_4m = subtract_cg_dual(run_cg_dual([str(REF_W6), "cg", "stream", "w6_stream_ht", str(p_st3), "4194304", "4"]), n_w6)
        w6_1m = subtract_cg_dual(run_cg_dual([str(REF_W6), "cg", "stream", "w6_stream_ht", str(p_st3), "1048576", "4"]), n_w6)
        ops_w6 = get_cost_ops_full("w6", "w6_stream_ht", "stream", 4, 1048576, p_st3)["cost_ops"]
        sc_w6 = max(1, ops_w6["finder_scan_bytes"])
        finder_w6_swar = {m: round(max(0.0, (w6_1m[m] - w6_4m[m]) / sc_w6), 6) for m in METRICS}

    res = {
        "tiny_1b_startup_cg": startup,
        "stored_plus_crc_per_b": stored_crc_per_b,
        "dyn_block_per": dyn_blk_per,
        "fixed_block_per": fix_blk_per,
        "finder_w3_per_b": finder_w3,
        "finder_repaired_per_b": finder_repaired,
        "finder_w6_swar_b0_per_b": finder_w6_swar,
        # Back-compat top-level Ir aliases
        "ir_per_stored_plus_crc_byte": stored_crc_per_b["Ir"],
        "ir_per_dyn_block": dyn_blk_per["Ir"],
        "ir_per_fixed_block": fix_blk_per["Ir"],
        "ir_per_finder_scan_byte_w3": finder_w3["Ir"],
        "ir_per_finder_scan_byte_repaired": finder_repaired["Ir"],
        "ir_per_finder_scan_byte_w6_swar_b0": finder_w6_swar["Ir"],
    }
    print(
        f"  stored+crc={stored_crc_per_b['Ir']:.3f} Ir/B | dyn_blk={dyn_blk_per['Ir']:.0f} | "
        f"fix_blk={fix_blk_per['Ir']:.0f} | finder_w3={finder_w3['Ir']:.2f} | "
        f"finder_rep={finder_repaired['Ir']:.2f} | finder_w6_swar={finder_w6_swar['Ir']:.2f}"
    )
    return res


def _finder_vec(mp: dict, finder_kind: str) -> dict[str, float]:
    if finder_kind == "w6_swar_b0":
        return mp["finder_w6_swar_b0_per_b"]
    if finder_kind == "w5_repaired":
        return mp["finder_repaired_per_b"]
    if finder_kind in ("w3_lut", "master_scan"):
        return mp["finder_w3_per_b"]
    return {m: 0.0 for m in METRICS}


def predict_vec(cost_ops: dict, arm_family: str, prices: dict, threads: int = 1, finder_kind: str = "none") -> dict[str, float]:
    """Additive prediction across all 4 independent vectors (Ir, Bcm, L2m_256K, DLm_20M)."""
    fam = prices["arm_prices"][arm_family]
    mp = prices["measured_primitives"]
    fv = _finder_vec(mp, finder_kind)
    lit = cost_ops["lit_syms"]
    mat = cost_ops["match_syms"]
    mbytes = cost_ops["match_bytes"]
    sb = cost_ops["stored_bytes"]
    bdyn = cost_ops["blocks_dynamic"]
    bfix = cost_ops["blocks_fixed"]
    rw = cost_ops["ring_rewinds"]
    tcmd = cost_ops["token_cmds"]
    fscan = cost_ops["finder_scan_bytes"]
    chunks = max(1, cost_ops["chunks"])
    spw = 0.0 if (threads <= 1 or chunks <= 1) else float(threads - 1)
    ec = float(max(0, chunks - 1))

    out = {}
    for m in METRICS:
        fm = fam[m]
        out[m] = float(
            fm["call_base"]
            + spw * fm["per_spawned_worker"]
            + ec * fm["per_extra_chunk"]
            + lit * fm["per_lit"]
            + mat * fm["per_match"]
            + mbytes * fm["per_match_byte"]
            + tcmd * fm["per_token_cmd"]
            + rw * fm["per_ring_rewind"]
            + sb * mp["stored_plus_crc_per_b"][m]
            + bdyn * mp["dyn_block_per"][m]
            + bfix * mp["fixed_block_per"][m]
            + fscan * fv[m]
        )
    return out


def extract_ipc_base_skylake(core_json: dict) -> dict[str, dict]:
    """Non-mispredicted `insns_per_iter / mca_cycles` from `core.json` (avoids branch double-count)."""
    out = {}
    for impl_k, info in core_json.items():
        tsv = info["models"].get("skylake", {}).get("tsv", "")
        lines = [l for l in tsv.splitlines() if l.strip()]
        if len(lines) < 2:
            continue
        hdr = lines[0].split("\t")
        rows = []
        for l in lines[1:]:
            ps = l.split("\t")
            if len(ps) < 12:
                continue
            r = {hdr[i]: ps[i] for i in range(min(len(hdr), len(ps)))}
            try:
                r["ip"] = float(r.get("insns_per_iter", "0"))
                r["mc"] = float(r.get("mca_cycles", "0"))
            except ValueError:
                continue
            if r["mc"] > 0:
                rows.append(r)
        out[impl_k] = {}
        for tag, pred in [
            ("primary", lambda fn: True),
            ("fast_u8", lambda fn: "run::<u8>" in fn),
            ("w3_tokens", lambda fn: "replay_u8_fast_bce_direct_crc_stripe" in fn or "m3a::tokens" in fn),
            ("w5_direct", lambda fn: "DirectDecoder" in fn),
            ("w5_tokens", lambda fn: "TokenDecoder" in fn and "body_tokens" in fn),
        ]:
            sub = [r for r in rows if pred(r.get("function", ""))]
            if sub:
                best = max(sub, key=lambda x: x["ip"])
                out[impl_k][tag] = {
                    "function": best["function"],
                    "insns_per_iter": best["ip"],
                    "mca_cycles": best["mc"],
                    "ipc_base": round(best["ip"] / best["mc"], 4),
                }
    return out


def family_ipc_base(fam: str, core_loops: dict) -> tuple[float, str]:
    """Map each of the 16 arm families to its non-mispredicted Skylake base IPC."""
    if fam == "master_fast_u8" and "fast_u8" in core_loops.get("master", {}):
        d = core_loops["master"]["fast_u8"]
        return d["ipc_base"], f"master/{d['function']}"
    if fam in ("w3_m0_master", "w3_m0_branchless_composed"):
        d = core_loops.get("master", {}).get("primary") or core_loops["w3"]["primary"]
        return d["ipc_base"], f"master_par_loop/{d['function']}"
    if fam in ("w3_m3a_lin_composed", "w3_m3a_lin_base", "w3_m1_lin_composed", "w6_fresh_w3_swar"):
        d = core_loops.get("w3", {}).get("w3_tokens") or core_loops["w3"]["primary"]
        return d["ipc_base"], f"w3_inherited/{d['function']}"
    if fam in ("w5_direct_1t", "w3_fast_bce_direct"):
        d = core_loops.get("w5", {}).get("w5_direct") or core_loops["w5"]["primary"]
        return d["ipc_base"], f"w5_direct/{d['function']}"
    if fam in ("w5_highthread", "w5_highthread_barrier", "w5_highthread_fresh", "w5_split_direct_2t", "w5_split_direct_2t_barrier", "w5_decoupled_spsc_2t", "w6_stream_ht"):
        d = core_loops.get("w5", {}).get("w5_tokens") or core_loops["w5"]["primary"]
        return d["ipc_base"], f"w5_tokens_inherited/{d['function']}"
    d = core_loops["w3"]["primary"]
    return d["ipc_base"], f"fallback/{d['function']}"


def collect_calibration_rows_v3(split_v1: dict, split_v2: dict, split_v3: dict, mp: dict) -> list[dict]:
    cal_corpora = [n for n, m in split_v1["corpora"].items() if m["split"] == "calibration"]
    gz_shas = {n: sha256_file(CORP / split_v1["corpora"][n]["filename"]) for n in cal_corpora}
    raw_shas = {n: split_v1["corpora"][n]["raw_sha256"] for n in cal_corpora if split_v1["corpora"][n].get("raw_sha256")}
    assert_calibration_only_v3(cal_corpora, split_v1, split_v2, split_v3, gz_shas, raw_shas)

    print(f"=== Collecting v3 Dual-Geometry Calibration Rows ({len(cal_corpora)} cal corpora, 16 arm families) ===")
    none_cache: dict[tuple[str, str], dict[str, int]] = {}
    none_jobs = []
    for cname in cal_corpora:
        path = CORP / split_v1["corpora"][cname]["filename"]
        none_jobs.append((cname, "w3", [str(REF_W3), "cg", "none", "m3a_lin_composed", str(path), "1048576", "1"]))
        none_jobs.append((cname, "w5", [str(REF_W5), "cg", "none", "w5_direct_1t", str(path), "1048576", "1"]))
        none_jobs.append((cname, "w6", [str(REF_W6), "cg", "none", "w5_direct_1t", str(path), "1048576", "1"]))
    with concurrent.futures.ThreadPoolExecutor(max_workers=4) as ex:
        futs = {ex.submit(run_cg_dual, cmd): (cn, bk) for cn, bk, cmd in none_jobs}
        for fut, key in futs.items():
            none_cache[key] = fut.result()

    # 16 dedicated arm families (12 v2 + 4 new)
    specs = [
        ("w5_direct_1t", REF_W5, "w5", "w5_direct_1t", "w5", "direct_1t", "stream", 1),
        ("w3_fast_bce_direct", REF_W5, "w5", "w3_fast_bce_direct", "w3", "w3_fast_bce_direct", "stream", 1),
        ("master_fast_u8", REF_MASTER_SAFE, "master", None, "master", "fast_u8", "stream", 1),
        ("w5_split_direct_2t", REF_W5, "w5", "w5_split_direct_2t", "w5", "split_direct_2t", "stream", 2),
        ("w5_split_direct_2t_barrier", REF_W5, "w5", "w5_split_direct_2t_barrier", "w5", "split_direct_2t_barrier", "stream", 2),
        ("w5_decoupled_spsc_2t", REF_W5, "w5", "w5_decoupled_spsc_2t", "w5", "decoupled_spsc_2t", "stream", 2),
        ("w5_highthread", REF_W5, "w5", "w5_highthread", "w5", "highthread", "stream", 4),
        ("w5_highthread_barrier", REF_W5, "w5", "w5_highthread_barrier", "w5", "highthread_barrier", "stream", 4),
        ("w5_highthread_fresh", REF_W5, "w5", "w5_highthread", "w5", "highthread", "fresh", 4),
        ("w3_m3a_lin_composed", REF_W3, "w3", "m3a_lin_composed", "w3", "m3a_lin_composed", "stream", 4),
        ("w3_m3a_lin_base", REF_W3, "w3", "m3a_lin_base", "w3", "m3a_lin_base", "stream", 4),
        ("w3_m1_lin_composed", REF_W3, "w3", "m1_lin_composed", "w3", "m1_lin_composed", "stream", 4),
        ("w3_m0_master", REF_W3, "w3", "m0_master", "master", "par_m0", "stream", 4),
        ("w3_m0_branchless_composed", REF_W3, "w3", "m0_branchless_composed", "w3", "m0_branchless_composed", "stream", 4),
        ("w6_stream_ht", REF_W6, "w6", "w6_stream_ht", "w6", "w6_stream_ht", "stream", 4),
        ("w6_fresh_w3_swar", REF_W6, "w6", "w6_fresh_w3_swar", "w6", "w6_fresh_w3_swar", "fresh", 4),
    ]

    jobs = []
    for cname in cal_corpora:
        path = CORP / split_v1["corpora"][cname]["filename"]
        for cb in (131072, 1048576):
            for fam, binary, bk, bin_arm, d_impl, d_arm, mode, t in specs:
                if t == 1 and cb == 131072:
                    continue
                jobs.append((cname, path, cb, fam, binary, bk, bin_arm, d_impl, d_arm, mode, t))

    def run_one(job):
        cname, path, cb, fam, binary, bk, bin_arm, d_impl, d_arm, mode, t = job
        if bin_arm is None:
            cg_raw = run_cg_dual([str(binary), "zcat", str(path), "1", "1024"])
            cg_net = subtract_cg_dual(cg_raw, mp["tiny_1b_startup_cg"]["master"])
        else:
            cg_raw = run_cg_dual([str(binary), "cg", mode, bin_arm, str(path), str(cb), str(t)])
            cg_net = subtract_cg_dual(cg_raw, none_cache[(cname, bk)])
        meta = get_cost_ops_full(d_impl, d_arm, mode, t, cb, path)
        return {
            "corpus": cname,
            "bin_key": bk,
            "arm_family": fam,
            "mode": mode,
            "threads": t,
            "chunk_bytes": cb,
            "finder_kind": meta["finder_kind"],
            "cg_raw": cg_raw,
            "cg_net": cg_net,
            "cost_ops": meta["cost_ops"],
        }

    print(f"  Submitting {len(jobs)} dual-geometry Cachegrind calibration jobs (max_workers=4)...")
    with concurrent.futures.ThreadPoolExecutor(max_workers=4) as ex:
        rows = list(ex.map(run_one, jobs))
    print(f"  Completed {len(rows)} calibration rows.")
    return rows


def fit_v3(split_v1: dict, split_v2: dict, split_v3: dict, cal_rows: list[dict], mp: dict, core_json: dict) -> dict:
    cal_names = sorted({r["corpus"] for r in cal_rows})
    gz_shas = {n: split_v1["corpora"][n]["gz_sha256"] for n in cal_names}
    raw_shas = {n: split_v1["corpora"][n]["raw_sha256"] for n in cal_names if split_v1["corpora"][n].get("raw_sha256")}
    assert_calibration_only_v3(cal_names, split_v1, split_v2, split_v3, gz_shas, raw_shas)

    core_loops = extract_ipc_base_skylake(core_json)
    by_fam: dict[str, list[dict]] = {}
    for r in cal_rows:
        by_fam.setdefault(r["arm_family"], []).append(r)

    arm_prices: dict[str, dict] = {}
    cal_residuals: dict[str, dict] = {}
    for fam, rows in sorted(by_fam.items()):
        bk = rows[0]["bin_key"]
        startup_vec = mp["tiny_1b_startup_cg"][bk]
        ipc_base, ipc_src = family_ipc_base(fam, core_loops)
        fam_entry = {
            "bin_key": bk,
            "ipc_base_skylake": ipc_base,
            "ipc_base_source": ipc_src,
            "n_cal_rows": len(rows),
        }
        for m in METRICS:
            anchor_base = float(startup_vec[m]) if m == "Ir" else 0.0
            pts = []
            for r in rows:
                o = r["cost_ops"]
                fv = _finder_vec(mp, r.get("finder_kind", "none"))
                known = (
                    anchor_base
                    + o["stored_bytes"] * mp["stored_plus_crc_per_b"][m]
                    + o["blocks_dynamic"] * mp["dyn_block_per"][m]
                    + o["blocks_fixed"] * mp["fixed_block_per"][m]
                    + o["finder_scan_bytes"] * fv[m]
                )
                obs = max(1.0, float(r["cg_net"][m]))
                resid = max(0.0, obs - known)
                scale = 1.0 / obs
                chunks = max(1, o["chunks"])
                t = r["threads"]
                spw = 0.0 if (t <= 1 or chunks <= 1) else float(t - 1)
                ec = float(max(0, chunks - 1))
                # Feature vector [lit, match, match_bytes, token_cmds, ring_rewinds, spawned_workers, extra_chunks]
                xs = [
                    o["lit_syms"] * scale,
                    o["match_syms"] * scale,
                    o["match_bytes"] * scale,
                    o["token_cmds"] * scale,
                    o["ring_rewinds"] * scale,
                    spw * scale,
                    ec * scale,
                ]
                if m != "Ir":
                    xs.append(1.0 * scale)
                pts.append((xs, resid * scale))
            w = nnls_coord(pts, ridge=1e-6, iters=1200)
            fam_entry[m] = {
                "per_lit": round(w[0], 6),
                "per_match": round(w[1], 6),
                "per_match_byte": round(w[2], 6),
                "per_token_cmd": round(w[3], 6),
                "per_ring_rewind": round(w[4], 4),
                "per_spawned_worker": round(w[5], 4),
                "per_extra_chunk": round(w[6], 4),
                "call_base": round(anchor_base if m == "Ir" else w[7], 4),
                "call_base_anchored_to_tiny_probe": (m == "Ir"),
            }
        arm_prices[fam] = fam_entry

        tmp = {"measured_primitives": mp, "arm_prices": arm_prices}
        mapes = {m: [] for m in METRICS}
        for r in rows:
            pred = predict_vec(r["cost_ops"], fam, tmp, r["threads"], r.get("finder_kind", "none"))
            for m in METRICS:
                obs = max(1.0, float(r["cg_net"][m]))
                mapes[m].append(abs(pred[m] - obs) / obs * 100.0)
        cal_residuals[fam] = {m: round(sum(mapes[m]) / max(1, len(mapes[m])), 2) for m in METRICS}

    v1_excl = sorted(n for n, m in split_v1["corpora"].items() if m["split"] != "calibration")
    v2_excl = sorted(split_v2["corpora"].keys())
    v3_excl = sorted(split_v3["corpora"].keys())

    return {
        "schema": "upigz-frozen-primitive-prices-v3",
        "w3_commit": "ce34024c93dd55e741837eebf7268f596785c3df",
        "w5_commit": "cc8d264347bedfdbda8453a08cd823c16d9fecdf",
        "w6_commit": "08209bd1478342d597150a85cb1ff57b4b100088",
        "calibration_only": True,
        "validation_v1_touched": False,
        "validation_v2_touched": False,
        "validation_v3_touched": False,
        "refit_on_832366c2": False,
        "refit_on_269128ff": False,
        "triple_leakage_guard": ["name", "gz_sha256", "raw_sha256"],
        "cachegrind_geometries": {"L2": LL_256K, "L3": LL_20M},
        "calibration_corpora": cal_names,
        "validation_v1_corpora_excluded": v1_excl,
        "validation_v2_corpora_excluded": v2_excl,
        "validation_v3_corpora_excluded": v3_excl,
        "measured_primitives": mp,
        "core_loops_skylake": core_loops,
        "arm_prices": arm_prices,
        "calibration_in_sample_mape_pct": cal_residuals,
        "calibration_measurements": cal_rows,
    }


def main() -> int:
    split_v1 = json.loads((ROOT / "corpus_split.json").read_text())
    split_v2 = json.loads((ROOT / "corpus_split_v2.json").read_text())
    split_v3 = json.loads((ROOT / "corpus_split_v3.json").read_text())
    core_json = json.loads((EV / "projections" / "core.json").read_text())

    mp = measure_micro_probes_v3()
    cal_rows = collect_calibration_rows_v3(split_v1, split_v2, split_v3, mp)
    frozen = fit_v3(split_v1, split_v2, split_v3, cal_rows, mp, core_json)
    OUT_JSON.write_text(json.dumps(frozen, indent=2) + "\n")
    print(f"FROZEN PRIMITIVE PRICES v3 WRITTEN -> {OUT_JSON}")
    for fam, p in frozen["arm_prices"].items():
        cm = frozen["calibration_in_sample_mape_pct"][fam]
        print(
            f"  {fam:26s}: ipc_base={p['ipc_base_skylake']:.3f} | "
            f"MAPE Ir={cm['Ir']:5.1f}% Bcm={cm['Bcm']:5.1f}% L2m={cm['L2m_256K']:5.1f}% DLm={cm['DLm_20M']:5.1f}%"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
