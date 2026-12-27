#!/usr/bin/env python3
"""Independent calibration/holdout non-overlap audit:
1. Exact compressed and decompressed SHA-256 comparison (5 cal vs 17 unseen).
2. Tar-member SHA-256 overlap across calibration tarballs vs unseen tarballs.
3. Content-defined chunking (~4 KiB average rolling hash, min=1024, max=16384,
   mask=0xFFF) across all decompressed streams to detect shared substrings.
"""
import hashlib
import io
import json
import os
import subprocess
import tarfile

HERE = os.path.dirname(os.path.abspath(__file__))
CAL_DIR = "/home/antigravity/upigz-perf-corpora"
V2 = "/home/antigravity/upigz-perf-corpora-v2"
V1 = "/home/antigravity/upigz-perf-corpora-val1"

CAL = [
    ("cal_wd-2",     f"{CAL_DIR}/cal_wd-2.json.gz"),
    ("cg_binary-8",  f"{CAL_DIR}/cg_binary-8.tar.gz"),
    ("cg_source-8",  f"{CAL_DIR}/cg_source-8.tar.gz"),
    ("cg_wd-16",     f"{CAL_DIR}/cg_wd-16.json.gz"),
    ("source-small", f"{CAL_DIR}/source-small.tar.gz"),
]

UNSEEN = [
    ("val2-pylib-10",           f"{V2}/val2-pylib-10.tar.gz"),
    ("val2-docs-12",            f"{V2}/val2-docs-12.tar.gz"),
    ("val2-jsonl-16",           f"{V2}/val2-jsonl-16.json.gz"),
    ("val2-fast-l1-10",         f"{V2}/val2-fast-l1-10.tar.gz"),
    ("val2-dense-l9-10",        f"{V2}/val2-dense-l9-10.json.gz"),
    ("val2-stored-6",           f"{V2}/val2-stored-6.gz"),
    ("val2-mixed-stored-dyn-6", f"{V2}/val2-mixed-stored-dyn-6.gz"),
    ("val2-multimember-large",  f"{V2}/val2-multimember-large.gz"),
    ("val2-short-bypass-1500k", f"{V2}/val2-short-bypass-1500k.tar.gz"),
    ("val2-tiny-48k",           f"{V2}/val2-tiny-48k.json.gz"),
    ("val2-sub32k-16k",         f"{V2}/val2-sub32k-16k.json.gz"),
    ("val2-large-48m",          f"{V2}/val2-large-48m.json.gz"),
    ("val2-bin-elf-10",         f"{V2}/val2-bin-elf-10.tar.gz"),
    ("heldout-docs",            f"{V1}/heldout-docs.tar.gz"),
    ("heldout-elf-l9",          f"{V1}/heldout-elf-l9.tar.gz"),
    ("w3_binary",               f"{V1}/w3_binary.tar.gz"),
    ("w3_source",               f"{V1}/w3_source.tar.gz"),
]


def decompress(path):
    return subprocess.run(["gzip", "-dc", path], stdout=subprocess.PIPE, check=True).stdout


def sha256_bytes(b):
    return hashlib.sha256(b).hexdigest()


def tar_member_hashes(raw):
    """Parse tar headers sequentially, tolerating truncated trailing members
    (e.g., 8 MiB calibration prefixes like cg_source-8.tar.gz and cg_binary-8.tar.gz).
    """
    members = {}
    pos = 0
    n = len(raw)
    saw_header = False
    while pos + 512 <= n:
        hdr = raw[pos:pos + 512]
        if hdr == b"\x00" * 512:
            break
        # Validate ustar magic or octal size field
        sz_s = hdr[124:136].split(b"\x00", 1)[0].strip()
        try:
            sz = int(sz_s, 8) if sz_s else 0
        except ValueError:
            break
        name = hdr[:100].split(b"\x00", 1)[0].decode("latin1")
        prefix = hdr[345:500].split(b"\x00", 1)[0].decode("latin1")
        if prefix:
            name = prefix + "/" + name
        typeflag = hdr[156:157]
        saw_header = True
        pos += 512
        end = pos + sz
        if typeflag in (b"0", b"\x00") and sz > 0:
            if end <= n:
                data = raw[pos:end]
                members.setdefault(sha256_bytes(data), []).append((name, sz))
            else:
                members.setdefault(sha256_bytes(raw[pos:n]), []).append((name, n - pos))
        pos += ((sz + 511) // 512) * 512
    return members if saw_header else None


def cdc_chunks(data, min_sz=1024, max_sz=16384, mask=0xFFF):
    """Fast polynomial rolling-hash CDC using Rabin-style shift-add over 64-byte window.
    Implemented cleanly in Python with a byte-stepped Gear hash for speed.
    """
    # Deterministic Gear table (256 x 64-bit ints from SHA-256)
    table = [int.from_bytes(hashlib.sha256(bytes([i])).digest()[:8], "little") for i in range(256)]
    n = len(data)
    pos = 0
    chunks = []
    # Fast scan using Gear hash (no window array needed, ~1-2s per 50 MB in CPython? Let's keep fast via bytes)
    mv = memoryview(data)
    M = 0xFFFFFFFFFFFFFFFF
    while pos < n:
        end_min = min(pos + min_sz, n)
        end_max = min(pos + max_sz, n)
        cut = end_max
        h = 0
        for i in range(end_min, end_max):
            h = ((h << 1) + table[mv[i]]) & M
            if (h & mask) == 0:
                cut = i + 1
                break
        seg = mv[pos:cut]
        chunks.append((hashlib.blake2b(seg, digest_size=12).digest(), cut - pos))
        pos = cut
    return chunks


def main():
    cal_gz_sha = {}
    cal_raw_sha = {}
    cal_tar_members = {}  # hash -> list of (corpus, name, size)
    cal_cdc = set()

    for cname, cpath in CAL:
        gz = open(cpath, "rb").read()
        raw = decompress(cpath)
        cal_gz_sha[sha256_bytes(gz)] = cname
        cal_raw_sha[sha256_bytes(raw)] = cname
        if cpath.endswith(".tar.gz"):
            tm = tar_member_hashes(raw)
            if tm is not None:
                for h, lst in tm.items():
                    for nm, sz in lst:
                        cal_tar_members.setdefault(h, []).append((cname, nm, sz))
        for ch, _ in cdc_chunks(raw):
            cal_cdc.add(ch)
        print(f"indexed cal {cname:14s} raw={len(raw)} cdc_total={len(cal_cdc)}", flush=True)

    exact_gz_hits = []
    exact_raw_hits = []
    per_unseen = []
    for uname, upath in UNSEEN:
        gz = open(upath, "rb").read()
        raw = decompress(upath)
        gs = sha256_bytes(gz)
        rs = sha256_bytes(raw)
        if gs in cal_gz_sha:
            exact_gz_hits.append((uname, cal_gz_sha[gs]))
        if rs in cal_raw_sha:
            exact_raw_hits.append((uname, cal_raw_sha[rs]))

        # Tar member overlap
        tar_info = None
        if upath.endswith(".tar.gz"):
            tm = tar_member_hashes(raw)
            if tm is not None:
                total_files = sum(len(v) for v in tm.values())
                total_bytes = sum(sz for v in tm.values() for _, sz in v)
                shared_files = 0
                shared_bytes = 0
                shared_by_cal = {}
                sample = []
                for h, lst in tm.items():
                    if h in cal_tar_members:
                        c_hits = sorted({c for c, _, _ in cal_tar_members[h]})
                        for nm, sz in lst:
                            shared_files += 1
                            shared_bytes += sz
                            for c in c_hits:
                                shared_by_cal[c] = shared_by_cal.get(c, 0) + sz
                            if len(sample) < 5:
                                sample.append({"file": nm, "bytes": sz, "cal": c_hits})
                tar_info = {
                    "total_files": total_files,
                    "total_bytes": total_bytes,
                    "shared_files": shared_files,
                    "shared_bytes": shared_bytes,
                    "shared_byte_pct": round(shared_bytes / total_bytes * 100.0, 3) if total_bytes else 0.0,
                    "shared_bytes_by_cal": shared_by_cal,
                    "sample": sample,
                }

        # CDC chunk overlap (for val2-large-48m or any huge file, still fast enough)
        chunks = cdc_chunks(raw)
        tot_b = sum(sz for _, sz in chunks)
        ov_b = sum(sz for h, sz in chunks if h in cal_cdc)
        ov_cnt = sum(1 for h, _ in chunks if h in cal_cdc)
        rec = {
            "corpus": uname,
            "raw_bytes": len(raw),
            "cdc_chunks": len(chunks),
            "cdc_overlap_chunks": ov_cnt,
            "cdc_overlap_bytes": ov_b,
            "cdc_overlap_pct": round(ov_b / tot_b * 100.0, 3) if tot_b else 0.0,
            "tar_member_overlap": tar_info,
        }
        per_unseen.append(rec)
        tp = f"tar={tar_info['shared_byte_pct']:.2f}% ({tar_info['shared_files']}/{tar_info['total_files']})" if tar_info else "non-tar"
        print(f"unseen {uname:24s} cdc={rec['cdc_overlap_pct']:6.3f}% {tp}", flush=True)

    out = {
        "exact_compressed_sha256_hits": exact_gz_hits,
        "exact_decompressed_sha256_hits": exact_raw_hits,
        "cal_cdc_unique_chunks": len(cal_cdc),
        "per_unseen": per_unseen,
    }
    with open(f"{HERE}/overlap.json", "w") as f:
        json.dump(out, f, indent=2)
    print(f"wrote {HERE}/overlap.json")


if __name__ == "__main__":
    main()
