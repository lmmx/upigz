#!/usr/bin/env python3
"""
Drifting-Topic Synthetic Adversarial Corpus Generator (Realistic Wikidata/Wikipedia Collapse Dynamics).
Unlike uniform i.i.d. vocabulary (where 500+ words persist forever), real corpora have
locally-correlated / drifting topics (each 64-128 KiB covers distinct entities/articles/files),
so entity words die out of the 32 KiB sliding window while ONLY a compact structural template
core (10-40 unique markers) persists across megabytes — matching real `cg_wd-16` DOM decay!
"""

import os
import struct
import zlib
import random
from gen_adversarial import write_gz_raw_deflate, compress_single_member, make_utf8_42free_tokens

OUT_DIR = os.path.dirname(os.path.abspath(__file__))
SYNTH_DIR = os.path.join(OUT_DIR, "synthetic")
os.makedirs(SYNTH_DIR, exist_ok=True)


def gen_drifting_ascii_json(target_bytes: int, seed: int = 701) -> bytes:
    """
    Realistic drifting-topic ASCII Wikidata JSON (~5.0x-6.0x L6 ratio):
    - Every 96 KiB switches to a brand-new local entity vocabulary (so topic words die out
      of the 32 KiB window within 128-192 KiB, collapsing |activeDom| from ~4000 -> ~20-45 -> ~8-20!).
    - Persistent compact JSON schema boilerplate keeps |activeDom| > 0 forever (6A = 0%!).
    """
    rng = random.Random(seed)
    out = bytearray()
    qid = 2000000
    topic_size = 96 * 1024
    topic_id = 0
    while len(out) < target_bytes:
        topic_id += 1
        # Fresh local words unique to this 96 KiB topic (tagged with topic_id so zero cross-topic matches!)
        tag = f"t{topic_id:03x}"
        local_words = [f"{tag}_{rng.randint(1000,9999)}_{chr(97+(i%26))}{chr(97+((i*7)%26))}" for i in range(60)]
        topic_end = min(target_bytes, len(out) + topic_size)
        while len(out) < topic_end:
            qid += 1
            w1, w2, w3 = rng.choice(local_words), rng.choice(local_words), rng.choice(local_words)
            h = f"{rng.getrandbits(32):08x}"
            # Compact persistent schema keys (~20-40 surviving markers in window!)
            rec = (
                f'{{"id":"Q{qid}","t":"{w1}","l":"{w2} {w3}","h":"{h}",'
                f'"p":"P31","v":{rng.randint(1, 999999)},"r":"normal"}}\n'
            ).encode("ascii")
            out.extend(rec)
    return bytes(out[:target_bytes])


def gen_drifting_utf8_json(target_bytes: int, seed: int = 702, max_dense_42free: bool = False) -> bytes:
    """
    Realistic drifting-topic Multilingual UTF-8 JSON (CJK/Cyrillic/Arabic/Devanagari/Hangul/Emoji):
    - Every 96 KiB switches to a new local multilingual vocabulary so topic tokens decay out
      and |activeDom(W_o)| collapses below 128, below 42, and down to ~10-25!
    - When max_dense_42free=True, every ~8 KiB cycles through ALL 213 legal UTF-8 bytes
      via unique non-repeating combinations so EVERY 32 KiB window has U_free == 42..44!
    """
    rng = random.Random(seed)
    cjk = [chr(c) for c in range(0x4E00, 0x6200, 2)]
    kana = [chr(c) for c in range(0x3041, 0x30F6)]
    kor = [chr(c) for c in range(0xAC00, 0xB800, 3)]
    cyr = [chr(c) for c in range(0x0410, 0x044F)]
    ara = [chr(c) for c in range(0x0621, 0x064A)]
    dev = [chr(c) for c in range(0x0905, 0x0939)]
    emo = [chr(c) for c in range(0x1F300, 0x1F64F)]
    dense_tokens = make_utf8_42free_tokens() if max_dense_42free else []
    all_asc = "".join(chr(c) for c in range(0x20, 0x7F) if chr(c) not in '"\\')

    out = bytearray()
    qid = 3000000
    topic_size = 96 * 1024
    topic_id = 0
    tok_cur = 0
    while len(out) < target_bytes:
        topic_id += 1
        # Fresh local multilingual phrases per 96 KiB topic (disjoint across topics!)
        def mk_local(pool, cnt, ln):
            return ["".join(rng.choices(pool, k=ln)) for _ in range(cnt)]
        l_cjk = mk_local(cjk, 30, 4)
        l_kan = mk_local(kana, 20, 4)
        l_kor = mk_local(kor, 25, 3)
        l_cyr = mk_local(cyr, 25, 6)
        l_ara = mk_local(ara, 25, 5)
        l_dev = mk_local(dev, 20, 5)
        l_emo = mk_local(emo, 15, 2)
        topic_end = min(target_bytes, len(out) + topic_size)
        while len(out) < topic_end:
            qid += 1
            s_ja = rng.choice(l_cjk) + rng.choice(l_kan)
            s_ko = rng.choice(l_kor)
            s_ru = rng.choice(l_cyr)
            s_ar = rng.choice(l_ara)
            s_hi = rng.choice(l_dev)
            s_em = rng.choice(l_emo)
            extra = ""
            if max_dense_42free:
                # Fresh permutation slice of UTF-8 lead/cont bytes (never repeats verbatim so it doesn't keep markers alive!)
                slice_u = list(dense_tokens[tok_cur : tok_cur + 24])
                tok_cur += 24
                if tok_cur >= len(dense_tokens):
                    tok_cur = 0
                rng.shuffle(slice_u)
                u_str = "".join(slice_u)
                asc_part = ""
                if qid % 12 == 0:
                    asc_list = list(all_asc)
                    rng.shuffle(asc_list)
                    asc_part = "".join(asc_list) + "\t\r"
                extra = f',"u":"{u_str}{asc_part}"'
            rec = (
                f'{{"id":"Q{qid}","ja":"{s_ja}","ko":"{s_ko}","ru":"{s_ru}",'
                f'"ar":"{s_ar}","hi":"{s_hi}","em":"{s_em}"{extra},"v":{rng.randint(1,999999)}}}\n'
            ).encode("utf-8")
            out.extend(rec)
    return bytes(out[:target_bytes])


def gen_drifting_utf8_gradual(target_bytes: int, seed: int = 703) -> bytes:
    """Starts 2 MiB pure ASCII drifting JSON (engages PD with 0x80..!), then shifts scripts gradually."""
    rng = random.Random(seed)
    lat = [chr(c) for c in range(0x00C0, 0x017F)]
    cyr = [chr(c) for c in range(0x0410, 0x044F)]
    ara = [chr(c) for c in range(0x0621, 0x064A)]
    cjk = [chr(c) for c in range(0x4E00, 0x5600, 3)]
    emo = [chr(c) for c in range(0x1F300, 0x1F64F)]
    asc = [chr(c) for c in range(0x61, 0x7B)]
    stages = [asc, asc, lat, cyr, ara, cjk, emo]  # First 2/7 = pure ASCII!
    stage_len = target_bytes // len(stages)
    out = bytearray()
    qid = 1
    topic_id = 0
    for s_idx, pool in enumerate(stages):
        stage_end = min(target_bytes, (s_idx + 1) * stage_len)
        while len(out) < stage_end:
            topic_id += 1
            topic_end = min(stage_end, len(out) + 96 * 1024)
            loc = ["".join(rng.choices(pool, k=5)) for _ in range(35)]
            while len(out) < topic_end:
                qid += 1
                w1, w2 = rng.choice(loc), rng.choice(loc)
                rec = f'{{"id":"Q{qid}","s":{s_idx},"a":"{w1}","b":"{w2}","v":{rng.randint(1,999999)}}}\n'.encode("utf-8")
                out.extend(rec)
    return bytes(out[:target_bytes])


def gen_drifting_collision_storm(step_bytes: int, n_steps: int, seed: int) -> tuple:
    """
    Drifting-topic pure ASCII JSON for 3.5 MiB (so Chunk 0 & initial ~1 MiB of Chunk 1 are
    pure ASCII and Palette-Direct GUARANTEED engages with K~20..40 in 0x80..0xA8!),
    then every `step_bytes` introduces 1 NEW colliding byte (0x80, 0x81, ..., 0xF7) inside
    a forced dynamic block (Z_SYNC_FLUSH preserving live 32 KiB window!).
    """
    base = gen_drifting_ascii_json(3500 * 1024 + step_bytes * n_steps + 65536, seed=seed)
    c = zlib.compressobj(6, zlib.DEFLATED, -15)
    raw_parts = []
    def_parts = []
    pos = 0
    pref = 3500 * 1024
    seg = base[pos : pos + pref]
    pos += pref
    raw_parts.append(seg)
    def_parts.append(c.compress(seg) + c.flush(zlib.Z_SYNC_FLUSH))

    for step in range(n_steps):
        new_b = 0x80 + (step % 120)
        chunk = bytearray(base[pos : pos + step_bytes])
        pos += step_bytes
        # Inject new_b 3 times so it is definitely a literal in this dynamic block!
        chunk[32] = new_b
        if len(chunk) > 256:
            chunk[len(chunk) // 2] = new_b
            chunk[len(chunk) - 64] = new_b
        seg_b = bytes(chunk)
        raw_parts.append(seg_b)
        is_last = (step == n_steps - 1)
        if is_last:
            def_parts.append(c.compress(seg_b) + c.flush(zlib.Z_FINISH))
        else:
            def_parts.append(c.compress(seg_b) + c.flush(zlib.Z_SYNC_FLUSH))
    return b"".join(raw_parts), b"".join(def_parts)


def gen_drifting_interleaved_dyn_fix(target_bytes: int, seed: int = 708) -> tuple:
    raw_all = gen_drifting_ascii_json(target_bytes, seed=seed)
    raw_parts = []
    def_parts = []
    pos = 0
    step = 0
    while pos < len(raw_all):
        # Start with 512 KiB dynamic per chunk, then alternate 192K dyn / 16K fixed
        is_fixed = (step >= 3 and step % 2 == 1)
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


def gen_drifting_stored_coll(target_bytes: int, seed: int = 709) -> tuple:
    raw_all = gen_drifting_ascii_json(target_bytes, seed=seed)
    raw_parts = []
    def_parts = []
    pos = 0
    step = 0
    while pos < len(raw_all):
        is_stored = (step >= 5 and step % 2 == 1)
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


def main():
    res = []
    print("Generating Drifting-Topic UTF-8 (realistic collapse + 42-free maxdense)...")
    r_1d = gen_drifting_utf8_json(12 * 1024 * 1024, seed=702, max_dense_42free=False)
    res.append(write_gz_raw_deflate(os.path.join(SYNTH_DIR, "adv1d_utf8_drift_wiki.gz"), r_1d, compress_single_member(r_1d, 6)))

    r_1e = gen_drifting_utf8_json(12 * 1024 * 1024, seed=704, max_dense_42free=True)
    res.append(write_gz_raw_deflate(os.path.join(SYNTH_DIR, "adv1e_utf8_drift_42free.gz"), r_1e, compress_single_member(r_1e, 6)))

    r_1f = gen_drifting_utf8_gradual(12 * 1024 * 1024, seed=703)
    res.append(write_gz_raw_deflate(os.path.join(SYNTH_DIR, "adv1f_utf8_drift_gradual.gz"), r_1f, compress_single_member(r_1f, 6)))

    print("Generating Drifting-Topic Collision Storms & Fixed/Stored Shifts...")
    r_4b, d_4b = gen_drifting_collision_storm(step_bytes=36 * 1024, n_steps=160, seed=705)
    res.append(write_gz_raw_deflate(os.path.join(SYNTH_DIR, "adv4b_drift_coll_36k.gz"), r_4b, d_4b))

    r_4c, d_4c = gen_drifting_collision_storm(step_bytes=8 * 1024, n_steps=480, seed=706)
    res.append(write_gz_raw_deflate(os.path.join(SYNTH_DIR, "adv4c_drift_coll_8k.gz"), r_4c, d_4c))

    r_4d = gen_drifting_ascii_json(10 * 1024 * 1024, seed=707)
    c_fix = zlib.compressobj(6, zlib.DEFLATED, -15, 8, zlib.Z_FIXED)
    res.append(write_gz_raw_deflate(os.path.join(SYNTH_DIR, "adv4d_drift_all_fixed.gz"), r_4d, c_fix.compress(r_4d) + c_fix.flush(zlib.Z_FINISH)))

    r_4e, d_4e = gen_drifting_interleaved_dyn_fix(10 * 1024 * 1024, seed=708)
    res.append(write_gz_raw_deflate(os.path.join(SYNTH_DIR, "adv4e_drift_dyn_fix.gz"), r_4e, d_4e))

    r_4f, d_4f = gen_drifting_stored_coll(10 * 1024 * 1024, seed=709)
    res.append(write_gz_raw_deflate(os.path.join(SYNTH_DIR, "adv4f_drift_stored_coll.gz"), r_4f, d_4f))

    print("Generating Drifting-Topic L1 vs L9 Extremes...")
    r_5a = gen_drifting_ascii_json(12 * 1024 * 1024, seed=710)
    res.append(write_gz_raw_deflate(os.path.join(SYNTH_DIR, "adv5a_drift_json_l1.gz"), r_5a, compress_single_member(r_5a, 1)))
    res.append(write_gz_raw_deflate(os.path.join(SYNTH_DIR, "adv5b_drift_json_l9.gz"), r_5a, compress_single_member(r_5a, 9)))
    res.append(write_gz_raw_deflate(os.path.join(SYNTH_DIR, "adv5c_drift_utf8_l1.gz"), r_1e, compress_single_member(r_1e, 1)))
    res.append(write_gz_raw_deflate(os.path.join(SYNTH_DIR, "adv5d_drift_utf8_l9.gz"), r_1e, compress_single_member(r_1e, 9)))

    print(f"\n{'Name':<34} {'RawMiB':>7} {'GzMiB':>6} {'Ratio':>6} {'UniqB':>5} {'FreeB':>5} {'MinW32F':>7}")
    for m in res:
        print(f"{m['name']:<34} {m['raw_bytes']/1048576:7.2f} {m['gz_bytes']/1048576:6.2f} {m['ratio']:6.2f} {m['unique_bytes']:5d} {m['free_bytes']:5d} {m['min_win32k_free']:7d}")


if __name__ == "__main__":
    main()
