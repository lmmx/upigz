#!/usr/bin/env python3
"""Build disjoint-py312-10.tar.gz (strictly /usr/lib/python3.12/**/*.py) and audit all 18 holdout candidates against the 5 calibration corpora."""

import gzip
import hashlib
import io
import json
import os
import subprocess
import tarfile
from pathlib import Path

CAL_DIR = Path("/home/antigravity/upigz-perf-corpora")
V2_DIR = Path("/home/antigravity/upigz-perf-corpora-v2")
VAL1_DIR = Path("/home/antigravity/upigz-perf-corpora-val1")
DISJOINT_DIR = Path("/home/antigravity/upigz-perf-corpora-disjoint")
OUT_JSON = Path("/home/antigravity/lmmx/upigz/research/w6_candidate/sftok_graft/disjoint_overlap_audit.json")

TARGET_RAW_BYTES = 10 * 1024 * 1024  # ~10 MiB


def build_gear_table() -> list[int]:
    # Deterministic xorshift64 table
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
    """Fast ~4 KiB Gear CDC returning list of (sha256_digest_8, length)."""
    n = len(data)
    if n == 0:
        return []
    out = []
    start = 0
    fp = 0
    mask = CDC_MASK
    gear = GEAR
    # Only scan between start+CDC_MIN and min(start+CDC_MAX, n)
    while start < n:
        end_min = min(start + CDC_MIN, n)
        end_max = min(start + CDC_MAX, n)
        cut = end_max
        fp = 0
        # Seed hash on last 64 bytes before end_min to keep fast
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
    """Truncation-tolerant sequential tar-member reader. Returns (is_tar, [(name, sha12, size)])."""
    members = []
    off = 0
    n = len(data)
    if n < 512:
        return False, []
    # Quick ustar/magic check or valid octal checksum on first block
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


def build_disjoint_py312() -> Path:
    DISJOINT_DIR.mkdir(parents=True, exist_ok=True)
    out_gz = DISJOINT_DIR / "disjoint-py312-10.tar.gz"
    src_root = Path("/usr/lib/python3.12")
    files = []
    for dirpath, dirnames, filenames in os.walk(src_root):
        dp = Path(dirpath)
        # Explicitly exclude __pycache__, site-packages, dist-packages
        dirnames[:] = sorted(
            d for d in dirnames
            if d not in ("__pycache__", "site-packages", "dist-packages", "test", "tests")
        )
        for fn in sorted(filenames):
            if fn.endswith(".py"):
                p = dp / fn
                if p.is_file() and not p.is_symlink():
                    # Double check never under /usr/include
                    rp = str(p.resolve())
                    if "/usr/include" in rp or "site-packages" in rp or "dist-packages" in rp or "__pycache__" in rp:
                        continue
                    files.append((p, p.stat().st_size))
    # Sort deterministically by relative path
    files.sort(key=lambda x: str(x[0].relative_to(src_root)))

    buf = io.BytesIO()
    total_added = 0
    file_count = 0
    with tarfile.open(fileobj=buf, mode="w", format=tarfile.USTAR_FORMAT) as tf:
        for p, sz in files:
            if total_added >= TARGET_RAW_BYTES:
                break
            data = p.read_bytes()
            rel = str(p.relative_to(src_root))
            ti = tarfile.TarInfo(name=f"py312/{rel}")
            ti.size = len(data)
            ti.mtime = 0
            ti.uid = 0
            ti.gid = 0
            ti.mode = 0o644
            tf.addfile(ti, io.BytesIO(data))
            total_added += len(data)
            file_count += 1

    tar_bytes = buf.getvalue()
    # Compress deterministically with gzip -6
    with open(out_gz, "wb") as f:
        with gzip.GzipFile(filename="", mode="wb", fileobj=f, compresslevel=6, mtime=0) as gz:
            gz.write(tar_bytes)
    print(f"Built {out_gz}: files={file_count} py_bytes={total_added} tar_bytes={len(tar_bytes)} gz_bytes={out_gz.stat().st_size}")
    return out_gz


def main():
    disjoint_py = build_disjoint_py312()

    # Load all 5 calibration corpora
    cal_shas = {}
    cal_tar_hashes = set()
    cal_tar_files = {}
    cal_cdc_hashes = set()
    cal_info = {}
    for p in sorted(CAL_DIR.glob("*.gz")):
        raw = decompress_gz(p)
        sha = hashlib.sha256(raw).hexdigest()
        cal_shas[sha] = p.name
        is_tar, mems = tar_member_hashes(raw)
        for nm, h, sz in mems:
            cal_tar_hashes.add(h)
            cal_tar_files[h] = f"{p.name}:{nm}"
        chunks = cdc_chunks(raw)
        for h, _ in chunks:
            cal_cdc_hashes.add(h)
        cal_info[p.name] = {
            "gz_bytes": p.stat().st_size,
            "raw_bytes": len(raw),
            "sha256": sha,
            "is_tar": is_tar,
            "tar_members": len(mems),
            "cdc_chunks": len(chunks),
        }
        print(f"  CAL {p.name:28s} raw={len(raw):10d} is_tar={is_tar} mems={len(mems):4d} cdc={len(chunks):5d}")

    # Audit all 18 holdout candidates
    candidates = []
    for p in sorted(V2_DIR.glob("*.gz")):
        candidates.append((p.name.replace(".tar.gz", "").replace(".json.gz", "").replace(".gz", ""), p))
    for p in sorted(VAL1_DIR.glob("*.gz")):
        candidates.append((p.name.replace(".tar.gz", "").replace(".json.gz", "").replace(".gz", ""), p))
    candidates.append(("disjoint-py312-10", disjoint_py))

    audit = {
        "calibration": cal_info,
        "cal_tar_unique_hashes": len(cal_tar_hashes),
        "cal_cdc_unique_hashes": len(cal_cdc_hashes),
        "holdouts": {},
    }

    print("\n=== Overlap Audit (vs all 5 calibration corpora) ===")
    clean_count = 0
    excl_count = 0
    for name, p in candidates:
        raw = decompress_gz(p)
        sha = hashlib.sha256(raw).hexdigest()
        exact_match = cal_shas.get(sha)
        is_tar, mems = tar_member_hashes(raw)
        tar_total_b = sum(sz for _, _, sz in mems)
        tar_ov_mems = [(nm, sz) for nm, h, sz in mems if h in cal_tar_hashes]
        tar_ov_b = sum(sz for _, sz in tar_ov_mems)
        tar_ov_pct = (tar_ov_b / tar_total_b * 100.0) if tar_total_b else 0.0

        chunks = cdc_chunks(raw)
        cdc_total_b = sum(sz for _, sz in chunks)
        cdc_ov_b = sum(sz for h, sz in chunks if h in cal_cdc_hashes)
        cdc_ov_pct = (cdc_ov_b / cdc_total_b * 100.0) if cdc_total_b else 0.0

        # Also check exact byte-for-byte overlap against disjoint-py312-10 vs cal
        status = "CLEAN"
        if exact_match is not None or tar_ov_pct > 0.0 or cdc_ov_pct >= 0.5:
            status = "EXCLUDED_OVERLAP"
            excl_count += 1
        else:
            clean_count += 1

        audit["holdouts"][name] = {
            "path": str(p),
            "gz_bytes": p.stat().st_size,
            "raw_bytes": len(raw),
            "sha256": sha,
            "exact_cal_match": exact_match,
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
            f"  {status:16s} {name:26s} raw={len(raw):10d} "
            f"tar_ov={len(tar_ov_mems):3d}/{len(mems):4d} ({tar_ov_pct:6.3f}%) "
            f"cdc_ov={cdc_ov_pct:6.3f}%"
        )

    audit["summary"] = {"total": len(candidates), "clean": clean_count, "excluded": excl_count}
    with open(OUT_JSON, "w", encoding="utf-8") as f:
        json.dump(audit, f, indent=2)
    print(f"\nWrote {OUT_JSON}: total={len(candidates)} clean={clean_count} excluded={excl_count}")

    # Assertions matching plan
    assert audit["holdouts"]["val2-pylib-10"]["status"] == "EXCLUDED_OVERLAP"
    assert audit["holdouts"]["w3_source"]["status"] == "EXCLUDED_OVERLAP"
    assert audit["holdouts"]["disjoint-py312-10"]["status"] == "CLEAN"
    assert clean_count == 16, f"expected 16 clean holdouts, got {clean_count}"
    assert excl_count == 2, f"expected 2 excluded holdouts, got {excl_count}"
    print("OVERLAP_AUDIT_PASS: 16/16 disjoint CLEAN, 2/2 known overlaps EXCLUDED")


if __name__ == "__main__":
    main()
