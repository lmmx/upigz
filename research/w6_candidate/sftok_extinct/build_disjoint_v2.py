#!/usr/bin/env python3
"""Build brand-new disjoint-v2 validation suite in /home/antigravity/upigz-disjoint-v2/
and rigorously audit every corpus against ALL prior calibration (5), dev (8),
and holdout (16) corpora using exact SHA-256, truncation-tolerant tar-member
SHA-256 (0.000% required), and ~4 KiB Gear CDC (< 0.50% required).
"""

import gzip
import hashlib
import io
import json
import os
import subprocess
import tarfile
import zlib
from pathlib import Path

OUT_DIR = Path("/home/antigravity/upigz-disjoint-v2")
OUT_JSON = Path("/home/antigravity/lmmx/upigz/research/w6_candidate/sftok_extinct/disjoint_v2_overlap_audit.json")

PRIOR_DIRS = [
    ("cal", Path("/home/antigravity/upigz-perf-corpora")),
    ("dev", Path("/home/antigravity/upigz-sftok-dev")),
    ("v2", Path("/home/antigravity/upigz-perf-corpora-v2")),
    ("val1", Path("/home/antigravity/upigz-perf-corpora-val1")),
    ("disjoint1", Path("/home/antigravity/upigz-perf-corpora-disjoint")),
]


def build_gear_table() -> list[int]:
    s = 0x243F_6A88_85A3_08D3
    tbl = []
    for _ in range(256):
        s ^= (s << 13) & 0xFFFFFFFFFFFFFFFF
        s ^= (s >> 7) & 0xFFFFFFFFFFFFFFFF
        s ^= (s << 17) & 0xFFFFFFFFFFFFFFFF
        tbl.append(s)
    return tbl


GEAR = build_gear_table()
CDC_MASK = 0xFFF  # ~4 KiB average chunk
CDC_MIN = 1024
CDC_MAX = 16384


def cdc_chunks(data: bytes) -> list[tuple[bytes, int]]:
    n = len(data)
    if n == 0:
        return []
    out = []
    start = 0
    mask = CDC_MASK
    gear = GEAR
    while start < n:
        end_min = min(start + CDC_MIN, n)
        end_max = min(start + CDC_MAX, n)
        cut = end_max
        fp = 0
        for b in data[max(start, end_min - 64):end_min]:
            fp = ((fp << 1) + gear[b]) & 0xFFFFFFFFFFFFFFFF
        for i in range(end_min, end_max):
            fp = ((fp << 1) + gear[data[i]]) & 0xFFFFFFFFFFFFFFFF
            if (fp & mask) == 0:
                cut = i + 1
                break
        chunk = data[start:cut]
        out.append((hashlib.sha256(chunk).digest()[:12], len(chunk)))
        start = cut
    return out


def tar_member_hashes(data: bytes) -> tuple[bool, list[tuple[str, bytes, int]]]:
    members = []
    off = 0
    n = len(data)
    if n < 512:
        return False, []
    blk0 = data[:512]
    if blk0[257:263] not in (b"ustar\x00", b"ustar "):
        return False, []
    while off + 512 <= n:
        hdr = data[off:off + 512]
        if hdr == b"\x00" * 512:
            break
        try:
            stored = int(hdr[148:156].rstrip(b"\x00 ").decode("ascii"), 8)
            chk_hdr = hdr[:148] + b"        " + hdr[156:]
            if sum(chk_hdr) != stored:
                break
            size_field = hdr[124:136].rstrip(b"\x00 ")
            size = int(size_field.decode("ascii"), 8) if size_field else 0
            typeflag = hdr[156:157]
            name = hdr[:100].split(b"\x00", 1)[0].decode("utf-8", "replace")
            prefix = hdr[345:500].split(b"\x00", 1)[0].decode("utf-8", "replace")
            full_name = f"{prefix}/{name}" if prefix else name
        except Exception:
            break
        off += 512
        payload_end = min(off + size, n)
        payload = data[off:payload_end]
        if typeflag in (b"0", b"\x00") and size > 0 and len(payload) > 0:
            members.append((full_name, hashlib.sha256(payload).digest()[:12], len(payload)))
        off += ((size + 511) // 512) * 512
        if off > n:
            break
    return len(members) > 0, members


def decompress_gz(path: Path) -> bytes:
    return subprocess.run(["gzip", "-dc", str(path)], capture_output=True, check=True).stdout


def write_gz(out_path: Path, raw: bytes, level: int = 6) -> None:
    with open(out_path, "wb") as f:
        with gzip.GzipFile(filename="", mode="wb", fileobj=f, compresslevel=level, mtime=0) as gz:
            gz.write(raw)


def tar_from_dir(root: Path, prefix: str, target_bytes: int, exts: tuple[str, ...] | None = None,
                 skip_set: set[Path] | None = None, out_gz: Path | None = None, level: int = 6,
                 gunzip_members: bool = False, max_file_bytes: int = 6 * 1024 * 1024) -> tuple[int, int, set[Path]]:
    files = []
    for dp, dns, fns in os.walk(root):
        dns[:] = sorted(d for d in dns if d not in ("__pycache__", "dist-packages", "site-packages"))
        for fn in sorted(fns):
            p = Path(dp) / fn
            if p.is_symlink() or not p.is_file():
                continue
            rp = p.resolve()
            if skip_set and rp in skip_set:
                continue
            if exts is not None and not any(fn.endswith(e) for e in exts):
                continue
            files.append((p, rp))
    files.sort(key=lambda x: str(x[0].relative_to(root)))

    buf = io.BytesIO()
    used = set()
    total = 0
    count = 0
    with tarfile.open(fileobj=buf, mode="w", format=tarfile.USTAR_FORMAT) as tf:
        for p, rp in files:
            if total >= target_bytes:
                break
            try:
                data = p.read_bytes()
                if gunzip_members and p.name.endswith(".gz"):
                    data = gzip.decompress(data)
            except Exception:
                continue
            if len(data) == 0:
                continue
            # Cap giant single files so tars stay diverse
            if len(data) > max_file_bytes:
                continue
            rel = str(p.relative_to(root)).lstrip("/")[:150]
            if gunzip_members and rel.endswith(".gz"):
                rel = rel[:-3]
            ti = tarfile.TarInfo(name=f"{prefix}/{rel}")
            ti.size = len(data)
            ti.mtime = 0
            ti.uid = 0
            ti.gid = 0
            ti.mode = 0o644
            tf.addfile(ti, io.BytesIO(data))
            used.add(rp)
            total += len(data)
            count += 1
    raw = buf.getvalue()
    if out_gz is not None:
        write_gz(out_gz, raw, level=level)
        print(f"  BUILT {out_gz.name:28s} files={count:4d} raw={len(raw):10d} gz={out_gz.stat().st_size:10d}")
    return count, len(raw), used


class XorShift64:
    def __init__(self, seed: int):
        self.s = seed & 0xFFFFFFFFFFFFFFFF

    def next_u64(self) -> int:
        s = self.s
        s ^= (s << 13) & 0xFFFFFFFFFFFFFFFF
        s ^= (s >> 7) & 0xFFFFFFFFFFFFFFFF
        s ^= (s << 17) & 0xFFFFFFFFFFFFFFFF
        self.s = s
        return s

    def rand_bytes(self, n: int) -> bytes:
        # Fast deterministic pseudorandom bytes via repeated sha256 counter blocks or u64 chunks
        out = bytearray()
        while len(out) < n:
            out.extend(self.next_u64().to_bytes(8, "little"))
        return bytes(out[:n])


def gzip_wrap_deflate(deflate_body: bytes, raw: bytes) -> bytes:
    hdr = b"\x1f\x8b\x08\x00\x00\x00\x00\x00\x00\x03"
    crc = zlib.crc32(raw) & 0xFFFFFFFF
    sz = len(raw) & 0xFFFFFFFF
    return hdr + deflate_body + crc.to_bytes(4, "little") + sz.to_bytes(4, "little")


def deflate_stored_blocks(data: bytes, bfinal: bool) -> bytes:
    out = bytearray()
    pos = 0
    n = len(data)
    while pos < n or (n == 0 and pos == 0):
        chunk = data[pos:pos + 65535]
        pos += len(chunk)
        last = 1 if (bfinal and pos >= n) else 0
        out.append(last)
        ln = len(chunk)
        out.extend(ln.to_bytes(2, "little"))
        out.extend((ln ^ 0xFFFF).to_bytes(2, "little"))
        out.extend(chunk)
        if n == 0:
            break
    return bytes(out)


def build_synthetic_mixed_sd(out_gz: Path) -> None:
    """Alternating stored (>=64K and <32K) + dynamic blocks with fresh seed 0xF202_0001."""
    rng = XorShift64(0xF202_0001_AABB_CCDD)
    raw_parts = []
    defl_parts = []
    seq = [
        ("dyn", 1_600_000),
        ("stored", 24_000),   # < 32 KiB stored block (must NOT extinguish alone)
        ("dyn", 1_200_000),
        ("stored", 128_000),  # >= 32 KiB stored block (must extinguish!)
        ("dyn", 1_800_000),
        ("stored", 96_000),
        ("dyn", 1_800_000),
        ("stored", 20_000),
        ("dyn", 1_600_000),
        ("stored", 192_000),
        ("dyn", 1_800_000),
    ]
    for idx, (kind, sz) in enumerate(seq):
        bfinal = idx == len(seq) - 1
        if kind == "stored":
            blk = rng.rand_bytes(sz)
            raw_parts.append(blk)
            defl_parts.append(deflate_stored_blocks(blk, bfinal))
        else:
            # Structured telemetry records with moderate compressibility & unique IDs
            buf = bytearray()
            rec = 0
            while len(buf) < sz:
                v = rng.next_u64()
                line = f"dv2seq={idx} id={rec:07d} ts={1760000000 + rec} tag=svc{v % 23:02d} h={v:016x} msg=telemetry_payload_alpha_{rec % 97:02d}\n"
                buf.extend(line.encode("ascii"))
                rec += 1
            blk = bytes(buf[:sz])
            raw_parts.append(blk)
            co = zlib.compressobj(level=6, method=zlib.DEFLATED, wbits=-15)
            d = co.compress(blk) + co.flush(zlib.Z_FINISH if bfinal else zlib.Z_FULL_FLUSH)
            defl_parts.append(d)
    raw = b"".join(raw_parts)
    gz = gzip_wrap_deflate(b"".join(defl_parts), raw)
    out_gz.write_bytes(gz)
    print(f"  BUILT {out_gz.name:28s} raw={len(raw):10d} gz={len(gz):10d}")


def build_synthetic_stored(out_gz: Path) -> None:
    rng = XorShift64(0xF202_0002_1122_3344)
    raw = rng.rand_bytes(8 * 1024 * 1024)
    gz = gzip_wrap_deflate(deflate_stored_blocks(raw, True), raw)
    out_gz.write_bytes(gz)
    print(f"  BUILT {out_gz.name:28s} raw={len(raw):10d} gz={len(gz):10d}")


def build_synthetic_multimember(out_gz: Path) -> None:
    rng = XorShift64(0xF202_0003_5566_7788)
    members = []
    # 6 heterogeneous members: structured text, stored random, short (<32K), binary-like, yaml-like, mixed
    for m_idx, (kind, sz) in enumerate([
        ("text", 2_500_000),
        ("stored", 2_000_000),
        ("short", 18_000),
        ("binlike", 2_500_000),
        ("yaml", 2_500_000),
        ("text", 1_200_000),
    ]):
        if kind == "stored":
            raw = rng.rand_bytes(sz)
            members.append(gzip_wrap_deflate(deflate_stored_blocks(raw, True), raw))
        elif kind == "binlike":
            raw = bytearray()
            while len(raw) < sz:
                # 75% random bytes + 25% short repeated stubs (high entropy, fast extinction)
                if (rng.next_u64() & 3) == 0:
                    raw.extend((rng.next_u64() & 0xFFFF).to_bytes(2, "little") * 6)
                else:
                    raw.extend(rng.next_u64().to_bytes(8, "little"))
            raw = bytes(raw[:sz])
            buf = io.BytesIO()
            with gzip.GzipFile(filename="", mode="wb", fileobj=buf, compresslevel=6, mtime=0) as g:
                g.write(raw)
            members.append(buf.getvalue())
        else:
            raw = bytearray()
            k = 0
            while len(raw) < sz:
                v = rng.next_u64()
                if kind == "yaml":
                    s = f"- member: {m_idx}\n  row: {k}\n  code: k{v % 51:02d}\n  val: {v % 99991}\n  digest: {v:016x}\n"
                else:
                    s = f"dv2_mm={m_idx} row={k:06d} ch={v % 19} hex={v:016x} payload=distinct_member_stream\n"
                raw.extend(s.encode("ascii"))
                k += 1
            raw = bytes(raw[:sz])
            buf = io.BytesIO()
            with gzip.GzipFile(filename="", mode="wb", fileobj=buf, compresslevel=6, mtime=0) as g:
                g.write(raw)
            members.append(buf.getvalue())
    data = b"".join(members)
    out_gz.write_bytes(data)
    print(f"  BUILT {out_gz.name:28s} members=6 gz={len(data):10d}")


def build_synthetic_multiwave_dyn(out_gz: Path) -> None:
    """Large dynamic stream (~22-26 MiB gz, ~50 MiB raw) producing ~22-26 cb=1M chunks
    so probe384k_sel triggers MULTIPLE interior waiting_rf_window stalls at t=4 and t=10!
    Uses fresh deterministic seed 0xF202_0004 and semi-compressible records with long-lived dynamic ancestry.
    """
    rng = XorShift64(0xF202_0004_99AA_BBCC)
    raw = bytearray()
    target = 48 * 1024 * 1024
    # Build a dictionary of 1024 distinct tokens for realistic code/log/JSON match distances < 32K
    dict_toks = [f"tok_{i:04d}_{rng.next_u64():08x}".encode("ascii") for i in range(1024)]
    i = 0
    # Mix ~60% dictionary tokens/JSON syntax (long-lived dynamic matches) + ~40% hex entropy (~2:1 gz ratio -> ~24 MB gz!)
    while len(raw) < target:
        v = rng.next_u64()
        t1 = dict_toks[v & 1023]
        t2 = dict_toks[(v >> 10) & 1023]
        h = (v >> 20)
        # Keep every line unique with realistic JSON structure and moderate random field so it compresses ~2:1
        raw.extend(b'{"e":')
        raw.extend(t1)
        raw.extend(b',"r":')
        raw.extend(t2)
        raw.extend(b',"x":"')
        raw.extend(rng.next_u64().to_bytes(8, "little").hex().encode("ascii"))
        raw.extend(rng.next_u64().to_bytes(8, "little").hex().encode("ascii"))
        raw.extend(f'","n":{i}}}\n'.encode("ascii"))
        i += 1
    raw_b = bytes(raw[:target])
    write_gz(out_gz, raw_b, level=6)
    print(f"  BUILT {out_gz.name:28s} raw={len(raw_b):10d} gz={out_gz.stat().st_size:10d}")


def build_all() -> list[tuple[str, Path]]:
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    built = []
    print("=== Building disjoint-v2 corpora ===")

    # 1. vim runtime text/scripts
    p = OUT_DIR / "dv2-vim-10.tar.gz"
    tar_from_dir(Path("/usr/share/vim"), "vim", 10 * 1024 * 1024, exts=(".vim", ".txt"), out_gz=p, level=6)
    built.append(("dv2-vim-10", p))

    # 2. man pages (decompressed roff text)
    p = OUT_DIR / "dv2-man-10.tar.gz"
    tar_from_dir(Path("/usr/share/man"), "man", 10 * 1024 * 1024, exts=(".gz",), out_gz=p, level=6, gunzip_members=True)
    built.append(("dv2-man-10", p))

    # 3. perl library source
    p = OUT_DIR / "dv2-perl-10.tar.gz"
    tar_from_dir(Path("/usr/share/perl"), "perl", 10 * 1024 * 1024, exts=(".pm", ".pl", ".pod"), out_gz=p, level=6)
    built.append(("dv2-perl-10", p))

    # 4. cmake modules
    p = OUT_DIR / "dv2-cmake-10.tar.gz"
    tar_from_dir(Path("/usr/share/cmake-3.28"), "cmake", 10 * 1024 * 1024, exts=(".cmake", ".rst"), out_gz=p, level=6)
    built.append(("dv2-cmake-10", p))

    # 5. nmap scripts & data
    p = OUT_DIR / "dv2-nmap-10.tar.gz"
    tar_from_dir(Path("/usr/share/nmap"), "nmap", 10 * 1024 * 1024, out_gz=p, level=6)
    built.append(("dv2-nmap-10", p))

    # 6. llvm-18 ELF binaries (l6) — record used paths
    p = OUT_DIR / "dv2-llvm-elf-16.tar.gz"
    _, _, used_llvm = tar_from_dir(Path("/usr/lib/llvm-18/bin"), "llvm18", 16 * 1024 * 1024, exts=None, out_gz=p, level=6, max_file_bytes=35 * 1024 * 1024)
    built.append(("dv2-llvm-elf-16", p))

    # 7. llvm-18 disjoint slice (l9) — strictly skip used_llvm
    p = OUT_DIR / "dv2-llvm-elf-l9-12.tar.gz"
    tar_from_dir(Path("/usr/lib/llvm-18/bin"), "llvm18b", 12 * 1024 * 1024, exts=None, skip_set=used_llvm, out_gz=p, level=9, max_file_bytes=35 * 1024 * 1024)
    built.append(("dv2-llvm-elf-l9-12", p))

    # 8. fonts binary modality
    p = OUT_DIR / "dv2-fonts-12.tar.gz"
    tar_from_dir(Path("/usr/share/fonts"), "fonts", 12 * 1024 * 1024, exts=(".ttf", ".otf", ".pfb", ".pcf"), out_gz=p, level=6)
    built.append(("dv2-fonts-12", p))

    # 9. synthetic mixed stored/dynamic (<32K + >=32K)
    p = OUT_DIR / "dv2-mixed-sd-10.gz"
    build_synthetic_mixed_sd(p)
    built.append(("dv2-mixed-sd-10", p))

    # 10. synthetic stored-only
    p = OUT_DIR / "dv2-stored-8.gz"
    build_synthetic_stored(p)
    built.append(("dv2-stored-8", p))

    # 11. synthetic multi-member (6 heterogeneous members)
    p = OUT_DIR / "dv2-multimember-10.gz"
    build_synthetic_multimember(p)
    built.append(("dv2-multimember-10", p))

    # 12. synthetic large multi-wave dynamic (~22-26 MB gz -> ~22-26 chunks at cb=1M!)
    p = OUT_DIR / "dv2-big-dyn-multiwave.gz"
    build_synthetic_multiwave_dyn(p)
    built.append(("dv2-big-dyn-multiwave", p))

    return built


def main():
    built = build_all()

    # Load ALL prior corpora (5 cal + 8 dev + 13 v2 + 4 val1 + 1 disjoint1 = 31 files)
    prior_shas = {}
    prior_tar_hashes = set()
    prior_cdc_hashes = set()
    prior_info = {}
    print("\n=== Indexing ALL prior corpora ===")
    for group, d in PRIOR_DIRS:
        for p in sorted(d.glob("*.gz")):
            raw = decompress_gz(p)
            sha = hashlib.sha256(raw).hexdigest()
            key = f"{group}/{p.name}"
            prior_shas[sha] = key
            is_tar, mems = tar_member_hashes(raw)
            for _, h, _ in mems:
                prior_tar_hashes.add(h)
            chunks = cdc_chunks(raw)
            for h, _ in chunks:
                prior_cdc_hashes.add(h)
            prior_info[key] = {
                "raw_bytes": len(raw),
                "gz_bytes": p.stat().st_size,
                "sha256": sha,
                "tar_members": len(mems),
                "cdc_chunks": len(chunks),
            }
            print(f"  PRIOR {key:42s} raw={len(raw):10d} mems={len(mems):4d} cdc={len(chunks):5d}")

    audit = {
        "prior_count": len(prior_info),
        "prior_tar_unique_hashes": len(prior_tar_hashes),
        "prior_cdc_unique_hashes": len(prior_cdc_hashes),
        "prior": prior_info,
        "disjoint_v2": {},
    }

    print("\n=== Auditing disjoint-v2 vs ALL prior corpora (AND pairwise within disjoint-v2) ===")
    seen_shas = dict(prior_shas)
    seen_tar = set(prior_tar_hashes)
    seen_cdc = set(prior_cdc_hashes)
    clean_count = 0
    excl_count = 0
    for name, p in built:
        # Also verify gzip -t
        subprocess.run(["gzip", "-t", str(p)], check=True)
        raw = decompress_gz(p)
        sha = hashlib.sha256(raw).hexdigest()
        exact_match = seen_shas.get(sha)
        is_tar, mems = tar_member_hashes(raw)
        tar_total_b = sum(sz for _, _, sz in mems)
        tar_ov_mems = [(nm, sz) for nm, h, sz in mems if h in seen_tar]
        tar_ov_b = sum(sz for _, sz in tar_ov_mems)
        tar_ov_pct = (tar_ov_b / tar_total_b * 100.0) if tar_total_b else 0.0

        chunks = cdc_chunks(raw)
        cdc_total_b = sum(sz for _, sz in chunks)
        cdc_ov_b = sum(sz for h, sz in chunks if h in seen_cdc)
        cdc_ov_pct = (cdc_ov_b / cdc_total_b * 100.0) if cdc_total_b else 0.0

        status = "CLEAN"
        if exact_match is not None or tar_ov_pct > 0.0 or cdc_ov_pct >= 0.5:
            status = "EXCLUDED_OVERLAP"
            excl_count += 1
        else:
            clean_count += 1

        # Add clean corpus to seen sets to guarantee mutual pairwise disjointness too!
        seen_shas[sha] = f"dv2/{p.name}"
        for _, h, _ in mems:
            seen_tar.add(h)
        for h, _ in chunks:
            seen_cdc.add(h)

        audit["disjoint_v2"][name] = {
            "path": str(p),
            "gz_bytes": p.stat().st_size,
            "raw_bytes": len(raw),
            "sha256": sha,
            "exact_match": exact_match,
            "is_tar": is_tar,
            "tar_members": len(mems),
            "tar_overlap_members": len(tar_ov_mems),
            "tar_overlap_bytes": tar_ov_b,
            "tar_overlap_pct": tar_ov_pct,
            "cdc_chunks": len(chunks),
            "cdc_overlap_bytes": cdc_ov_b,
            "cdc_overlap_pct": cdc_ov_pct,
            "status": status,
        }
        print(
            f"  {status:16s} {name:24s} raw={len(raw):10d} gz={p.stat().st_size:10d} "
            f"tar_ov={len(tar_ov_mems):3d}/{len(mems):4d} ({tar_ov_pct:6.3f}%) "
            f"cdc_ov={cdc_ov_pct:6.3f}%"
        )

    audit["summary"] = {"total": len(built), "clean": clean_count, "excluded": excl_count}
    with open(OUT_JSON, "w", encoding="utf-8") as f:
        json.dump(audit, f, indent=2)
    print(f"\nWrote {OUT_JSON}: total={len(built)} clean={clean_count} excluded={excl_count}")


if __name__ == "__main__":
    main()
