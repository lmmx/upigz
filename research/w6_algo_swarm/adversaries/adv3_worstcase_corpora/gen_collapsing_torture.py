#!/usr/bin/env python3
"""
Fast-Collapsing Torture Suite (matches real cg_wd-16 DOM_DECAY curve: K drops 4000 -> 80 -> 35 -> 12!)
Specifically engineered so Palette-Direct GUARANTEED engages at ~96-192 KiB, directly stress-testing:
  1. adv1g_utf8_collapse_42free.gz:  44-free valid UTF-8 where |activeDom| drops <128, <42, AND <16!
  2. adv4g_storm_36k.gz:             Engages PD with K~30-50 in 0x80..0xB0, then +1 colliding byte / 36 KiB!
  3. adv4h_storm_8k.gz:              Engages PD with K~30-50 in 0x80..0xB0, then +1 colliding byte / 8 KiB (inv1 thrash bomb!)
  4. adv4i_fixed_collapse.gz:        100% Fixed blocks (BTYPE=01) pure ASCII collapsing to K~25!
  5. adv4j_dyn_fix_collapse.gz:      Alternating 192K Dynamic + 16K Fixed pure ASCII collapsing to K~25!
  6. adv4k_stored_coll_collapse.gz:  ASCII Dynamic collapsing to K~25 + 64B colliding stored block every 48 KiB!
  7. adv4l_ascii_then_bin_collapse.gz: Each chunk starts 384 KiB fast-collapsing ASCII then switches to dense 256B binary!
  8. adv5g_collapse_l1.gz / adv5h_collapse_l9.gz: Fast-collapsing ASCII JSON at L1 vs L9!
"""

import os
import zlib
import random
from gen_adversarial import write_gz_raw_deflate, compress_single_member, make_utf8_42free_tokens, gen_dense_bin256_nonextinct

OUT_DIR = os.path.dirname(os.path.abspath(__file__))
SYNTH_DIR = os.path.join(OUT_DIR, "synthetic")
os.makedirs(SYNTH_DIR, exist_ok=True)


def gen_fast_collapse_ascii(target_bytes: int, seed: int = 901) -> bytes:
    """
    Matches cg_wd-16's exact activeDom decay curve (4000 -> 80 -> 40 -> 15 -> 10):
    - Every record has a compact 28-byte persistent JSON template (`{"id":,"v":,"d":""}\n` + `"item"`)
      so ~15-40 unique structural markers survive indefinitely (6A = 0.0%!).
    - Every 32 KiB uses completely fresh random alphanumeric payload strings (high entropy inside
      the value field so zlib NEVER cross-matches payload strings > 32 KiB back!).
    """
    rng = random.Random(seed)
    alpha = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789"
    out = bytearray()
    qid = 100000
    block_id = 0
    while len(out) < target_bytes:
        block_id += 1
        # Fresh local dictionary of only 12 short words unique to this 48 KiB slice
        prefix = f"{block_id:04x}"
        loc = [prefix + "".join(rng.choices(alpha, k=10)) for _ in range(12)]
        end_b = min(target_bytes, len(out) + 48 * 1024)
        while len(out) < end_b:
            qid += 1
            w1, w2 = rng.choice(loc), rng.choice(loc)
            # Small unique nonce prevents long cross-window accidental matches while keeping ~4x ratio!
            nonce = f"{rng.getrandbits(24):06x}"
            rec = f'{{"type":"item","id":"Q{qid}","k":"{w1}","v":"{w2}:{nonce}"}}\n'.encode("ascii")
            out.extend(rec)
    return bytes(out[:target_bytes])


def gen_fast_collapse_utf8_42free(target_bytes: int, seed: int = 902) -> bytes:
    """
    Exact 43-44 free-byte valid UTF-8 JSON whose |activeDom| decays <128 -> <42 -> <16!
    Uses fresh per-48KiB multilingual vocabulary + unique shuffled UTF-8 byte-coverage strings
    (so ALL 212 legal UTF-8 bytes occur in every 16 KiB without creating long cross-window matches!).
    """
    rng = random.Random(seed)
    dense_tokens = make_utf8_42free_tokens()
    all_asc = "".join(chr(c) for c in range(0x20, 0x7F) if chr(c) not in '"\\')
    cjk = [chr(c) for c in range(0x4E00, 0x5E00, 2)]
    cyr = [chr(c) for c in range(0x0410, 0x044F)]
    ara = [chr(c) for c in range(0x0621, 0x064A)]
    emo = [chr(c) for c in range(0x1F300, 0x1F64F)]

    out = bytearray()
    qid = 500000
    tok_cur = 0
    block_id = 0
    while len(out) < target_bytes:
        block_id += 1
        loc_cjk = ["".join(rng.choices(cjk, k=5)) for _ in range(10)]
        loc_cyr = ["".join(rng.choices(cyr, k=7)) for _ in range(10)]
        loc_ara = ["".join(rng.choices(ara, k=6)) for _ in range(10)]
        loc_emo = ["".join(rng.choices(emo, k=3)) for _ in range(6)]
        end_b = min(target_bytes, len(out) + 48 * 1024)
        while len(out) < end_b:
            qid += 1
            s1, s2, s3, s4 = rng.choice(loc_cjk), rng.choice(loc_cyr), rng.choice(loc_ara), rng.choice(loc_emo)
            # Inject shuffled 24-char UTF-8 coverage slice every 2nd record (covers all 115 hi bytes every ~12 KiB!)
            u_part = ""
            if qid % 2 == 0:
                sl = list(dense_tokens[tok_cur : tok_cur + 28])
                tok_cur += 28
                if tok_cur >= len(dense_tokens):
                    tok_cur = 0
                rng.shuffle(sl)
                u_part = "".join(sl)
            if qid % 16 == 0:
                al = list(all_asc)
                rng.shuffle(al)
                u_part += "".join(al) + "\t\r"
            rec = f'{{"type":"item","id":"Q{qid}","ja":"{s1}","ru":"{s2}","ar":"{s3}","em":"{s4}","u":"{u_part}"}}\n'.encode("utf-8")
            out.extend(rec)
    return bytes(out[:target_bytes])


def gen_storm_collapse(step_bytes: int, n_steps: int, seed: int) -> tuple:
    """
    2.5 MiB pure fast-collapsing ASCII (Chunk 0 + ~800 KiB pure ASCII prefix of Chunk 1 -> PD engages
    with K ~ 15..35 in 0x80..0xA5!), THEN every `step_bytes` introduces 1 NEW colliding byte
    (0x80, 0x81, ..., 0xF7) inside a forced dynamic block (Z_SYNC_FLUSH preserving 32K window)!
    """
    base = gen_fast_collapse_ascii(2600 * 1024 + step_bytes * n_steps + 65536, seed=seed)
    c = zlib.compressobj(6, zlib.DEFLATED, -15)
    raw_parts = []
    def_parts = []
    pos = 0
    pref = 2600 * 1024
    seg = base[pos : pos + pref]
    pos += pref
    raw_parts.append(seg)
    def_parts.append(c.compress(seg) + c.flush(zlib.Z_SYNC_FLUSH))

    for step in range(n_steps):
        # Rotate through 0x80..0xF7 (120 bytes) so every step collides with an active palette code!
        # Wait: specifically target 0x80..0x9F first (the exact active palette codes!) and then higher!
        new_b = 0x80 + (step % 120)
        chunk = bytearray(base[pos : pos + step_bytes])
        pos += step_bytes
        chunk[16] = new_b
        if len(chunk) > 256:
            chunk[len(chunk) // 2] = new_b
            chunk[len(chunk) - 32] = new_b
        seg_b = bytes(chunk)
        raw_parts.append(seg_b)
        is_last = (step == n_steps - 1)
        def_parts.append(c.compress(seg_b) + c.flush(zlib.Z_FINISH if is_last else zlib.Z_SYNC_FLUSH))
    return b"".join(raw_parts), b"".join(def_parts)


def gen_dyn_fix_collapse(target_bytes: int, seed: int = 905) -> tuple:
    raw_all = gen_fast_collapse_ascii(target_bytes, seed=seed)
    raw_parts = []
    def_parts = []
    pos = 0
    step = 0
    while pos < len(raw_all):
        is_fixed = (step >= 2 and step % 2 == 1)
        seg_len = 16384 if is_fixed else 196608
        end = min(len(raw_all), pos + seg_len)
        seg = raw_all[pos:end]
        zdict = raw_all[max(0, pos - 32768) : pos]
        strat = zlib.Z_FIXED if is_fixed else zlib.Z_DEFAULT_STRATEGY
        c = zlib.compressobj(6, zlib.DEFLATED, -15, 8, strat, zdict)
        is_last = (end == len(raw_all))
        def_parts.append(c.compress(seg) + c.flush(zlib.Z_FINISH if is_last else zlib.Z_SYNC_FLUSH))
        raw_parts.append(seg)
        pos = end
        step += 1
    return b"".join(raw_parts), b"".join(def_parts)


def gen_stored_coll_collapse(target_bytes: int, seed: int = 906) -> tuple:
    raw_all = gen_fast_collapse_ascii(target_bytes, seed=seed)
    raw_parts = []
    def_parts = []
    pos = 0
    step = 0
    while pos < len(raw_all):
        is_stored = (step >= 4 and step % 2 == 1)
        if is_stored:
            cb = 0x80 + ((step // 2) % 32)
            seg = (bytes([cb] * 4) + b'{"stored":"collision_probe_block_64_bytes_exact_padding_1234"}')[:64]
            c = zlib.compressobj(0, zlib.DEFLATED, -15)
            def_parts.append(c.compress(seg) + c.flush(zlib.Z_SYNC_FLUSH))
            raw_parts.append(seg)
        else:
            seg_len = 98304
            end = min(len(raw_all), pos + seg_len)
            seg = raw_all[pos:end]
            prev = b"".join(raw_parts[-4:])[-32768:]
            c = zlib.compressobj(6, zlib.DEFLATED, -15, 8, zlib.Z_DEFAULT_STRATEGY, prev)
            is_last = (end == len(raw_all))
            def_parts.append(c.compress(seg) + c.flush(zlib.Z_FINISH if is_last else zlib.Z_SYNC_FLUSH))
            raw_parts.append(seg)
            pos = end
        step += 1
    return b"".join(raw_parts), b"".join(def_parts)


def gen_ascii_then_bin_collapse(target_bytes: int, seed: int = 907) -> bytes:
    """Alternates 768 KiB fast-collapsing ASCII (PD engages!) + 1.25 MiB dense 256B non-extinct binary!"""
    out = bytearray()
    idx = 0
    while len(out) < target_bytes:
        a = min(768 * 1024, target_bytes - len(out))
        out.extend(gen_fast_collapse_ascii(a, seed=seed + idx * 10))
        b = min(1280 * 1024, target_bytes - len(out))
        if b > 0:
            out.extend(gen_dense_bin256_nonextinct(b, 12, 1024, seed=seed + idx * 10 + 1))
        idx += 1
    return bytes(out[:target_bytes])


def main():
    res = []
    r1g = gen_fast_collapse_utf8_42free(12 * 1024 * 1024, seed=902)
    res.append(write_gz_raw_deflate(os.path.join(SYNTH_DIR, "adv1g_utf8_collapse_42free.gz"), r1g, compress_single_member(r1g, 6)))

    r4g, d4g = gen_storm_collapse(36 * 1024, 150, seed=903)
    res.append(write_gz_raw_deflate(os.path.join(SYNTH_DIR, "adv4g_storm_36k.gz"), r4g, d4g))

    r4h, d4h = gen_storm_collapse(8 * 1024, 500, seed=904)
    res.append(write_gz_raw_deflate(os.path.join(SYNTH_DIR, "adv4h_storm_8k.gz"), r4h, d4h))

    r4i = gen_fast_collapse_ascii(10 * 1024 * 1024, seed=908)
    cf = zlib.compressobj(6, zlib.DEFLATED, -15, 8, zlib.Z_FIXED)
    res.append(write_gz_raw_deflate(os.path.join(SYNTH_DIR, "adv4i_fixed_collapse.gz"), r4i, cf.compress(r4i) + cf.flush(zlib.Z_FINISH)))

    r4j, d4j = gen_dyn_fix_collapse(10 * 1024 * 1024, seed=905)
    res.append(write_gz_raw_deflate(os.path.join(SYNTH_DIR, "adv4j_dyn_fix_collapse.gz"), r4j, d4j))

    r4k, d4k = gen_stored_coll_collapse(10 * 1024 * 1024, seed=906)
    res.append(write_gz_raw_deflate(os.path.join(SYNTH_DIR, "adv4k_stored_coll_collapse.gz"), r4k, d4k))

    r4l = gen_ascii_then_bin_collapse(8 * 1024 * 1024, seed=907)
    res.append(write_gz_raw_deflate(os.path.join(SYNTH_DIR, "adv4l_ascii_then_bin_collapse.gz"), r4l, compress_single_member(r4l, 6)))

    r5 = gen_fast_collapse_ascii(12 * 1024 * 1024, seed=909)
    res.append(write_gz_raw_deflate(os.path.join(SYNTH_DIR, "adv5g_collapse_l1.gz"), r5, compress_single_member(r5, 1)))
    res.append(write_gz_raw_deflate(os.path.join(SYNTH_DIR, "adv5h_collapse_l9.gz"), r5, compress_single_member(r5, 9)))

    print(f"{'Name':<35} {'RawMiB':>7} {'GzMiB':>6} {'Ratio':>6} {'UniqB':>5} {'FreeB':>5} {'MinW32F':>7}")
    for m in res:
        print(f"{m['name']:<35} {m['raw_bytes']/1048576:7.2f} {m['gz_bytes']/1048576:6.2f} {m['ratio']:6.2f} {m['unique_bytes']:5d} {m['free_bytes']:5d} {m['min_win32k_free']:7d}")


if __name__ == "__main__":
    main()
