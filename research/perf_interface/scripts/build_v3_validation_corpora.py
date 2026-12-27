#!/usr/bin/env python3
"""Build fresh frozen unseen validation set v3 (/home/antigravity/upigz-perf-corpora-v3/).

STRICT TRIPLE DISJOINTNESS:
  - Never modifies corpus_split.json, corpus_split_v2.json, or their directories.
  - Verifies zero overlap in name, gz_sha256, AND raw_sha256 against EVERY entry
    in BOTH corpus_split.json (17 corpora) and corpus_split_v2.json (13 corpora).
  - Verifies gzip integrity (`gzip.decompress` exact byte match + sha256) on every file.
"""
from __future__ import annotations

import gzip
import hashlib
import io
import json
import os
import random
import tarfile
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
V1_SPLIT = ROOT / "corpus_split.json"
V2_SPLIT = ROOT / "corpus_split_v2.json"
OUT_DIR = Path("/home/antigravity/upigz-perf-corpora-v3")
OUT_JSON = ROOT / "corpus_split_v3.json"


def sha256_bytes(b: bytes) -> str:
    return hashlib.sha256(b).hexdigest()


def gz_wrap(raw: bytes, level: int = 6, mtime: int = 0) -> bytes:
    return gzip.compress(raw, compresslevel=level, mtime=mtime)


def raw_deflate(raw: bytes, level: int) -> bytes:
    co = zlib.compressobj(level, zlib.DEFLATED, -15)
    return co.compress(raw) + co.flush()


def wrap_gzip_raw_deflate(defl: bytes, raw: bytes) -> bytes:
    hdr = b"\x1f\x8b\x08\x00\x00\x00\x00\x00\x00\x03"
    crc = zlib.crc32(raw) & 0xffffffff
    isize = len(raw) & 0xffffffff
    return hdr + defl + crc.to_bytes(4, "little") + isize.to_bytes(4, "little")


def make_jsonl_v3(seed: int, target_bytes: int, tag: str) -> bytes:
    rng = random.Random(seed)
    subs = ["telemetry", "compactor", "scheduler", "ingester", "verifier", "archive", "replica", "fetcher"]
    envs = ["prod-lon", "prod-fra", "stage-iad", "canary-nrt", "dr-dub"]
    codes = ["OK", "DEGRADED", "THROTTLED", "BACKPRESSURE", "STALE", "COMMIT"]
    parts = []
    n = 0
    idx = 0
    while n < target_bytes:
        row = (
            f'{{"seq":{idx},"epoch_ms":{1798000000000 + idx * 17},"tag":"{tag}",'
            f'"service":"{rng.choice(subs)}-{rng.randint(100, 999)}",'
            f'"env":"{rng.choice(envs)}","code":"{rng.choice(codes)}",'
            f'"dur_ns":{rng.randint(850, 9400000)},"tx_b":{rng.randint(128, 131072)},'
            f'"labels":["v3","p{rng.randint(0, 7)}","{rng.choice(codes).lower()}"],'
            f'"trace":"{rng.getrandbits(96):024x}"}}\n'
        ).encode()
        parts.append(row)
        n += len(row)
        idx += 1
    return b"".join(parts)[:target_bytes]


def make_prose_v3(seed: int, target_bytes: int) -> bytes:
    rng = random.Random(seed)
    vocab = [
        "decoder", "symbol", "prefix", "window", "ring", "history", "boundary",
        "offset", "stripe", "worker", "queue", "barrier", "cacheline", "latency",
        "branch", "mispredict", "throughput", "member", "trailer", "checksum",
        "block", "stored", "dynamic", "fixed", "pointer", "segment", "journal",
        "calibration", "residual", "schedule", "contention", "hugepage", "mapping",
        "aligned", "contiguous", "streaming", "reused", "ephemeral", "verified",
    ]
    lines = []
    n = 0
    sec = 1
    while n < target_bytes:
        if sec % 12 == 1:
            hdr = f"\n## Section {sec // 12 + 1}: {rng.choice(vocab).title()} {rng.choice(vocab).title()}\n\n".encode()
            lines.append(hdr)
            n += len(hdr)
        sent_len = rng.randint(10, 22)
        sent = " ".join(rng.choice(vocab) for _ in range(sent_len)).capitalize() + ".\n"
        b = sent.encode()
        lines.append(b)
        n += len(b)
        sec += 1
    return b"".join(lines)[:target_bytes]


def make_tar_v3(seed: int, target_bytes: int, mode: str) -> bytes:
    rng = random.Random(seed)
    buf = io.BytesIO()
    total = 0
    i = 0
    with tarfile.open(fileobj=buf, mode="w") as tf:
        while total < target_bytes:
            sz = min(target_bytes - total, rng.randint(16 * 1024, 96 * 1024))
            if mode == "fast":
                data = make_jsonl_v3(seed + i * 31, sz, f"fast3-{i:03d}")
                name = f"logs_v3/shard_{i:04d}.jsonl"
            else:
                # Structured pseudo-ELF/binary table records with repeatable headers & random payloads
                hdr = bytearray()
                pos = 0
                while pos < sz:
                    rec_type = rng.choice((b"\x7fBIN", b"\x48\x89\xe5\x00", b"\x0f\x1f\x44\x00", b"\x55\x50\x49\x47"))
                    val = rng.randint(0, 0xFFFF).to_bytes(2, "little")
                    pad = bytes(rng.getrandbits(8) for _ in range(6)) if rng.random() < 0.35 else b"\x00\x00\x01\x00\x02\x00"
                    ref = rng.choice((b"\x10\x20\x30\x40", b"\xaa\xbb\xcc\xdd", b"\x00\x00\x00\x00", b"\xff\xff\xff\xff"))
                    hdr.extend(rec_type + val + pad + ref)
                    pos += 16
                data = bytes(hdr[:sz])
                name = f"bin_v3/obj_{i:04d}.dat"
            ti = tarfile.TarInfo(name=name)
            ti.size = len(data)
            tf.addfile(ti, io.BytesIO(data))
            total += len(data)
            i += 1
    return buf.getvalue()


def make_mixed_stored_dynamic(seed: int, target_bytes: int) -> tuple[bytes, bytes]:
    rng = random.Random(seed)
    raw_parts = []
    defl_parts = []
    chunk_sz = 128 * 1024
    n_chunks = target_bytes // chunk_sz
    for i in range(n_chunks):
        is_last = i + 1 == n_chunks
        if i % 2 == 0:
            # Stored block (BTYPE=00) split into 64 KiB max sub-blocks
            chunk_raw = rng.randbytes(chunk_sz)
            sub_off = 0
            while sub_off < len(chunk_raw):
                sub_end = min(len(chunk_raw), sub_off + 32768)
                sub = chunk_raw[sub_off:sub_end]
                bfinal = 1 if (is_last and sub_end == len(chunk_raw)) else 0
                defl_parts.append(bytes([bfinal]))
                ln = len(sub)
                defl_parts.append(ln.to_bytes(2, "little") + (ln ^ 0xFFFF).to_bytes(2, "little"))
                defl_parts.append(sub)
                sub_off = sub_end
        else:
            chunk_raw = make_jsonl_v3(seed + 1000 + i, chunk_sz, f"mix3-{i}")
            co = zlib.compressobj(6, zlib.DEFLATED, -15)
            d = co.compress(chunk_raw) + (co.flush(zlib.Z_FINISH) if is_last else co.flush(zlib.Z_FULL_FLUSH))
            defl_parts.append(d)
        raw_parts.append(chunk_raw)
    raw = b"".join(raw_parts)
    gz = wrap_gzip_raw_deflate(b"".join(defl_parts), raw)
    return gz, raw


def make_multimember(seed: int, n_members: int, min_sz: int, max_sz: int, level: int = 6, tag: str = "mm3") -> tuple[bytes, bytes]:
    rng = random.Random(seed)
    gz_parts = []
    raw_parts = []
    for i in range(n_members):
        sz = min_sz if min_sz == max_sz else rng.randint(min_sz, max_sz)
        r = make_jsonl_v3(seed + i * 97, sz, f"{tag}-{i:03d}")
        g = gz_wrap(r, level=level, mtime=0)
        gz_parts.append(g)
        raw_parts.append(r)
    return b"".join(gz_parts), b"".join(raw_parts)


def make_bgzf_style(seed: int, n_members: int, member_raw_sz: int) -> tuple[bytes, bytes]:
    """Concatenated single-block dynamic gzip members (~64 KiB raw each, BGZF-style)."""
    gz_parts = []
    raw_parts = []
    for i in range(n_members):
        r = make_jsonl_v3(seed + i * 131, member_raw_sz, f"bgzf3-{i:03d}")
        co = zlib.compressobj(6, zlib.DEFLATED, -15)
        defl = co.compress(r) + co.flush(zlib.Z_FINISH)
        # Check first byte confirms BFINAL=1, BTYPE=10 (dynamic)
        b0 = defl[0]
        assert (b0 & 1) == 1 and ((b0 >> 1) & 3) == 2, f"expected BFINAL=1 dynamic, got {b0:#x}"
        gz_parts.append(wrap_gzip_raw_deflate(defl, r))
        raw_parts.append(r)
    return b"".join(gz_parts), b"".join(raw_parts)


def main() -> int:
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    v1 = json.loads(V1_SPLIT.read_text())
    v2 = json.loads(V2_SPLIT.read_text())

    seen_names = set(v1["corpora"].keys()) | set(v2["corpora"].keys())
    seen_gz = {m["gz_sha256"] for m in v1["corpora"].values()} | {m["gz_sha256"] for m in v2["corpora"].values()}
    seen_raw = {m.get("raw_sha256") for m in v1["corpora"].values() if m.get("raw_sha256")} | {
        m.get("raw_sha256") for m in v2["corpora"].values() if m.get("raw_sha256")
    }

    specs = []

    raw = make_jsonl_v3(301001, 12 * 1024 * 1024, "val3json")
    specs.append(("val3-json-l6-12", "val3-json-l6-12.json.gz", "dynamic_json", 1, gz_wrap(raw, 6), raw))

    raw = make_prose_v3(302002, 8 * 1024 * 1024)
    specs.append(("val3-text-l9-8", "val3-text-l9-8.txt.gz", "dynamic_text_l9", 1, gz_wrap(raw, 9), raw))

    raw = make_tar_v3(303003, 10 * 1024 * 1024, "fast")
    specs.append(("val3-fast-l1-10", "val3-fast-l1-10.tar.gz", "dynamic_fast_l1", 1, gz_wrap(raw, 1), raw))

    raw = make_tar_v3(304004, 10 * 1024 * 1024, "bin")
    specs.append(("val3-bin-l6-10", "val3-bin-l6-10.tar.gz", "dynamic_binary", 1, gz_wrap(raw, 6), raw))

    raw = random.Random(305005).randbytes(4 * 1024 * 1024)
    specs.append(("val3-stored-4", "val3-stored-4.gz", "stored", 1, gz_wrap(raw, 0), raw))

    gz, raw = make_mixed_stored_dynamic(306006, 4 * 1024 * 1024)
    specs.append(("val3-mixed-4", "val3-mixed-4.gz", "mixed_stored_dyn", 1, gz, raw))

    gz, raw = make_multimember(307007, 16, 128 * 1024, 256 * 1024, level=6, tag="mm3")
    specs.append(("val3-multimember-16", "val3-multimember-16.gz", "multimember", 16, gz, raw))

    gz, raw = make_bgzf_style(308008, 64, 64 * 1024)
    specs.append(("val3-bgzf-64m", "val3-bgzf-64m.gz", "bgzf_multimember", 64, gz, raw))

    raw = make_jsonl_v3(309009, 32 * 1024, "tiny32k")
    specs.append(("val3-tiny-32k", "val3-tiny-32k.json.gz", "tiny", 1, gz_wrap(raw, 6), raw))

    raw = make_jsonl_v3(310010, 8 * 1024, "sub16k")
    specs.append(("val3-sub16k-8k", "val3-sub16k-8k.json.gz", "sub16k", 1, gz_wrap(raw, 6), raw))

    manifest = {
        "schema": "upigz-corpus-split-v3",
        "dir": str(OUT_DIR),
        "disjoint_from": ["corpus_split.json", "corpus_split_v2.json"],
        "n_corpora": len(specs),
        "corpora": {},
    }

    for name, fname, bucket, members, gz_b, raw_b in specs:
        assert name not in seen_names, f"Name overlap: {name}"
        gz_sha = sha256_bytes(gz_b)
        raw_sha = sha256_bytes(raw_b)
        assert gz_sha not in seen_gz, f"gz_sha256 overlap: {name}"
        assert raw_sha not in seen_raw, f"raw_sha256 overlap: {name}"

        # Round-trip exactness check
        rt = gzip.decompress(gz_b)
        assert len(rt) == len(raw_b) and sha256_bytes(rt) == raw_sha, f"Round-trip mismatch: {name}"

        out_p = OUT_DIR / fname
        out_p.write_bytes(gz_b)
        seen_names.add(name)
        seen_gz.add(gz_sha)
        seen_raw.add(raw_sha)

        manifest["corpora"][name] = {
            "filename": fname,
            "split": "validation_v3",
            "bucket": bucket,
            "members": members,
            "gz_bytes": len(gz_b),
            "raw_bytes": len(raw_b),
            "gz_sha256": gz_sha,
            "raw_sha256": raw_sha,
        }
        print(f"OK {name:22s} {bucket:18s} gz={len(gz_b):9d} raw={len(raw_b):9d} members={members:2d} sha={gz_sha[:12]}")

    OUT_JSON.write_text(json.dumps(manifest, indent=2) + "\n")
    print(f"Saved {OUT_JSON} ({len(specs)} disjoint corpora, 0 overlaps with v1={len(v1['corpora'])} & v2={len(v2['corpora'])})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
