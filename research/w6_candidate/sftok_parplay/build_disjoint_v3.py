#!/usr/bin/env python3
"""Build brand-new disjoint-v3 validation suite in /home/antigravity/upigz-disjoint-v3/
and rigorously audit every corpus against ALL 45 prior corpora:
  cal (5) + dev (10) + v2 (13) + val1 (4) + disjoint1 (1) + disjoint2 (12)
plus pairwise within disjoint-v3, using exact SHA-256, truncation-tolerant
tar-member SHA-256 (0.000% required), and ~4 KiB Gear CDC (< 0.50% required).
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

OUT_DIR = Path("/home/antigravity/upigz-disjoint-v3")
OUT_JSON = Path("/home/antigravity/lmmx/upigz/research/w6_candidate/sftok_parplay/disjoint_v3_overlap_audit.json")

PRIOR_DIRS = [
    ("cal", Path("/home/antigravity/upigz-perf-corpora")),
    ("dev", Path("/home/antigravity/upigz-sftok-dev")),
    ("v2", Path("/home/antigravity/upigz-perf-corpora-v2")),
    ("val1", Path("/home/antigravity/upigz-perf-corpora-val1")),
    ("disjoint1", Path("/home/antigravity/upigz-perf-corpora-disjoint")),
    ("disjoint2", Path("/home/antigravity/upigz-disjoint-v2")),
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


def tar_from_dirs(
    roots: list[tuple[Path, str, tuple[str, ...] | None]],
    target_bytes: int,
    out_gz: Path,
    level: int = 6,
    max_file_bytes: int = 4 * 1024 * 1024,
    include_dist_packages: bool = False,
) -> tuple[int, int]:
    files = []
    for root, prefix, exts in roots:
        if not root.exists():
            continue
        for dp, dns, fns in os.walk(root):
            skip_dns = {"__pycache__"}
            if not include_dist_packages:
                skip_dns.update({"dist-packages", "site-packages"})
            dns[:] = sorted(d for d in dns if d not in skip_dns)
            for fn in sorted(fns):
                p = Path(dp) / fn
                if p.is_symlink() or not p.is_file():
                    continue
                if exts is not None and not any(fn.endswith(e) for e in exts):
                    continue
                files.append((p, root, prefix))

    buf = io.BytesIO()
    total = 0
    count = 0
    seen_real = set()
    with tarfile.open(fileobj=buf, mode="w", format=tarfile.USTAR_FORMAT) as tf:
        for p, root, prefix in files:
            if total >= target_bytes:
                break
            rp = p.resolve()
            if rp in seen_real:
                continue
            try:
                data = p.read_bytes()
            except Exception:
                continue
            if len(data) == 0 or len(data) > max_file_bytes:
                continue
            seen_real.add(rp)
            rel = str(p.relative_to(root)).lstrip("/")[:150]
            ti = tarfile.TarInfo(name=f"{prefix}/{rel}")
            ti.size = len(data)
            ti.mode = 0o644
            tf.addfile(ti, io.BytesIO(data))
            total += len(data)
            count += 1
    raw = buf.getvalue()
    write_gz(out_gz, raw, level=level)
    return len(raw), count


def xorshift64(state: list[int]) -> int:
    x = state[0]
    x ^= (x << 13) & 0xFFFFFFFFFFFFFFFF
    x ^= (x >> 7) & 0xFFFFFFFFFFFFFFFF
    x ^= (x << 17) & 0xFFFFFFFFFFFFFFFF
    state[0] = x
    return x


def gen_random_bytes(state: list[int], n: int, mask: int = 0xFF, or_bits: int = 0) -> bytes:
    # Fast deterministic PRNG bytes via SHA-256 counter expansion
    out = bytearray()
    ctr = 0
    seed_b = state[0].to_bytes(8, "little")
    while len(out) < n:
        h = hashlib.blake2b(seed_b + ctr.to_bytes(8, "little"), digest_size=64).digest()
        ctr += 1
        if mask == 0xFF and or_bits == 0:
            out.extend(h)
        else:
            out.extend((b & mask) | or_bits for b in h)
    state[0] = xorshift64(state)
    return bytes(out[:n])


def build_big_dyn_multiwave(out_gz: Path, seed: int) -> tuple[int, int]:
    """~56 MiB structured SQL/XML/CSV-like dynamic records targeting ~16-22 compressed MiB."""
    st = [seed]
    parts = []
    # Mix SQL INSERTs, XML events, and CSV metrics with fresh unique IDs, payloads, timestamps
    # so it compresses to ~16-20 MiB (16-20 chunks at cb=1M) with rich cross-window backrefs.
    target = 58 * 1024 * 1024
    total = 0
    i = 0
    tags = ["alpha", "bravo", "charlie", "delta", "echo", "foxtrot", "golf", "hotel"]
    regions = ["eu-west-2", "eu-central-1", "us-east-1", "us-west-2", "ap-northeast-1"]
    tables = ["ledger_entries", "session_events", "inventory_moves", "telemetry_spans"]
    while total < target:
        x = xorshift64(st)
        kind = i & 3
        if kind == 0:
            rec = (
                f"INSERT INTO {tables[(x>>3)&3]} (id,acct,region,ts,amount,note,chk) VALUES "
                f"({i*17 + (x&0xFFFF)},'AC-{x%999983:06d}','{regions[x%5]}',"
                f"'2026-12-{(x%28)+1:02d}T{(x>>8)%24:02d}:{(x>>14)%60:02d}:{(x>>20)%60:02d}.{(x>>26)%1000:03d}Z',"
                f"{((x>>11)%500000)/100:.2f},'{tags[(x>>5)&7]}-{x:016x}','{((x*0x9E3779B97F4A7C15)&0xFFFFFFFF):08x}');\n"
            )
        elif kind == 1:
            rec = (
                f'<evt seq="{i}" svc="{tags[x&7]}" reg="{regions[(x>>4)%5]}" code="{(x>>9)%600}" '
                f'lat_us="{(x>>15)%190000}" trace="{x:016x}-{((x>>1)^(x<<5))&0xFFFFFFFF:08x}">'
                f'msg={tags[(x>>2)&7]}_{x%777777}_{((x>>19)&0xFFFFFF):06x}</evt>\n'
            )
        elif kind == 2:
            rec = (
                f"{i},{1766900000+i},{regions[x%5]},{tables[(x>>6)&3]},{x%4096},"
                f"{((x>>12)%999999)/1000:.3f},{((x>>24)%888888):06d},{(x>>32)&0xFFFFFFFF:08x},OK\n"
            )
        else:
            rec = (
                f"STAT key={tags[(x>>1)&7]}.{regions[(x>>7)%5]}.{x%251} "
                f"val={(x>>13)%100000} p99={((x>>21)%50000)/10:.1f} host=node-{x%512:03d} tok={x:016x}\n"
            )
        b = rec.encode("ascii")
        parts.append(b)
        total += len(b)
        i += 1
    raw = b"".join(parts)
    write_gz(out_gz, raw, level=6)
    return len(raw), out_gz.stat().st_size


def build_barely_comp_12(out_gz: Path, seed: int) -> tuple[int, int]:
    """~14 MiB dynamic 6-bit/base64-like stream with sparse cross-window anchors
    so deflate emits dynamic Huffman blocks with >=40% literals that stay alive past 384 KiB.
    Stress-tests L2-lit false-trigger overhead!"""
    st = [seed]
    alpha = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
    # Create a 30 KiB seed pool repeated with heavy random mutation so matches at ~28-31 KiB
    # stay alive across the entire stream while literal share stays high (~50-75%).
    raw = bytearray()
    anchor_stride = 128
    anchors = [bytes(alpha[xorshift64(st) & 63] for _ in range(12)) for _ in range(32)]
    target = 14 * 1024 * 1024
    # Build ~28 KiB sliding base buffer of anchors + random base64
    idx = 0
    while len(raw) < target:
        # Insert 12-byte anchor every 128 bytes referencing ~28 KiB back (keeps symbolic ancestry alive!)
        if len(raw) >= 28_000 and (idx % anchor_stride == 0):
            # Reference a 12-byte slice from 28_000..29_000 bytes earlier to keep dist~28K alive
            back = 28_000 + (xorshift64(st) & 0x3FF)
            raw.extend(raw[-back:-back + 12])
        elif idx % anchor_stride == 0:
            raw.extend(anchors[xorshift64(st) & 31])
        else:
            x = xorshift64(st)
            # 16 random base64-like bytes per step
            for sh in range(0, 60, 6):
                raw.append(alpha[(x >> sh) & 63])
            x2 = xorshift64(st)
            for sh in range(0, 36, 6):
                raw.append(alpha[(x2 >> sh) & 63])
        idx += 1
    data = bytes(raw[:target])
    write_gz(out_gz, data, level=6)
    return len(data), out_gz.stat().st_size


def build_late_extinct_12(out_gz: Path, seed: int) -> tuple[int, int]:
    """~36 MiB stream (~6-8 compressed MiB) using Sync-flushed segments so speculative
    chunks stay alive past 384 KiB, hit a 96 KiB disjoint-alphabet dynamic literal-rich
    burst (lit_run < 32 KiB, no stored blocks), and then continue with 3 MiB of repetitive text."""
    st = [seed]
    parts = []
    # 6 macro-waves: each wave is ~4.5 MiB dynamic low-alpha (0x00..0x7F) with dist~28K
    # keeping ancestry alive, followed by a 96 KiB high-alpha (0x80..0xFF) literal-rich burst
    # with an 8-byte local repeat every 1024 B (so lit_run < 32K, triggers L2-lit cleanly!),
    # followed by 1.5 MiB repetitive JSON/CSV tail (decoded in 1-pass direct mode after L2-lit!).
    seed_pool = gen_random_bytes(st, 28_000, mask=0x7F, or_bits=0)
    tail_pat = b'{"wave_tail":"disjoint_v3_late_extinct_record","status":"ok","k":991}\n'
    defl = bytearray()
    raw_all = bytearray()
    comp = zlib.compressobj(6, zlib.DEFLATED, -15)

    for w in range(6):
        # Segment A: ~1.8 MiB dynamic low-alpha repeats (28 KiB period, ~1 mutation per 512 B)
        # Wait: make it ~600 KB - 1.1 MB compressed per wave so chunk boundaries land cleanly!
        seg_a = bytearray()
        for r in range(64):
            blk = bytearray(seed_pool)
            # Mutate ~200 bytes per 28 KiB so it compresses well enough to be ~150-300 KB per ~1.8 MiB
            # Wait: we want ~1.1 MB compressed per wave so each speculative chunk hits BOTH Seg A & Seg B!
            for _ in range(900):
                pos = xorshift64(st) % len(blk)
                blk[pos] = (blk[pos] ^ ((xorshift64(st) & 0x3F) + 1)) & 0x7F
            seg_a.extend(blk)
        # Segment B: 96 KiB high-alpha (0x80..0xFF) literal-rich dynamic burst
        seg_b = bytearray(gen_random_bytes(st, 96 * 1024, mask=0x7F, or_bits=0x80))
        for p in range(1024, len(seg_b) - 8, 1024):
            seg_b[p:p + 8] = seg_b[p - 64:p - 56]
        # Segment C: 2.5 MiB repetitive structured text (low-alpha, disjoint from seg_b!)
        seg_c = (tail_pat * ((2_560 * 1024 // len(tail_pat)) + 1))[:2_560 * 1024]
        for seg in (seg_a, seg_b, seg_c):
            raw_all.extend(seg)
            defl.extend(comp.compress(seg))
            defl.extend(comp.flush(zlib.Z_SYNC_FLUSH))

    defl.extend(comp.flush(zlib.Z_FINISH))
    # Wrap raw deflate in standard gzip container
    crc = zlib.crc32(raw_all) & 0xFFFFFFFF
    sz = len(raw_all) & 0xFFFFFFFF
    with open(out_gz, "wb") as f:
        f.write(b"\x1f\x8b\x08\x00\x00\x00\x00\x00\x00\x03")
        f.write(defl)
        f.write(crc.to_bytes(4, "little"))
        f.write(sz.to_bytes(4, "little"))
    return len(raw_all), out_gz.stat().st_size


def build_mixed_sd_10(out_gz: Path, seed: int) -> tuple[int, int]:
    """~12 MiB alternating stored (incompressible) and dynamic segments."""
    st = [seed]
    parts = []
    dyn_pat = b"DV3_MIXED_LOG host=web-44 region=eu-west action=query latency_ms=14 status=200\n"
    for i in range(12):
        if i % 2 == 0:
            # 700 KiB incompressible -> stored block
            parts.append(gen_random_bytes(st, 700 * 1024))
        else:
            # 1.2 MiB dynamic structured text
            chunk = bytearray()
            for j in range(16000):
                x = xorshift64(st)
                chunk.extend(f"DV3_MIX wave={i} row={j} id={x%999991:06d} val={x&0xFFFF} msg=ok_{j%17}\n".encode("ascii"))
            parts.append(bytes(chunk))
    raw = b"".join(parts)
    write_gz(out_gz, raw, level=6)
    return len(raw), out_gz.stat().st_size


def build_stored_8(out_gz: Path, seed: int) -> tuple[int, int]:
    st = [seed]
    raw = gen_random_bytes(st, 8 * 1024 * 1024)
    write_gz(out_gz, raw, level=0)
    return len(raw), out_gz.stat().st_size


def build_multimember_10(out_gz: Path, seed: int) -> tuple[int, int]:
    st = [seed]
    members = []
    total_raw = 0
    for m in range(6):
        if m % 3 == 0:
            raw = gen_random_bytes(st, 1_400_000)
            lvl = 0
        elif m % 3 == 1:
            raw = b"".join(
                f"MM3 m={m} k={k} code={(xorshift64(st)%999979):06d} label=item_{k%29}\n".encode("ascii")
                for k in range(36_000)
            )
            lvl = 6
        else:
            raw = b"".join(
                f'{{"mm":{m},"seq":{k},"v":"{xorshift64(st):016x}","tag":"t{k%13}"}}\n'.encode("ascii")
                for k in range(28_000)
            )
            lvl = 9
        buf = io.BytesIO()
        with gzip.GzipFile(filename="", mode="wb", fileobj=buf, compresslevel=lvl, mtime=0) as gz:
            gz.write(raw)
        members.append(buf.getvalue())
        total_raw += len(raw)
    out_gz.write_bytes(b"".join(members))
    return total_raw, out_gz.stat().st_size


def main():
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    specs = []

    print("=== Building disjoint-v3 corpora in /home/antigravity/upigz-disjoint-v3/ ===")
    builders = [
        ("dv3-i18n-10.tar.gz", "dynamic", lambda p: tar_from_dirs(
            [(Path("/usr/share/i18n"), "i18n", None)], 12 * 1024 * 1024, p, level=6)),
        ("dv3-pydist-12.tar.gz", "dynamic", lambda p: tar_from_dirs(
            [(Path("/usr/lib/python3/dist-packages"), "pydist", (".py",))], 12 * 1024 * 1024, p, level=6, include_dist_packages=True)),
        ("dv3-x11-terminfo-10.tar.gz", "dynamic", lambda p: tar_from_dirs(
            [(Path("/usr/share/X11"), "x11", None), (Path("/usr/share/terminfo"), "terminfo", None)], 10 * 1024 * 1024, p, level=6)),
        ("dv3-gradle-bin-14.tar.gz", "binary", lambda p: tar_from_dirs(
            [(Path("/usr/share/gradle-8.8/lib"), "gradle-lib", (".jar",))], 14 * 1024 * 1024, p, level=6)),
        ("dv3-locale-bin-12.tar.gz", "binary", lambda p: tar_from_dirs(
            [(Path("/usr/share/locale"), "locale", (".mo",))], 12 * 1024 * 1024, p, level=6)),
        ("dv3-gcc-12.tar.gz", "binary", lambda p: tar_from_dirs(
            [(Path("/usr/lib/gcc"), "gcc", (".o", ".a", ".so"))], 12 * 1024 * 1024, p, level=6)),
        ("dv3-big-dyn-multiwave.gz", "dynamic-multiwave", lambda p: build_big_dyn_multiwave(p, 0xD3202612290001)),
        ("dv3-barely-comp-12.gz", "barely-comp-dyn", lambda p: build_barely_comp_12(p, 0xD3202612290002)),
        ("dv3-late-extinct-12.gz", "late-extinct", lambda p: build_late_extinct_12(p, 0xD3202612290003)),
        ("dv3-mixed-sd-10.gz", "mixed-sd", lambda p: build_mixed_sd_10(p, 0xD3202612290004)),
        ("dv3-stored-8.gz", "stored", lambda p: build_stored_8(p, 0xD3202612290005)),
        ("dv3-multimember-10.gz", "multimember", lambda p: build_multimember_10(p, 0xD3202612290006)),
    ]

    for fn, cls, fn_build in builders:
        out_p = OUT_DIR / fn
        info = fn_build(out_p)
        subprocess.run(["gzip", "-t", str(out_p)], check=True)
        gz_bytes = out_p.stat().st_size
        print(f"  Built {fn:28s} class={cls:17s} gz={gz_bytes:10,d} info={info}")
        specs.append({"file": fn, "class": cls, "gz_bytes": gz_bytes})

    # Load all prior corpora (45 total)
    print("\n=== Indexing ALL prior corpora for overlap audit ===")
    prior_exact = {}
    prior_tar_hashes = {}  # hash -> list of (suite, file, name)
    prior_cdc_hashes = {}  # hash -> list of (suite, file)
    prior_count = 0
    for suite, dpath in PRIOR_DIRS:
        if not dpath.exists():
            continue
        gzs = sorted(p for p in dpath.iterdir() if p.is_file() and p.name.endswith(".gz"))
        for p in gzs:
            raw = decompress_gz(p)
            sha = hashlib.sha256(raw).hexdigest()
            label = f"{suite}/{p.name}"
            prior_exact[sha] = label
            is_tar, members = tar_member_hashes(raw)
            if is_tar:
                for mname, mh, _ in members:
                    prior_tar_hashes.setdefault(mh, []).append(label)
            for ch, _ in cdc_chunks(raw):
                prior_cdc_hashes.setdefault(ch, set()).add(label)
            prior_count += 1
    print(f"  Indexed {prior_count} prior corpora ({len(prior_tar_hashes):,} unique tar members, {len(prior_cdc_hashes):,} unique CDC chunks)")

    # Index disjoint-v3 corpora
    dv3_data = {}
    for sp in specs:
        p = OUT_DIR / sp["file"]
        raw = decompress_gz(p)
        sha = hashlib.sha256(raw).hexdigest()
        is_tar, members = tar_member_hashes(raw)
        cdc = cdc_chunks(raw)
        sp["raw_bytes"] = len(raw)
        sp["raw_sha256"] = sha
        sp["is_tar"] = is_tar
        sp["tar_members"] = len(members)
        sp["cdc_chunks"] = len(cdc)
        dv3_data[sp["file"]] = (sha, members, cdc, len(raw))

    print("\n=== Auditing disjoint-v3 vs ALL prior + pairwise within disjoint-v3 ===")
    audit_results = []
    for sp in specs:
        fn = sp["file"]
        sha, members, cdc, raw_len = dv3_data[fn]
        exact_hit = prior_exact.get(sha)

        # Prior tar-member overlap
        tar_ov_bytes = 0
        tar_total_bytes = sum(mlen for _, _, mlen in members)
        tar_hits = {}
        for _, mh, mlen in members:
            if mh in prior_tar_hashes:
                tar_ov_bytes += mlen
                for lbl in prior_tar_hashes[mh]:
                    tar_hits[lbl] = tar_hits.get(lbl, 0) + mlen
        tar_ov_pct = (tar_ov_bytes / tar_total_bytes * 100.0) if tar_total_bytes > 0 else 0.0

        # Prior CDC overlap
        cdc_ov_bytes = 0
        cdc_total_bytes = sum(clen for _, clen in cdc)
        cdc_hits = {}
        for ch, clen in cdc:
            if ch in prior_cdc_hashes:
                cdc_ov_bytes += clen
                for lbl in prior_cdc_hashes[ch]:
                    cdc_hits[lbl] = cdc_hits.get(lbl, 0) + clen
        cdc_ov_pct = (cdc_ov_bytes / cdc_total_bytes * 100.0) if cdc_total_bytes > 0 else 0.0

        # Pairwise within disjoint-v3
        pw_max_tar_pct = 0.0
        pw_max_tar_peer = None
        pw_max_cdc_pct = 0.0
        pw_max_cdc_peer = None
        for other_fn, (osha, omem, ocdc, _) in dv3_data.items():
            if other_fn == fn:
                continue
            if omem and members:
                oset = {mh for _, mh, _ in omem}
                ov = sum(mlen for _, mh, mlen in members if mh in oset)
                pct = ov / tar_total_bytes * 100.0
                if pct > pw_max_tar_pct:
                    pw_max_tar_pct = pct
                    pw_max_tar_peer = other_fn
            ocset = {ch for ch, _ in ocdc}
            cov = sum(clen for ch, clen in cdc if ch in ocset)
            cpct = cov / cdc_total_bytes * 100.0 if cdc_total_bytes > 0 else 0.0
            if cpct > pw_max_cdc_pct:
                pw_max_cdc_pct = cpct
                pw_max_cdc_peer = other_fn

        clean = (
            exact_hit is None
            and tar_ov_pct == 0.0
            and cdc_ov_pct < 0.50
            and pw_max_tar_pct == 0.0
            and pw_max_cdc_pct < 0.50
        )
        top_cdc = sorted(cdc_hits.items(), key=lambda kv: -kv[1])[:3]
        top_tar = sorted(tar_hits.items(), key=lambda kv: -kv[1])[:3]
        rec = {
            **sp,
            "prior_exact_match": exact_hit,
            "prior_tar_overlap_pct": round(tar_ov_pct, 4),
            "prior_tar_top_hits": [(k, round(v / max(tar_total_bytes, 1) * 100.0, 4)) for k, v in top_tar],
            "prior_cdc_overlap_pct": round(cdc_ov_pct, 4),
            "prior_cdc_top_hits": [(k, round(v / max(cdc_total_bytes, 1) * 100.0, 4)) for k, v in top_cdc],
            "pairwise_max_tar_overlap_pct": round(pw_max_tar_pct, 4),
            "pairwise_max_tar_peer": pw_max_tar_peer,
            "pairwise_max_cdc_overlap_pct": round(pw_max_cdc_pct, 4),
            "pairwise_max_cdc_peer": pw_max_cdc_peer,
            "status": "CLEAN" if clean else "EXCLUDED",
        }
        audit_results.append(rec)
        print(
            f"  {fn:28s} {rec['status']:8s} raw={raw_len:10,d} gz={sp['gz_bytes']:9,d} "
            f"tar_ov={tar_ov_pct:.3f}% cdc_ov={cdc_ov_pct:.3f}% pw_cdc={pw_max_cdc_pct:.3f}%"
            + (f" top={rec['prior_cdc_top_hits'][0]}" if top_cdc else "")
        )

    out = {
        "prior_corpora_indexed": prior_count,
        "prior_suites": [s for s, _ in PRIOR_DIRS],
        "cdc_params": {"mask": hex(CDC_MASK), "min": CDC_MIN, "max": CDC_MAX},
        "clean_count": sum(1 for r in audit_results if r["status"] == "CLEAN"),
        "total_count": len(audit_results),
        "corpora": audit_results,
    }
    OUT_JSON.write_text(json.dumps(out, indent=2), encoding="utf-8")
    print(f"\nWrote {OUT_JSON} ({out['clean_count']}/{out['total_count']} CLEAN)")


if __name__ == "__main__":
    main()
