#!/usr/bin/env python3
"""Build fresh frozen unseen validation set v2 (/home/antigravity/upigz-perf-corpora-v2/).

STRICT DISJOINTNESS:
  - Never modifies corpus_split.json or /home/antigravity/upigz-perf-corpora/.
  - Verifies zero overlap of gz_sha256 and raw_sha256 with EVERY entry in corpus_split.json.
  - Verifies gzip integrity (`gzip.decompress` exact byte match + sha256) on every generated file.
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
OUT_DIR = Path("/home/antigravity/upigz-perf-corpora-v2")
OUT_JSON = ROOT / "corpus_split_v2.json"


def sha256_bytes(b: bytes) -> str:
    return hashlib.sha256(b).hexdigest()


def collect_files(dirs: list[Path], exts: tuple[str, ...] | None, target_bytes: int, exclude_substrings: tuple[str, ...] = ()) -> bytes:
    buf = io.BytesIO()
    total = 0
    with tarfile.open(fileobj=buf, mode="w") as tf:
        for d in dirs:
            if not d.exists():
                continue
            for root, _subdirs, files in sorted(os.walk(d)):
                for fn in sorted(files):
                    p = Path(root) / fn
                    if p.is_symlink() or not p.is_file():
                        continue
                    sp = str(p)
                    if any(s in sp for s in exclude_substrings):
                        continue
                    if exts and not any(fn.endswith(e) for e in exts):
                        continue
                    try:
                        data = p.read_bytes()
                    except OSError:
                        continue
                    if not data:
                        continue
                    if total + len(data) > target_bytes and total >= int(target_bytes * 0.85):
                        break
                    ti = tarfile.TarInfo(name=sp.lstrip("/"))
                    ti.size = len(data)
                    tf.addfile(ti, io.BytesIO(data))
                    total += len(data)
                if total >= target_bytes:
                    break
            if total >= target_bytes:
                break
    return buf.getvalue()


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


def make_jsonl(seed: int, target_bytes: int, schema_tag: str) -> bytes:
    rng = random.Random(seed)
    nouns = ["sensor", "gateway", "relay", "worker", "ledger", "cache", "broker", "router", "queue", "index"]
    regions = ["eu-west-2", "eu-central-1", "us-east-1", "ap-northeast-1", "uk-south"]
    states = ["ok", "warn", "retry", "drain", "idle", "sync"]
    chunks = []
    n = 0
    i = 0
    while n < target_bytes:
        rec = (
            f'{{"id":"{schema_tag}-{i:07d}","ts":{1766000000 + i * 3},'
            f'"node":"{rng.choice(nouns)}-{rng.randint(10, 99)}",'
            f'"region":"{rng.choice(regions)}","state":"{rng.choice(states)}",'
            f'"lat_us":{rng.randint(120, 48500)},"bytes":{rng.randint(64, 65535)},'
            f'"tags":["v2","{rng.choice(nouns)}","shard-{rng.randint(0, 15)}"],'
            f'"digest":"{rng.getrandbits(64):016x}"}}\n'
        ).encode()
        chunks.append(rec)
        n += len(rec)
        i += 1
    return b"".join(chunks)[:target_bytes]


def make_stored_bytes(seed: int, n_bytes: int) -> bytes:
    rng = random.Random(seed)
    return rng.randbytes(n_bytes)


def make_fixed_block_gz(raw: bytes) -> bytes:
    # Build minimal valid RFC 1951 BTYPE=1 (fixed Huffman) stream using Python?
    # Simpler: compress repetitive ASCII at level=1? No, zlib may choose dynamic.
    # For fixed-Huffman member, emit an empty valid BFINAL=1,BTYPE=1,EOB=0 (2 bytes: 0x03 0x00)
    # or simple stored/dynamic mix!
    return wrap_gzip_raw_deflate(b"\x03\x00", b"")


def main() -> int:
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    v1 = json.loads(V1_SPLIT.read_text())
    v1_gz_shas = {m["gz_sha256"] for m in v1["corpora"].values()}
    v1_raw_shas = {m["raw_sha256"] for m in v1["corpora"].values()}

    specs: list[tuple[str, str, bytes, bytes, str]] = []

    def add(name: str, fn: str, raw: bytes, gz: bytes, desc: str) -> None:
        # Strict integrity check
        dec = gzip.decompress(gz)
        assert dec == raw, f"gzip roundtrip mismatch on {name}"
        gs = sha256_bytes(gz)
        rs = sha256_bytes(raw)
        assert gs not in v1_gz_shas, f"V1 GZ SHA COLLISION on {name}"
        assert rs not in v1_raw_shas, f"V1 RAW SHA COLLISION on {name}"
        (OUT_DIR / fn).write_bytes(gz)
        specs.append((name, fn, raw, gz, desc))
        print(f"  [{name:26s}] gz={len(gz):>9,} B  raw={len(raw):>10,} B  ratio={len(raw)/max(1,len(gz)):.2f}x")

    print("=== Building Fresh Unseen Validation Set v2 ===")
    docs_raw = collect_files([Path("/usr/share/doc"), Path("/usr/share/man")], (".txt", ".md", "README", "copyright", "changelog", ".1", ".3"), 12 * 1024 * 1024)
    add("val2-docs-12", "val2-docs-12.tar.gz", docs_raw, gz_wrap(docs_raw, 6), "disjoint system docs/man tar L6 ~12 MiB")

    py_raw = collect_files([Path("/usr/include"), Path("/opt/pyenv/versions/3.12.16/lib/python3.12")], (".h", ".py"), 10 * 1024 * 1024, exclude_substrings=("site-packages",))
    add("val2-pylib-10", "val2-pylib-10.tar.gz", py_raw, gz_wrap(py_raw, 6), "disjoint C headers & Python 3.12 stdlib tar L6 ~10 MiB")

    bin_raw = collect_files([Path("/usr/lib/x86_64-linux-gnu")], (".so", ".so.0", ".so.1", ".so.2", ".so.6"), 10 * 1024 * 1024, exclude_substrings=("libpython", "libssl", "libcrypto", "libc.so"))
    add("val2-bin-elf-10", "val2-bin-elf-10.tar.gz", bin_raw, gz_wrap(bin_raw, 6), "disjoint ELF shared libraries tar L6 ~10 MiB (6A extinction)")

    jsonl_raw = make_jsonl(2026122701, 16 * 1024 * 1024, "v2evt")
    add("val2-jsonl-16", "val2-jsonl-16.json.gz", jsonl_raw, gz_wrap(jsonl_raw, 6), "fresh synthetic telemetry JSONL L6 16 MiB (new seed/schema)")

    l1_raw = collect_files([Path("/usr/lib/python3"), Path("/usr/share/perl"), Path("/usr/share/locale")], None, 10 * 1024 * 1024)
    if len(l1_raw) < 6 * 1024 * 1024:
        l1_raw = make_jsonl(2026122702, 10 * 1024 * 1024, "l1log")
    add("val2-fast-l1-10", "val2-fast-l1-10.tar.gz", l1_raw, gz_wrap(l1_raw, 1), "fresh L1 fast deflate ~10 MiB")

    l9_raw = make_jsonl(2026122703, 14 * 1024 * 1024, "l9row")
    add("val2-dense-l9-10", "val2-dense-l9-10.json.gz", l9_raw, gz_wrap(l9_raw, 9), "fresh L9 dense deflate 14 MiB")

    stored_raw = make_stored_bytes(2026122704, 6 * 1024 * 1024)
    add("val2-stored-6", "val2-stored-6.gz", stored_raw, gz_wrap(stored_raw, 0), "fresh incompressible L0 stored blocks 6 MiB")

    # Single member mixing 3 MiB L0 stored + 3 MiB L6 dynamic blocks (BFINAL=0 on first, BFINAL=1 on second)
    st_part = make_stored_bytes(2026122705, 3 * 1024 * 1024)
    dy_part = make_jsonl(2026122706, 3 * 1024 * 1024, "mixdy")
    mixed_raw = st_part + dy_part
    # Build single deflate stream: zlib flush=Z_FULL_FLUSH between stored and dynamic chunks
    co = zlib.compressobj(0, zlib.DEFLATED, -15)
    d1 = co.compress(st_part) + co.flush(zlib.Z_FULL_FLUSH)
    co2 = zlib.compressobj(6, zlib.DEFLATED, -15)
    # Strip final bit? Better: use single compressobj with dynamic params? zlib.Z_SYNC_FLUSH + params!
    # Easiest exact single-member stored+dynamic: construct stored blocks manually with BFINAL=0, then append raw_deflate(dy_part, 6)!
    sb_out = bytearray()
    off = 0
    while off < len(st_part):
        take = min(65535, len(st_part) - off)
        sb_out.append(0x00)  # BFINAL=0, BTYPE=00
        sb_out.extend(take.to_bytes(2, "little"))
        sb_out.extend((take ^ 0xffff).to_bytes(2, "little"))
        sb_out.extend(st_part[off:off + take])
        off += take
    d_dyn = raw_deflate(dy_part, 6)
    mixed_gz = wrap_gzip_raw_deflate(bytes(sb_out) + d_dyn, mixed_raw)
    add("val2-mixed-stored-dyn-6", "val2-mixed-stored-dyn-6.gz", mixed_raw, mixed_gz, "single-member 3 MiB L0 stored + 3 MiB L6 dynamic")

    # Large multi-member (10 members incl. empty 0B, 1B, 17B, fixed-EOB, stored, and dynamic)
    mm_parts = [
        (b"", gz_wrap(b"", 6)),
        (b"Z", gz_wrap(b"Z", 6)),
        (b"header17bytes!!\n!", gz_wrap(b"header17bytes!!\n!", 6)),
        (b"", make_fixed_block_gz(b"")),
    ]
    for k in range(3):
        mr = make_jsonl(2026122710 + k, 2 * 1024 * 1024, f"mm{k}")
        mm_parts.append((mr, gz_wrap(mr, 6)))
    sr = make_stored_bytes(2026122720, 1024 * 1024)
    mm_parts.append((sr, gz_wrap(sr, 0)))
    for k in range(2):
        mr = make_jsonl(2026122730 + k, 512 * 1024, f"mt{k}")
        mm_parts.append((mr, gz_wrap(mr, 1)))
    mm_raw = b"".join(x[0] for x in mm_parts)
    mm_gz = b"".join(x[1] for x in mm_parts)
    add("val2-multimember-large", "val2-multimember-large.gz", mm_raw, mm_gz, "10-member concat incl. 0B, 1B, 17B, fixed, stored, dynamic (~8 MiB raw)")

    # Short bypass stream: C in [1 MiB, 2 MiB) so t=2 -> SplitDirect2t while t=4 -> Direct1t bypass!
    bypass_raw = make_stored_bytes(2026122740, 900 * 1024) + make_jsonl(2026122741, 4 * 1024 * 1024, "byp")
    bypass_gz = gz_wrap(bypass_raw, 6)
    assert 1024 * 1024 <= len(bypass_gz) < 2 * 1024 * 1024, f"bypass_gz={len(bypass_gz)} outside [1MiB, 2MiB)"
    add("val2-short-bypass-1500k", "val2-short-bypass-1500k.tar.gz", bypass_raw, bypass_gz, "compressed size in [1 MiB, 2 MiB) (t=2 SplitDirect, t=4 Direct1t bypass)")

    tiny_raw = make_jsonl(2026122750, 48 * 1024, "tiny48")
    add("val2-tiny-48k", "val2-tiny-48k.json.gz", tiny_raw, gz_wrap(tiny_raw, 6), "tiny single-block stream 48 KiB")

    sub32_raw = make_jsonl(2026122751, 16 * 1024, "sub16")
    add("val2-sub32k-16k", "val2-sub32k-16k.json.gz", sub32_raw, gz_wrap(sub32_raw, 6), "sub-window 16 KiB stream (tests master par_m0 <32 KiB rejection)")

    large_raw = make_jsonl(2026122760, 48 * 1024 * 1024, "lg48")
    add("val2-large-48m", "val2-large-48m.json.gz", large_raw, gz_wrap(large_raw, 6), "fresh large 48 MiB JSONL L6 stream for wall/drop/active-worker checks")

    payload = {
        "schema": "upigz-corpus-split-v2",
        "frozen_note": "Strictly unseen validation_v2 set. NEVER touched during fitting of frozen_primitive_prices_v2.json. Zero gz_sha256/raw_sha256 overlap with corpus_split.json.",
        "corpora_dir": str(OUT_DIR),
        "corpora": {
            name: {
                "filename": fn,
                "gz_bytes": len(gz),
                "gz_sha256": sha256_bytes(gz),
                "raw_bytes": len(raw),
                "raw_sha256": sha256_bytes(raw),
                "split": "validation_v2",
                "description": desc,
                "comp_ratio": round(len(raw) / max(1, len(gz)), 4),
            }
            for name, fn, raw, gz, desc in specs
        },
    }
    OUT_JSON.write_text(json.dumps(payload, indent=2) + "\n")
    print(f"FROZEN validation_v2 ({len(specs)} corpora, 0 overlap with v1) -> {OUT_JSON}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
