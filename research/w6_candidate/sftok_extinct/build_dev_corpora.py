#!/usr/bin/env python3
"""Build deterministic synthetic development corpora in /home/antigravity/upigz-sftok-dev/ (zero overlap with calibration/holdout)."""

import gzip
import io
import json
import random
import struct
import subprocess
import zlib
from pathlib import Path

DEV_DIR = Path("/home/antigravity/upigz-sftok-dev")


def wrap_gzip_raw(deflate_body: bytes, raw: bytes) -> bytes:
    # Minimal deterministic gzip header (mtime=0, OS=Unix) + deflate body + CRC32 + ISIZE
    hdr = b"\x1f\x8b\x08\x00\x00\x00\x00\x00\x00\x03"
    crc = zlib.crc32(raw) & 0xFFFFFFFF
    isize = len(raw) & 0xFFFFFFFF
    return hdr + deflate_body + struct.pack("<II", crc, isize)


def encode_stored_block(data: bytes, bfinal: bool) -> bytes:
    assert len(data) <= 65535
    b0 = 0x01 if bfinal else 0x00
    n = len(data)
    return bytes([b0]) + struct.pack("<HH", n, n ^ 0xFFFF) + data


def encode_dynamic_block(data: bytes, level: int, bfinal: bool) -> bytes:
    co = zlib.compressobj(level=level, method=zlib.DEFLATED, wbits=-15, memLevel=8)
    out = co.compress(data)
    out += co.flush(zlib.Z_FINISH)
    if bfinal:
        return out
    # If caller wants non-final block, strip nothing—better to build multi-block via Z_FULL_FLUSH!
    return out


def gzip_bytes(raw: bytes, level: int) -> bytes:
    buf = io.BytesIO()
    with gzip.GzipFile(filename="", mode="wb", fileobj=buf, compresslevel=level, mtime=0) as gz:
        gz.write(raw)
    return buf.getvalue()


def make_dev_mixed_sd() -> tuple[bytes, bytes]:
    """~8 MiB raw alternating stored (48 KiB >= W and 20 KiB < W), dynamic text, and high-entropy dynamic blocks."""
    rng = random.Random(0xD001_0001)
    # Build raw deflate stream using byte-aligned stored blocks + synced dynamic blocks
    raw_parts = []
    # 1. Use a single zlib stream with Z_FULL_FLUSH for dynamic segments? Better: concatenate exact RFC 1951 blocks!
    # Wait: zlib.compressobj(wbits=-15) emits BFINAL=0 on Z_SYNC_FLUSH (ending with 00 00 ff ff, byte-aligned!).
    # So we can emit BFINAL=0 dynamic chunks with Z_FULL_FLUSH (ends with empty stored block, byte-aligned!),
    # followed cleanly by our explicit stored blocks (BFINAL=0), and finish with a BFINAL=1 dynamic block!
    co = zlib.compressobj(level=6, method=zlib.DEFLATED, wbits=-15)
    body = bytearray()
    text_pool = [
        b'{"evt":"dev_mixed_stream","svc":"alpha","code":200,"msg":"ok payload segment with repetitive tokens"}\n',
        b'function processRecord(row) { return row.id + ":" + row.region + ":" + row.status; }\n',
        b'SELECT id, ts, metric, value FROM telemetry WHERE host = "dev-node-01" ORDER BY ts DESC;\n',
    ]
    total = 0
    target = 8 * 1024 * 1024
    seg_idx = 0
    while total < target:
        kind = seg_idx % 5
        if kind == 0:
            # 20 KiB stored block (< WINDOW, does NOT trigger O(1) stored extinction)
            blk = rng.randbytes(20 * 1024)
            body.extend(encode_stored_block(blk, False))
            raw_parts.append(blk)
            total += len(blk)
        elif kind == 1:
            # ~1.1 MiB dynamic text (compresses small, non-extinct)
            txt = b"".join(text_pool[(seg_idx + i) % len(text_pool)] for i in range(6000))
            co = zlib.compressobj(level=6, method=zlib.DEFLATED, wbits=-15)
            body.extend(co.compress(txt))
            body.extend(co.flush(zlib.Z_FULL_FLUSH))
            raw_parts.append(txt)
            total += len(txt)
        elif kind == 2:
            # 48 KiB stored block (>= WINDOW, triggers O(1) stored extinction)
            blk = rng.randbytes(48 * 1024)
            body.extend(encode_stored_block(blk, False))
            raw_parts.append(blk)
            total += len(blk)
        elif kind == 3:
            # ~1.5 MiB high-entropy / noisy dynamic block (triggers dynamic Direct-After-Death extinction!)
            # Mix pseudo-random bytes with small repeated 32-byte tags so zlib picks dynamic Huffman instead of stored
            chunk = bytearray()
            for j in range(1536):
                # 70% random + 30% repeated tag within 1 KiB -> dynamic block with long literal stretches
                chunk.extend(rng.randbytes(700))
                chunk.extend(b"TAG_DEV_ENTROPY_" + struct.pack("<I", j % 16) + b"0123456789AB")
                chunk.extend(rng.randbytes(292))
            chunk_b = bytes(chunk)
            co = zlib.compressobj(level=6, method=zlib.DEFLATED, wbits=-15)
            body.extend(co.compress(chunk_b))
            body.extend(co.flush(zlib.Z_FULL_FLUSH))
            raw_parts.append(chunk_b)
            total += len(chunk_b)
        else:
            # ~1.2 MiB moderately compressible dynamic segment (mix of 1 KiB random + repeated header)
            chunk = bytearray()
            for j in range(1200):
                chunk.extend(b"HDR_" + struct.pack("<HH", j % 8, 0xBEEF) + b"_")
                chunk.extend(rng.randbytes(1015))
            chunk_b = bytes(chunk)
            co = zlib.compressobj(level=6, method=zlib.DEFLATED, wbits=-15)
            body.extend(co.compress(chunk_b))
            body.extend(co.flush(zlib.Z_FULL_FLUSH))
            raw_parts.append(chunk_b)
            total += len(chunk_b)
        seg_idx += 1

    # Final BFINAL=1 block
    tail = b"END_OF_DEV_MIXED_SD\n" * 512
    co = zlib.compressobj(level=6, method=zlib.DEFLATED, wbits=-15)
    body.extend(co.compress(tail))
    body.extend(co.flush(zlib.Z_FINISH))
    raw_parts.append(tail)
    raw = b"".join(raw_parts)
    return wrap_gzip_raw(bytes(body), raw), raw


def make_bin_like(seed: int, target_bytes: int) -> bytes:
    """Synthetic ELF/binary-like mixture: zero-padded tables, 4-byte instruction-like patterns, high-entropy sections."""
    rng = random.Random(seed)
    out = bytearray()
    sec = 0
    while len(out) < target_bytes:
        kind = sec % 6
        if kind == 0:
            # Zero-padded alignment/BSS-like table with sparse ints
            blk = bytearray(192 * 1024)
            for off in range(0, len(blk), 64):
                struct.pack_into("<I", blk, off, rng.randrange(0, 1 << 20))
            out.extend(blk)
        elif kind in (1, 2):
            # Instruction-like stream: mix of common x86-ish opcodes + random immediates/displacements
            op_templates = [
                b"\x48\x89\x5c\x24", b"\x48\x83\xec", b"\x48\x8b\x05",
                b"\xe8", b"\x0f\x84", b"\x48\x85\xc0", b"\xc3\x66\x90",
            ]
            blk = bytearray()
            for _ in range(180_000):
                t = rng.choice(op_templates)
                blk.extend(t)
                blk.extend(rng.randbytes(rng.randint(1, 5)))
                if len(blk) >= 256 * 1024:
                    break
            out.extend(blk[:256 * 1024])
        elif kind == 3:
            # Rodata-like dense ASCII symbols + NUL separators
            syms = [f"__dev_sym_{sec}_{i:04d}\x00".encode() for i in range(600)]
            blk = bytearray()
            while len(blk) < 128 * 1024:
                blk.extend(rng.choice(syms))
            out.extend(blk[:128 * 1024])
        else:
            # Semi-random binary table (triggers concrete extinction after literal run)
            blk = bytearray(rng.randbytes(320 * 1024))
            # Inject occasional short repeating markers so zlib uses dynamic Huffman
            for off in range(0, len(blk), 4096):
                blk[off:off + 24] = b"\x00\x00\x00\x00\xfe\xed\xfa\xce" * 3
            out.extend(blk)
        sec += 1
    return bytes(out[:target_bytes])


def make_sparse_long_dist(target_bytes: int) -> bytes:
    """Adversarial stream mixing literal-heavy stretches with periodic 24 KiB back-references to test S1 vs S2a/S2b/S3."""
    rng = random.Random(0xD004_0004)
    # Periodic 64-byte anchor repeated every 24 KiB -> forces dist ~ 24576 (> 0, <= 32768)
    anchor_a = b"ANCHOR_ALPHA_" + b"0123456789ABCDEF" * 3 + b"!"
    anchor_b = b"ANCHOR_BETA__" + b"fedcba9876543210" * 3 + b"?"
    out = bytearray()
    blk_idx = 0
    while len(out) < target_bytes:
        # 24 KiB of mostly fresh pseudo-random printable ASCII (high literal rate, concrete locally)
        if blk_idx % 8 < 5:
            chunk = bytearray(rng.randbytes(24 * 1024))
            # Insert a 64-byte anchor at exact 24 KiB stride to trigger dist=24576 match
            # Keep bytes concrete by also repeating a fresh local 48-byte phrase right nearby
            pat = anchor_a if blk_idx % 2 == 0 else anchor_b
            chunk[0:len(pat)] = pat
            out.extend(chunk)
        else:
            # Burst of clean concrete literals + short matches (64 KiB) with NO 24 KiB anchor
            # so S2a/S2b/S3 can extinguish cleanly in between anchor clusters!
            local_pat = b"LOCAL_CONCRETE_" + struct.pack("<I", blk_idx) + b"_XYZ_" * 6
            sub = bytearray()
            while len(sub) < 64 * 1024:
                sub.extend(local_pat)
                sub.extend(rng.randbytes(48))
            out.extend(sub[:64 * 1024])
        blk_idx += 1
    return bytes(out[:target_bytes])


def make_dyn_jsonl(target_bytes: int) -> bytes:
    """~16 MiB synthetic structured JSONL with diverse keys/values."""
    rng = random.Random(0xD005_0005)
    regions = ["eu-west-1", "eu-central-1", "us-east-1", "ap-southeast-1"]
    services = ["ingest", "router", "worker", "indexer", "archive"]
    statuses = ["ok", "ok", "ok", "retry", "cached"]
    out = bytearray()
    i = 0
    while len(out) < target_bytes:
        rec = {
            "seq": i,
            "ts_ms": 1767000000000 + i * 37,
            "svc": services[i % len(services)],
            "region": regions[rng.randrange(len(regions))],
            "status": statuses[rng.randrange(len(statuses))],
            "lat_us": 80 + (i * 19 + rng.randrange(500)) % 4500,
            "bytes": 512 + rng.randrange(16384),
            "trace": f"tr-{i:08x}-{rng.randrange(0xFFFF):04x}",
        }
        out.extend((json.dumps(rec, separators=(",", ":")) + "\n").encode("ascii"))
        i += 1
    return bytes(out[:target_bytes])


def main():
    DEV_DIR.mkdir(parents=True, exist_ok=True)
    specs = []

    # 1. dev_mixed_sd.gz
    gz1, raw1 = make_dev_mixed_sd()
    p1 = DEV_DIR / "dev_mixed_sd.gz"
    p1.write_bytes(gz1)
    specs.append(("dev_mixed_sd.gz", p1, len(raw1)))

    # 2. dev_bin_like_l6.gz
    raw2 = make_bin_like(0xD002_0002, 10 * 1024 * 1024)
    p2 = DEV_DIR / "dev_bin_like_l6.gz"
    p2.write_bytes(gzip_bytes(raw2, 6))
    specs.append(("dev_bin_like_l6.gz", p2, len(raw2)))

    # 3. dev_bin_like_l9.gz
    raw3 = make_bin_like(0xD003_0003, 10 * 1024 * 1024)
    p3 = DEV_DIR / "dev_bin_like_l9.gz"
    p3.write_bytes(gzip_bytes(raw3, 9))
    specs.append(("dev_bin_like_l9.gz", p3, len(raw3)))

    # 4. dev_sparse_long_dist.gz
    raw4 = make_sparse_long_dist(8 * 1024 * 1024)
    p4 = DEV_DIR / "dev_sparse_long_dist.gz"
    p4.write_bytes(gzip_bytes(raw4, 6))
    specs.append(("dev_sparse_long_dist.gz", p4, len(raw4)))

    # 5. dev_dyn_16m.json.gz
    raw5 = make_dyn_jsonl(16 * 1024 * 1024)
    p5 = DEV_DIR / "dev_dyn_16m.json.gz"
    p5.write_bytes(gzip_bytes(raw5, 6))
    specs.append(("dev_dyn_16m.json.gz", p5, len(raw5)))

    # 6. dev_stored_6m.gz
    rng6 = random.Random(0xD006_0006)
    raw6 = rng6.randbytes(6 * 1024 * 1024)
    p6 = DEV_DIR / "dev_stored_6m.gz"
    p6.write_bytes(gzip_bytes(raw6, 0))
    specs.append(("dev_stored_6m.gz", p6, len(raw6)))

    # 7. dev_multimember_8m.gz (6 concatenated members mixing dyn/stored/small)
    rng7 = random.Random(0xD007_0007)
    m_parts = [
        (make_dyn_jsonl(2 * 1024 * 1024), 6),
        (rng7.randbytes(1536 * 1024), 0),
        (make_bin_like(0xD007_1111, 2 * 1024 * 1024), 6),
        (b"small-member-dev\n" * 2048, 1),
        (rng7.randbytes(1024 * 1024), 0),
        (make_dyn_jsonl(1536 * 1024), 6),
    ]
    gz7 = b"".join(gzip_bytes(r, lvl) for r, lvl in m_parts)
    raw7_len = sum(len(r) for r, _ in m_parts)
    p7 = DEV_DIR / "dev_multimember_8m.gz"
    p7.write_bytes(gz7)
    specs.append(("dev_multimember_8m.gz", p7, raw7_len))

    for name, path, raw_len in specs:
        subprocess.run(["gzip", "-t", str(path)], check=True)
        print(f"OK {name:26s} gz={path.stat().st_size:9d} raw={raw_len:9d} ratio={path.stat().st_size/raw_len:.3f}")


if __name__ == "__main__":
    main()
