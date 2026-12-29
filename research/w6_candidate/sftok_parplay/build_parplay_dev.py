#!/usr/bin/env python3
"""Build two targeted dev corpora in /home/antigravity/upigz-sftok-dev/:
1. dev_late_extinct.gz (~12 MiB raw, seed 0xD109_0001): sharp vocabulary switches
   every ~750-950 KiB so dynamic chunks extinguish LATE past Probe384k's ~445.8 KiB
   horizon (with extinct_stored == 0).
2. dev_dyn_20ch.gz (~48 MiB raw, ~18-20 MiB gz -> ~18-20 cb=1M chunks, seed 0xD109_0002):
   long-lived dynamic structured records stressing multi-wave dependency depth at t=4,10.
"""

import gzip
import subprocess
from pathlib import Path

OUT_DIR = Path("/home/antigravity/upigz-sftok-dev")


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


def write_gz(path: Path, raw: bytes, level: int = 6) -> None:
    with open(path, "wb") as f:
        with gzip.GzipFile(filename="", mode="wb", fileobj=f, compresslevel=level, mtime=0) as gz:
            gz.write(raw)
    subprocess.run(["gzip", "-t", str(path)], check=True)
    print(f"BUILT {path.name:24s} raw={len(raw):10d} gz={path.stat().st_size:10d} (gzip -t PASS)")


def build_dev_late_extinct() -> Path:
    """Create ~12 MiB raw where each ~1 MiB chunk starts with ~800 KiB of repetitive
    structured records (keeps dynamic ancestry alive past 445.8 KiB!) followed by
    ~250 KiB of high-entropy hex/bytes that extinguishes dynamic ancestry cleanly
    without any stored blocks (extinct_stored == 0).
    """
    rng = XorShift64(0xD109_0001_CAFE_1234)
    raw = bytearray()
    n_segs = 12
    for seg in range(n_segs):
        # Phase A: ~900 KiB compressible structured text with ~20K-byte repeating template
        # (keeps matches pointing back across 32 KiB window, alive past 446 KiB!).
        base_dict = [f"seg{seg:02d}_sym_{j:03d}_{rng.next_u64():08x}".encode("ascii") for j in range(128)]
        seg_a = bytearray()
        k = 0
        while len(seg_a) < 920_000:
            v = rng.next_u64()
            seg_a.extend(b"REC ")
            seg_a.extend(base_dict[v & 127])
            seg_a.extend(b" ")
            seg_a.extend(base_dict[(v >> 7) & 127])
            seg_a.extend(f" id={k:06d} f={v % 997:03d}\n".encode("ascii"))
            k += 1
        raw.extend(seg_a[:920_000])
        # Phase B: ~128 KiB semi-random bytes (compressible enough for dynamic block,
        # mostly literals -> kills all back-references > 32 KiB -> late dynamic extinction!)
        seg_b = bytearray()
        while len(seg_b) < 130_000:
            v = rng.next_u64()
            # 128-symbol alphabet -> gzip keeps it in dynamic Huffman, mostly literals!
            seg_b.extend(bytes((v >> (8 * i)) & 0x7F for i in range(8)))
        raw.extend(seg_b[:130_000])
    # Notice: ~920K compresses to ~280K, ~130K compresses to ~115K -> total ~4.7 MB gz (~5 cb=1M chunks).
    # Double segments to reach ~10 MB gz / ~24 MB raw so multiple speculative chunks hit late extinction!
    raw2 = bytearray()
    for seg in range(24):
        base_dict = [f"s{seg:02d}k{j:03d}_{rng.next_u64():08x}".encode("ascii") for j in range(64)]
        seg_a = bytearray()
        k = 0
        # 2.5 MiB compressible (~0.65 MiB gz -> crosses 446 KiB raw easily while staying dynamic!)
        while len(seg_a) < 1_600_000:
            v = rng.next_u64()
            seg_a.extend(base_dict[v & 63])
            seg_a.extend(b":")
            seg_a.extend(base_dict[(v >> 6) & 63])
            seg_a.extend(f"={k:05d};\n".encode("ascii"))
            k += 1
        raw2.extend(seg_a[:1_600_000])
        # 120 KiB literal-heavy dynamic burst to extinguish window cleanly!
        seg_b = bytearray()
        while len(seg_b) < 120_000:
            v = rng.next_u64()
            seg_b.extend(bytes((v >> (8 * i)) & 0x7F for i in range(8)))
        raw2.extend(seg_b[:120_000])
    out = OUT_DIR / "dev_late_extinct.gz"
    write_gz(out, bytes(raw2), level=6)
    return out


def build_dev_dyn_20ch() -> Path:
    """~48 MiB raw -> ~18-20 MiB gz (~18-20 cb=1M chunks) of long-lived dynamic records."""
    rng = XorShift64(0xD109_0002_FEED_5678)
    raw = bytearray()
    target = 48 * 1024 * 1024
    toks = [f"d20_{i:04d}_{rng.next_u64():08x}".encode("ascii") for i in range(1024)]
    i = 0
    while len(raw) < target:
        v = rng.next_u64()
        t1 = toks[v & 1023]
        t2 = toks[(v >> 10) & 1023]
        raw.extend(b'{"a":')
        raw.extend(t1)
        raw.extend(b',"b":')
        raw.extend(t2)
        raw.extend(b',"h":"')
        raw.extend(rng.next_u64().to_bytes(8, "little").hex().encode("ascii"))
        raw.extend(rng.next_u64().to_bytes(8, "little").hex().encode("ascii"))
        raw.extend(f'","i":{i}}}\n'.encode("ascii"))
        i += 1
    out = OUT_DIR / "dev_dyn_20ch.gz"
    write_gz(out, bytes(raw[:target]), level=6)
    return out


def main():
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    build_dev_late_extinct()
    build_dev_dyn_20ch()


if __name__ == "__main__":
    main()
