#!/usr/bin/env python3
"""Calibration-only measured micro-probe primitive-price model (v2) for upigz CFAR.

ZERO HARDCODED PRIMITIVE PRICES:
  - Measures shared primitives directly via isolated Cachegrind micro-probes on
    synthetic calibration streams (stored+CRC slope, dynamic block header delta,
    fixed block header delta, W3 lut_finder vs W5 repaired_finder stored-scan slope,
    and master startup baseline).
  - Fits per-arm symbol, token, ring-rewind, replay, and structural setup/spawn
    coefficients via pure-Python nonnegative coordinate descent strictly on
    `corpus_split.json` rows with `split == "calibration"`.

STRICT DOUBLE ZERO-LEAKAGE GUARD:
  - Loads BOTH `corpus_split.json` (v1) AND `corpus_split_v2.json` (v2).
  - Rejects any corpus whose name OR `gz_sha256` matches ANY `validation` (v1) or
    `validation_v2` (v2) entry.
  - Writes `evidence/frozen_primitive_prices_v2.json` with:
      `calibration_only: true`, `validation_v1_touched: false`, `validation_v2_touched: false`.
"""
from __future__ import annotations

import gzip
import hashlib
import json
import random
import re
import subprocess
import tempfile
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parent
EV = ROOT / "evidence"
EV.mkdir(parents=True, exist_ok=True)
CORP = Path("/home/antigravity/upigz-perf-corpora")
DISTILLATE = ROOT / "distillate" / "target" / "release" / "upigz_distillate"
OUT_JSON = EV / "frozen_primitive_prices_v2.json"

REF_MASTER_SAFE = Path("/home/antigravity/wt/ref-master/target-safe/release/upigz")
REF_MASTER_UNCHECKED = Path("/home/antigravity/wt/ref-master/target-unchecked/release/upigz")
REF_W3 = Path("/home/antigravity/wt/ref-w3/target/release/upigz_integration_candidate")
REF_W5 = Path("/home/antigravity/wt/ref-w5-cc8d/target/release/upigz_w5_candidate")

W5_BYPASS_B2_BYTES = 1024 * 1024


def sha256_file(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def parse_cg_summary(txt: str) -> dict:
    for line in txt.splitlines():
        if line.startswith("summary:"):
            nums = [int(x.replace(",", "")) for x in line.split()[1:]]
            keys = ["Ir", "I1mr", "ILmr", "Dr", "D1mr", "DLmr", "Dw", "D1mw", "DLmw", "Bc", "Bcm", "Bi", "Bim"]
            return {keys[i]: nums[i] for i in range(min(len(keys), len(nums)))}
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
    with tempfile.TemporaryDirectory() as td:
        cg_out = Path(td) / "cg.out"
        full = [
            "valgrind", "--tool=cachegrind",
            "--I1=32768,8,64", "--D1=32768,8,64", "--LL=20971520,20,64",
            "--cache-sim=yes", "--branch-sim=yes",
            f"--cachegrind-out-file={cg_out}",
        ] + cmd
        p = subprocess.run(full, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True, check=True)
        with cg_out.open() as f:
            for line in f:
                if line.startswith("summary:"):
                    return parse_cg_summary(line)
        return parse_cg_summary(p.stderr)


def get_cost_ops_full(impl_k: str, arm: str, mode: str, t: int, cb: int, path: Path) -> dict:
    with tempfile.TemporaryDirectory() as td:
        dag_p = Path(td) / "x.dag"
        out = subprocess.check_output([
            str(DISTILLATE), "record", "--impl", impl_k, "--arm", arm, "--mode", mode,
            "--threads", str(t), "--chunk-bytes", str(cb),
            "--input", str(path), "--dag-out", str(dag_p),
        ], text=True)
        return json.loads(out)


def get_cost_ops(impl_k: str, arm: str, mode: str, t: int, cb: int, path: Path) -> dict:
    return get_cost_ops_full(impl_k, arm, mode, t, cb, path)["cost_ops"]


def subtract_cg(obs: dict, base: dict) -> dict:
    out = {}
    for k in ("Ir", "D1mr", "D1mw", "DLmr", "DLmw", "Bcm"):
        out[k] = max(0, int(obs.get(k, 0)) - int(base.get(k, 0)))
    return out


def assert_calibration_only(
    corpora_names: list[str],
    split_v1: dict,
    split_v2: dict | None = None,
    corpora_sha256: dict[str, str] | None = None,
) -> None:
    """Hard double leakage guard against BOTH v1 validation and v2 validation_v2."""
    v1_bad = {n for n, m in split_v1["corpora"].items() if m["split"] != "calibration"}
    v2_names = set(split_v2["corpora"].keys()) if split_v2 else set()
    v1_val_shas = {m["gz_sha256"] for m in split_v1["corpora"].values() if m["split"] != "calibration"}
    v2_shas = {m["gz_sha256"] for m in split_v2["corpora"].values()} if split_v2 else set()

    for name in corpora_names:
        if name in v2_names:
            raise ValueError(f"VALIDATION_V2 LEAKAGE GUARD: corpus '{name}' is in corpus_split_v2.json")
        if name in v1_bad:
            raise ValueError(f"VALIDATION LEAKAGE GUARD: corpus '{name}' has split != 'calibration' in v1")
        if name not in split_v1["corpora"]:
            raise ValueError(f"VALIDATION LEAKAGE GUARD: unknown corpus '{name}'")
        if corpora_sha256 and name in corpora_sha256:
            sh = corpora_sha256[name]
            if sh in v2_shas:
                raise ValueError(f"VALIDATION_V2 SHA256 LEAKAGE GUARD: '{name}' matches a validation_v2 hash")
            if sh in v1_val_shas:
                raise ValueError(f"VALIDATION SHA256 LEAKAGE GUARD: '{name}' matches a v1 validation hash")


def resolve_w5_candidate_family(threads: int, gz_bytes: int, chunk_bytes: int, mode: str) -> str:
    """Exact `cc8d2643` dispatch rule mapping `w5_candidate` to its resolved arm family."""
    t = max(1, threads)
    cb = max(65536, chunk_bytes)
    if t == 1:
        return "w5_direct_1t"
    if t == 2:
        return "w5_direct_1t" if gz_bytes < W5_BYPASS_B2_BYTES else "w5_split_direct_2t"
    if gz_bytes < cb * 2:
        return "w5_direct_1t"
    if mode == "fresh":
        return "w3_m3a_lin_composed"  # Retained W3 m3a_lin_composed (guarded by repaired_gzip)
    return "w5_highthread"


def nnls_coord(rows: list[tuple[list[float], float]], ridge: float = 1e-6, iters: int = 1000) -> list[float]:
    """Pure-Python column-normalized nonnegative least squares via coordinate descent."""
    if not rows:
        return []
    d = len(rows[0][0])
    scales = []
    for j in range(d):
        mx = max(abs(xs[j]) for xs, _ in rows)
        scales.append(mx if mx > 1e-18 else 1.0)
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


def _deflate_n_blocks(raw_chunk: bytes, n_blocks: int, level: int) -> tuple[bytes, bytes]:
    """Create a valid single-member gzip with `n_blocks` separate DEFLATE blocks using Z_FULL_FLUSH."""
    co = zlib.compressobj(level, zlib.DEFLATED, -15)
    parts = []
    full_raw = bytearray()
    for i in range(n_blocks):
        parts.append(co.compress(raw_chunk))
        full_raw.extend(raw_chunk)
        if i + 1 < n_blocks:
            parts.append(co.flush(zlib.Z_FULL_FLUSH))
    parts.append(co.flush())
    raw_b = bytes(full_raw)
    return _wrap_gz_raw(b"".join(parts), raw_b), raw_b


def _stored_gz(seed: int, n_bytes: int) -> bytes:
    raw = random.Random(seed).randbytes(n_bytes)
    return gzip.compress(raw, compresslevel=0, mtime=0)


def measure_micro_probes() -> dict:
    """Measure shared primitive instruction prices directly under Cachegrind (zero hardcoded weights)."""
    print("=== Measuring Calibration-Only Synthetic Micro-Probes ===")
    with tempfile.TemporaryDirectory() as td:
        tp = Path(td)
        # 1. Tiny 1-byte gzip for master startup baseline subtraction
        p_1b = tp / "probe_1b.gz"
        p_1b.write_bytes(gzip.compress(b"x", compresslevel=6, mtime=0))
        cg_master_base = run_cachegrind([str(REF_MASTER_SAFE), "zcat", str(p_1b), "1", "1024"])

        # 2. Stored + CRC slope (256 KiB vs 1 MiB L0 stored, t=1) on w5_direct_1t and master
        p_st_256k = tp / "probe_st_256k.gz"
        p_st_1m = tp / "probe_st_1m.gz"
        p_st_256k.write_bytes(_stored_gz(101, 256 * 1024))
        p_st_1m.write_bytes(_stored_gz(102, 1024 * 1024))
        d_st_b = 768 * 1024
        none_w5_256 = run_cachegrind([str(REF_W5), "cg", "none", "w5_direct_1t", str(p_st_256k), "1048576", "1"])
        none_w5_1m = run_cachegrind([str(REF_W5), "cg", "none", "w5_direct_1t", str(p_st_1m), "1048576", "1"])
        cg_st_256 = subtract_cg(run_cachegrind([str(REF_W5), "cg", "stream", "w5_direct_1t", str(p_st_256k), "1048576", "1"]), none_w5_256)
        cg_st_1m = subtract_cg(run_cachegrind([str(REF_W5), "cg", "stream", "w5_direct_1t", str(p_st_1m), "1048576", "1"]), none_w5_1m)
        ir_stored_crc_b = max(0.0, (cg_st_1m["Ir"] - cg_st_256["Ir"]) / d_st_b)

        # 3. Dynamic block header build price: 32 blocks vs 1 block (identical 16 KiB payload per block? Use 32 * 4K vs 1 * 128K!)
        pat = b"microprobe_dynamic_header_pattern_0123456789abcdef\n" * 80  # ~4 KiB
        gz_d1, _ = _deflate_n_blocks(pat * 32, 1, 6)
        gz_d32, _ = _deflate_n_blocks(pat, 32, 6)
        p_d1 = tp / "probe_d1.gz"
        p_d32 = tp / "probe_d32.gz"
        p_d1.write_bytes(gz_d1)
        p_d32.write_bytes(gz_d32)
        ops_d1 = get_cost_ops("w5", "direct_1t", "stream", 1, 1048576, p_d1)
        ops_d32 = get_cost_ops("w5", "direct_1t", "stream", 1, 1048576, p_d32)
        none_d1 = run_cachegrind([str(REF_W5), "cg", "none", "w5_direct_1t", str(p_d1), "1048576", "1"])
        none_d32 = run_cachegrind([str(REF_W5), "cg", "none", "w5_direct_1t", str(p_d32), "1048576", "1"])
        cg_d1 = subtract_cg(run_cachegrind([str(REF_W5), "cg", "stream", "w5_direct_1t", str(p_d1), "1048576", "1"]), none_d1)
        cg_d32 = subtract_cg(run_cachegrind([str(REF_W5), "cg", "stream", "w5_direct_1t", str(p_d32), "1048576", "1"]), none_d32)
        dd_blk = max(1, ops_d32["blocks_dynamic"] - ops_d1["blocks_dynamic"])
        ir_dyn_block = max(0.0, (cg_d32["Ir"] - cg_d1["Ir"]) / dd_blk)

        # 4. Fixed block header price: level 1 vs empty fixed blocks? Construct 64 concatenated tiny stored-free fixed blocks
        # via deflate static Huffman: use 1B payloads with Z_SYNC_FLUSH? zlib may emit dyn; emit RFC 1951 empty fixed block bytes `0x02 0x00` repeated!
        def fixed_chain_gz(n_empty: int) -> bytes:
            # BFINAL=0,BTYPE=1,EOB(0)=7b zero -> 10 bits per empty block; pad with final empty fixed block (BFINAL=1)
            bits = 0
            nb = 0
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
                push(0b010, 3)  # BFINAL=0, BTYPE=01 (fixed)
                push(0, 7)      # sym 256 (EOB) = 0000000
            push(0b011, 3)      # BFINAL=1, BTYPE=01
            push(0, 7)
            if nb > 0:
                out.append(bits & 0xff)
            return _wrap_gz_raw(bytes(out), b"")

        p_f1 = tp / "probe_f1.gz"
        p_f65 = tp / "probe_f65.gz"
        p_f1.write_bytes(fixed_chain_gz(1))
        p_f65.write_bytes(fixed_chain_gz(65))
        none_f1 = run_cachegrind([str(REF_W5), "cg", "none", "w5_direct_1t", str(p_f1), "1048576", "1"])
        none_f65 = run_cachegrind([str(REF_W5), "cg", "none", "w5_direct_1t", str(p_f65), "1048576", "1"])
        cg_f1 = subtract_cg(run_cachegrind([str(REF_W5), "cg", "stream", "w5_direct_1t", str(p_f1), "1048576", "1"]), none_f1)
        cg_f65 = subtract_cg(run_cachegrind([str(REF_W5), "cg", "stream", "w5_direct_1t", str(p_f65), "1048576", "1"]), none_f65)
        # Note: cc8d2643:lowthread/direct_1t.rs:270-280 genuinely rebuilds the full inline fixed Huffman
        # tables on every btype == 1 block, so empty fixed blocks carry real ~19K Ir build cost.
        ir_fixed_block = max(0.0, (cg_f65["Ir"] - cg_f1["Ir"]) / 64.0)

        # 5. Stored-block finder scan price: same-arm, same-thread (t=4) chunk-size differential
        # (`cb=1M` triggers finder scan; `cb=4M` > 3 MiB yields 1 chunk with `finder_scan_bytes == 0`).
        p_st3 = tp / "probe_st_3m.gz"
        p_st3.write_bytes(_stored_gz(103, 3 * 1024 * 1024))
        none_w3_s3 = run_cachegrind([str(REF_W3), "cg", "none", "m3a_lin_composed", str(p_st3), "1048576", "1"])
        none_w5_s3 = run_cachegrind([str(REF_W5), "cg", "none", "w5_direct_1t", str(p_st3), "1048576", "1"])
        cg_w3_cb4m = subtract_cg(run_cachegrind([str(REF_W3), "cg", "stream", "m3a_lin_composed", str(p_st3), "4194304", "4"]), none_w3_s3)
        cg_w3_cb1m = subtract_cg(run_cachegrind([str(REF_W3), "cg", "stream", "m3a_lin_composed", str(p_st3), "1048576", "4"]), none_w3_s3)
        ops_w3_1m = get_cost_ops("w3", "m3a_lin_composed", "stream", 4, 1048576, p_st3)
        ir_finder_w3 = max(0.0, (cg_w3_cb1m["Ir"] - cg_w3_cb4m["Ir"]) / max(1, ops_w3_1m["finder_scan_bytes"]))

        cg_w5_cb4m = subtract_cg(run_cachegrind([str(REF_W5), "cg", "stream", "w5_highthread", str(p_st3), "4194304", "4"]), none_w5_s3)
        cg_w5_cb1m = subtract_cg(run_cachegrind([str(REF_W5), "cg", "stream", "w5_highthread", str(p_st3), "1048576", "4"]), none_w5_s3)
        ops_w5_1m = get_cost_ops("w5", "highthread", "stream", 4, 1048576, p_st3)
        ir_finder_w5 = max(0.0, (cg_w5_cb1m["Ir"] - cg_w5_cb4m["Ir"]) / max(1, ops_w5_1m["finder_scan_bytes"]))

        assert ir_finder_w3 > 20.0, f"W3 finder probe collapsed: {ir_finder_w3:.4f} Ir/B (cb1m={cg_w3_cb1m['Ir']}, cb4m={cg_w3_cb4m['Ir']}, scan={ops_w3_1m['finder_scan_bytes']})"
        assert ir_finder_w5 > 20.0, f"W5 repaired finder probe collapsed: {ir_finder_w5:.4f} Ir/B (cb1m={cg_w5_cb1m['Ir']}, cb4m={cg_w5_cb4m['Ir']}, scan={ops_w5_1m['finder_scan_bytes']})"

    res = {
        "master_startup_baseline_cg": cg_master_base,
        "ir_per_stored_plus_crc_byte": round(ir_stored_crc_b, 4),
        "ir_per_dyn_block": round(ir_dyn_block, 1),
        "ir_per_fixed_block": round(ir_fixed_block, 1),
        "ir_per_finder_scan_byte_w3": round(ir_finder_w3, 4),
        "ir_per_finder_scan_byte_repaired": round(ir_finder_w5, 4),
        "raw_probes": {
            "st_256k_ir": cg_st_256["Ir"],
            "st_1m_ir": cg_st_1m["Ir"],
            "d1_ir": cg_d1["Ir"],
            "d32_ir": cg_d32["Ir"],
            "d_blocks_delta": dd_blk,
            "f1_ir": cg_f1["Ir"],
            "f65_ir": cg_f65["Ir"],
            "w3_st3_cb4m_ir": cg_w3_cb4m["Ir"],
            "w3_st3_cb1m_ir": cg_w3_cb1m["Ir"],
            "w3_st3_finder_scan_bytes": ops_w3_1m["finder_scan_bytes"],
            "w5_st3_cb4m_ir": cg_w5_cb4m["Ir"],
            "w5_st3_cb1m_ir": cg_w5_cb1m["Ir"],
            "w5_st3_finder_scan_bytes": ops_w5_1m["finder_scan_bytes"],
        },
    }
    print(f"  stored+crc={res['ir_per_stored_plus_crc_byte']:.3f} Ir/B | dyn_blk={res['ir_per_dyn_block']:.0f} Ir | fix_blk={res['ir_per_fixed_block']:.0f} Ir | finder_w3={res['ir_per_finder_scan_byte_w3']:.2f} Ir/B | finder_repaired={res['ir_per_finder_scan_byte_repaired']:.2f} Ir/B")
    return res


def predict_ir(cost_ops: dict, arm_family: str, prices: dict, threads: int = 1, finder_kind: str = "none") -> float:
    """Pure additive measured-primitive-price prediction of dynamic instruction count (`Ir`)."""
    fam = prices["arm_prices"][arm_family]
    mp = prices["measured_primitives"]
    lit = cost_ops["lit_syms"]
    mat = cost_ops["match_syms"]
    mbytes = cost_ops["match_bytes"]
    sb = cost_ops["stored_bytes"]
    bdyn = cost_ops["blocks_dynamic"]
    bfix = cost_ops["blocks_fixed"]
    rw = cost_ops["ring_rewinds"]
    tcmd = cost_ops["token_cmds"]
    tlit = cost_ops["token_lit_bytes"]
    crcb = cost_ops["crc_bytes"]
    fscan = cost_ops["finder_scan_bytes"]
    chunks = max(1, cost_ops["chunks"])
    members = max(1, cost_ops["members"])
    spawned_workers = 0 if (threads <= 1 or chunks <= 1) else (threads - 1)
    extra_chunks = max(0, chunks - 1)
    extra_members = max(0, members - 1)

    if finder_kind == "w5_repaired":
        ir_f = fscan * mp["ir_per_finder_scan_byte_repaired"]
    elif finder_kind in ("w3_lut", "master_scan"):
        ir_f = fscan * mp["ir_per_finder_scan_byte_w3"]
    else:
        ir_f = 0.0

    # Use stored bytes scaled by measured stored+crc slope (already includes CRC on stored bytes;
    # non-stored bytes use fam["ir_per_crc_byte_extra"] or absorbed residual).
    return float(
        fam["ir_call_base"]
        + spawned_workers * fam["ir_per_spawned_worker"]
        + extra_chunks * fam["ir_per_extra_chunk"]
        + extra_members * fam["ir_per_extra_member"]
        + lit * fam["ir_per_lit"]
        + mat * fam["ir_per_match"]
        + mbytes * fam.get("ir_per_match_byte", 0.0)
        + sb * mp["ir_per_stored_plus_crc_byte"]
        + bdyn * mp["ir_per_dyn_block"]
        + bfix * mp["ir_per_fixed_block"]
        + rw * fam["ir_per_ring_rewind"]
        + tcmd * fam["ir_per_token_cmd"]
        + tlit * fam["ir_per_token_lit_byte"]
        + crcb * fam["ir_per_crc_byte_extra"]
        + ir_f
    )


def fit_primitive_prices(
    split_v1: dict,
    split_v2: dict | None,
    cal_rows: list[dict],
    measured_primitives: dict,
    core_json: dict,
) -> dict:
    cal_names = sorted({r["corpus"] for r in cal_rows})
    shas = {n: split_v1["corpora"][n]["gz_sha256"] for n in cal_names if n in split_v1["corpora"]}
    assert_calibration_only(cal_names, split_v1, split_v2, shas)

    by_fam: dict[str, list[dict]] = {}
    for r in cal_rows:
        by_fam.setdefault(r["arm_family"], []).append(r)

    arm_prices: dict[str, dict] = {}
    cal_residuals: dict[str, list[dict]] = {}
    for fam, rows in sorted(by_fam.items()):
        # Fit nonnegative vector (column-normalized inside nnls_coord):
        # [lit_syms, match_syms, match_bytes, token_cmds, ring_rewinds,
        #  spawned_workers, extra_chunks, call_base]
        pts = []
        for r in rows:
            o = r["cost_ops"]
            fk = r.get("finder_kind", "none")
            f_rate = (
                measured_primitives["ir_per_finder_scan_byte_repaired"]
                if fk == "w5_repaired"
                else (measured_primitives["ir_per_finder_scan_byte_w3"] if fk in ("w3_lut", "master_scan") else 0.0)
            )
            known = (
                o["stored_bytes"] * measured_primitives["ir_per_stored_plus_crc_byte"]
                + o["blocks_dynamic"] * measured_primitives["ir_per_dyn_block"]
                + o["blocks_fixed"] * measured_primitives["ir_per_fixed_block"]
                + o["finder_scan_bytes"] * f_rate
            )
            obs = max(1.0, float(r["cg_net"]["Ir"]))
            resid = max(0.0, obs - known)
            scale = 1.0 / obs
            chunks = max(1, o["chunks"])
            t = r["threads"]
            spw = 0.0 if (t <= 1 or chunks <= 1) else float(t - 1)
            ec = float(max(0, chunks - 1))
            xs = [
                o["lit_syms"] * scale,
                o["match_syms"] * scale,
                o["match_bytes"] * scale,
                o["token_cmds"] * scale,
                o["ring_rewinds"] * scale,
                spw * scale,
                ec * scale,
                1.0 * scale,
            ]
            pts.append((xs, resid * scale))

        w = nnls_coord(pts, ridge=1e-6, iters=1000)
        arm_prices[fam] = {
            "ir_per_lit": round(w[0], 4),
            "ir_per_match": round(w[1], 4),
            "ir_per_match_byte": round(w[2], 4),
            "ir_per_token_cmd": round(w[3], 4),
            "ir_per_token_lit_byte": 0.0,
            "ir_per_ring_rewind": round(w[4], 1),
            "ir_per_spawned_worker": round(w[5], 1),
            "ir_per_extra_chunk": round(w[6], 1),
            "ir_per_extra_member": 0.0,
            "ir_call_base": round(w[7], 1),
            "ir_per_crc_byte_extra": 0.0,
            "n_cal_rows": len(rows),
            "df": max(0, len(rows) - 8),
        }

        tmp = {"measured_primitives": measured_primitives, "arm_prices": arm_prices}
        cal_residuals[fam] = []
        for r in rows:
            pred = predict_ir(r["cost_ops"], fam, tmp, r["threads"], r.get("finder_kind", "none"))
            obs = float(r["cg_net"]["Ir"])
            cal_residuals[fam].append({
                "corpus": r["corpus"],
                "threads": r["threads"],
                "chunk_bytes": r["chunk_bytes"],
                "mode": r["mode"],
                "obs_ir": int(obs),
                "pred_ir": round(pred, 1),
                "err_pct": round((pred - obs) / max(1.0, obs) * 100.0, 2),
            })

    # Extract core.json IPC priors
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

    v1_excl = sorted(n for n, m in split_v1["corpora"].items() if m["split"] != "calibration")
    v2_excl = sorted(split_v2["corpora"].keys()) if split_v2 else []
    return {
        "schema": "upigz-frozen-primitive-prices-v2",
        "w5_commit": "cc8d264347bedfdbda8453a08cd823c16d9fecdf",
        "calibration_only": True,
        "validation_v1_touched": False,
        "validation_v2_touched": False,
        "hardcoded_shared_primitives": 0,
        "calibration_corpora": cal_names,
        "validation_v1_corpora_excluded": v1_excl,
        "validation_v2_corpora_excluded": v2_excl,
        "measured_primitives": measured_primitives,
        "arm_prices": arm_prices,
        "ipc_priors_from_core_json": ipc_priors,
        "calibration_in_sample_residuals": cal_residuals,
        "calibration_measurements": cal_rows,
    }


def collect_calibration_rows(split_v1: dict, split_v2: dict, measured_primitives: dict) -> list[dict]:
    cal_corpora = [n for n, m in split_v1["corpora"].items() if m["split"] == "calibration"]
    shas = {n: sha256_file(CORP / split_v1["corpora"][n]["filename"]) for n in cal_corpora}
    assert_calibration_only(cal_corpora, split_v1, split_v2, shas)

    master_base = measured_primitives["master_startup_baseline_cg"]
    print(f"=== Collecting Multi-(t, cb) Calibration Rows ({len(cal_corpora)} corpora, all 12 dedicated arm families) ===")
    none_w3, none_w5 = {}, {}
    for cname in cal_corpora:
        path = CORP / split_v1["corpora"][cname]["filename"]
        none_w3[cname] = run_cachegrind([str(REF_W3), "cg", "none", "m3a_lin_composed", str(path), "1048576", "1"])
        none_w5[cname] = run_cachegrind([str(REF_W5), "cg", "none", "w5_direct_1t", str(path), "1048576", "1"])

    # Dedicated arm families (ZERO proxy arms!)
    specs = [
        ("w5_direct_1t", REF_W5, "w5_direct_1t", "w5", "direct_1t", "stream", 1),
        ("w3_fast_bce_direct", REF_W5, "w3_fast_bce_direct", "w3", "w3_fast_bce_direct", "stream", 1),
        ("master_fast_u8", REF_MASTER_SAFE, None, "master", "fast_u8", "stream", 1),
        ("w5_split_direct_2t", REF_W5, "w5_split_direct_2t", "w5", "split_direct_2t", "stream", 2),
        ("w5_split_direct_2t_barrier", REF_W5, "w5_split_direct_2t_barrier", "w5", "split_direct_2t_barrier", "stream", 2),
        ("w5_decoupled_spsc_2t", REF_W5, "w5_decoupled_spsc_2t", "w5", "decoupled_spsc_2t", "stream", 2),
        ("w5_highthread", REF_W5, "w5_highthread", "w5", "highthread", "stream", 4),
        ("w5_highthread_barrier", REF_W5, "w5_highthread_barrier", "w5", "highthread_barrier", "stream", 4),
        ("w3_m3a_lin_composed", REF_W3, "m3a_lin_composed", "w3", "m3a_lin_composed", "stream", 4),
        ("w3_m3a_lin_base", REF_W3, "m3a_lin_base", "w3", "m3a_lin_base", "stream", 4),
        ("w3_m1_lin_composed", REF_W3, "m1_lin_composed", "w3", "m1_lin_composed", "stream", 4),
        ("w3_m0_master", REF_W3, "m0_master", "master", "par_m0", "stream", 4),
    ]
    rows = []
    for cname in cal_corpora:
        path = CORP / split_v1["corpora"][cname]["filename"]
        for cb in (131072, 1048576):
            for fam, binary, bin_arm, d_impl, d_arm, mode, t in specs:
                # Avoid redundant 2x runs on single-thread chunk-independent arms
                if t == 1 and cb == 131072:
                    continue
                if bin_arm is None:
                    cg_raw = run_cachegrind([str(binary), "zcat", str(path), "1", "1024"])
                    cg_net = subtract_cg(cg_raw, master_base)
                else:
                    cg_raw = run_cachegrind([str(binary), "cg", mode, bin_arm, str(path), str(cb), str(t)])
                    base = none_w3[cname] if binary == REF_W3 else none_w5[cname]
                    cg_net = subtract_cg(cg_raw, base)
                meta = get_cost_ops_full(d_impl, d_arm, mode, t, cb, path)
                rows.append({
                    "corpus": cname,
                    "arm_family": fam,
                    "mode": mode,
                    "threads": t,
                    "chunk_bytes": cb,
                    "finder_kind": meta["finder_kind"],
                    "cg_raw": cg_raw,
                    "cg_net": cg_net,
                    "cost_ops": meta["cost_ops"],
                })
        print(f"  [{cname:14s}] collected calibration rows (cb in {{128K, 1M}})")
    return rows


def main() -> int:
    split_v1 = json.loads((ROOT / "corpus_split.json").read_text())
    split_v2 = json.loads((ROOT / "corpus_split_v2.json").read_text())
    core_json = json.loads((EV / "projections" / "core.json").read_text())

    measured = measure_micro_probes()
    cal_rows = collect_calibration_rows(split_v1, split_v2, measured)
    frozen = fit_primitive_prices(split_v1, split_v2, cal_rows, measured, core_json)
    OUT_JSON.write_text(json.dumps(frozen, indent=2) + "\n")
    print(f"FROZEN PRIMITIVE PRICES v2 WRITTEN -> {OUT_JSON}")
    for fam, p in frozen["arm_prices"].items():
        res = frozen["calibration_in_sample_residuals"][fam]
        mape = sum(abs(x["err_pct"]) for x in res) / max(1, len(res))
        print(f"  {fam:26s}: lit={p['ir_per_lit']:6.2f} match={p['ir_per_match']:6.2f} tok={p['ir_per_token_cmd']:5.2f} cal_MAPE={mape:5.2f}% (n={len(res)})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
