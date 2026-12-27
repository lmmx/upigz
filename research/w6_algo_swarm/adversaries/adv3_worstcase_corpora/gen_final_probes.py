#!/usr/bin/env python3
"""Generate 3 final surgical probes:
  1. adv1h_utf8_42free_compact.gz: 44-free valid UTF-8 JSON (ALL 212 legal UTF-8 bytes in every 32K!)
     whose compact schema collapses |activeDom| < 128 -> < 42 -> <= 12 at L6!
  2. adv4m_engage_then_bin256.gz: 100% pure ASCII fast-collapsing for 1.2 MiB per chunk
     (so Palette-Direct engages with K~20 in 0x80..0x94) then slams into dense 256B binary!
  3. adv4n_fixed_compact.gz: 100% Fixed-block (BTYPE=01) pure ASCII collapsing <128 by 192 KiB!
"""
import os, zlib, random
from gen_adversarial import write_gz_raw_deflate, compress_single_member, make_utf8_42free_tokens, gen_dense_bin256_nonextinct

OUT_DIR = os.path.dirname(os.path.abspath(__file__))
SYNTH_DIR = os.path.join(OUT_DIR, "synthetic")


def gen_compact_ascii(target_bytes: int, seed: int = 950) -> bytes:
    """Compact 10-byte persistent template -> |activeDom| collapses to <=16 within 192-384 KiB at L6!"""
    rng = random.Random(seed)
    alpha = "abcdefghijklmnopqrstuvwxyz0123456789"
    out = bytearray()
    qid = 10000
    blk = 0
    while len(out) < target_bytes:
        blk += 1
        # Fresh 32K topic with unique 4-char tag so ZERO payload bytes survive > 48 KiB!
        tag = f"{blk:04x}"
        loc = [tag + "".join(rng.choices(alpha, k=14)) for _ in range(8)]
        end_b = min(target_bytes, len(out) + 40 * 1024)
        while len(out) < end_b:
            qid += 1
            w = rng.choice(loc)
            nonce = f"{rng.getrandbits(24):06x}"
            # ONLY `{"k":"` (6B) + `","v":"` (7B) + `"}\n` (3B) = 16 persistent schema bytes!
            rec = f'{{"k":"{w}","v":"{nonce}"}}\n'.encode("ascii")
            out.extend(rec)
    return bytes(out[:target_bytes])


def gen_compact_utf8_42free(target_bytes: int, seed: int = 951) -> bytes:
    """Exact 44-free valid UTF-8 (all 212 legal UTF-8 bytes every 16 KiB!) with compact 14B schema -> K drops <42 AND <=16!"""
    rng = random.Random(seed)
    dense_tokens = make_utf8_42free_tokens()
    all_asc = "".join(chr(c) for c in range(0x20, 0x7F) if chr(c) not in '"\\')
    cjk = [chr(c) for c in range(0x4E00, 0x6200)]
    out = bytearray()
    qid = 10000
    tok_cur = 0
    blk = 0
    while len(out) < target_bytes:
        blk += 1
        # Per-40K local CJK words (non-overlapping across blocks!)
        loc_cjk = ["".join(rng.choices(cjk, k=6)) for _ in range(8)]
        end_b = min(target_bytes, len(out) + 40 * 1024)
        while len(out) < end_b:
            qid += 1
            w = rng.choice(loc_cjk)
            # Unique shuffled UTF-8 byte-coverage tail (zero repeated n-grams across blocks!)
            sl = list(dense_tokens[tok_cur : tok_cur + 28])
            tok_cur += 28
            if tok_cur >= len(dense_tokens):
                tok_cur = 0
            rng.shuffle(sl)
            u_str = "".join(sl)
            if qid % 12 == 0:
                al = list(all_asc)
                rng.shuffle(al)
                u_str += "".join(al) + "\t\r"
            # Compact 12-byte schema -> |activeDom| collapses below 42 AND below 16!
            rec = f'{{"w":"{w}","u":"{u_str}"}}\n'.encode("utf-8")
            out.extend(rec)
    return bytes(out[:target_bytes])


def main():
    r1h = gen_compact_utf8_42free(12 * 1024 * 1024, seed=951)
    m1 = write_gz_raw_deflate(os.path.join(SYNTH_DIR, "adv1h_utf8_42free_compact.gz"), r1h, compress_single_member(r1h, 6))
    m1_l1 = write_gz_raw_deflate(os.path.join(SYNTH_DIR, "adv1i_utf8_42free_l1.gz"), r1h, compress_single_member(r1h, 1))

    # 4m: Alternating 1.2 MiB compact ASCII (PD engages at ~128K!) + 1.2 MiB dense 256B binary (collision storm!)
    buf_4m = bytearray()
    for i in range(4):
        buf_4m.extend(gen_compact_ascii(1200 * 1024, seed=960 + i * 2))
        buf_4m.extend(gen_dense_bin256_nonextinct(1200 * 1024, 12, 1024, seed=961 + i * 2))
    m4m = write_gz_raw_deflate(os.path.join(SYNTH_DIR, "adv4m_engage_then_bin256.gz"), bytes(buf_4m), compress_single_member(bytes(buf_4m), 6))

    # 4n: 100% Fixed-block compact ASCII
    r4n = gen_compact_ascii(10 * 1024 * 1024, seed=970)
    cf = zlib.compressobj(6, zlib.DEFLATED, -15, 8, zlib.Z_FIXED)
    m4n = write_gz_raw_deflate(os.path.join(SYNTH_DIR, "adv4n_fixed_compact.gz"), r4n, cf.compress(r4n) + cf.flush(zlib.Z_FINISH))

    # 4o: Incremental 1-new-byte-per-36k on compact ASCII (guarantees PD engages BEFORE storm hits!)
    base = gen_compact_ascii(8 * 1024 * 1024, seed=980)
    c = zlib.compressobj(6, zlib.DEFLATED, -15)
    raw_p, def_p = [], []
    pos = 0
    pref = 2400 * 1024
    raw_p.append(base[:pref]); def_p.append(c.compress(base[:pref]) + c.flush(zlib.Z_SYNC_FLUSH))
    pos = pref
    for step in range(120):
        nb = 0x80 + (step % 120)
        ch = bytearray(base[pos : pos + 36 * 1024])
        pos += 36 * 1024
        ch[16] = nb; ch[len(ch)//2] = nb; ch[-32] = nb
        raw_p.append(bytes(ch))
        def_p.append(c.compress(bytes(ch)) + c.flush(zlib.Z_FINISH if step == 119 else zlib.Z_SYNC_FLUSH))
    m4o = write_gz_raw_deflate(os.path.join(SYNTH_DIR, "adv4o_compact_storm_36k.gz"), b"".join(raw_p), b"".join(def_p))

    for m in (m1, m1_l1, m4m, m4n, m4o):
        print(f"{m['name']:<32} raw={m['raw_bytes']/1048576:5.2f}M gz={m['gz_bytes']/1048576:5.2f}M ratio={m['ratio']:5.2f} uniq={m['unique_bytes']:3d} free={m['free_bytes']:3d} minW32F={m['min_win32k_free']:3d}")


if __name__ == "__main__":
    main()
