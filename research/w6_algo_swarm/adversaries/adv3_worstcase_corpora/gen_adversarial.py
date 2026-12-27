#!/usr/bin/env python3
"""
Synthetic Adversarial Corpus Generator for Wave 6 Red-Team Audit (adv3_worstcase_corpora).
Generates strictly synthetic RFC 1952 .gz streams with realistic multi-chunk compressed sizes
(2-16 MiB gz) and exact target compression ratios / byte occupancies:
  Suite 1: Dense Multilingual UTF-8 JSON & Wikipedia (realistic ~4.5x ratio; 42-65 free bytes)
  Suite 2: Dense 256-Byte Binary & Non-Extinct Repeating Binary (U_free=0, |activeDom|=10 / 512)
  Suite 3: Wild Ratio-Skew Mixed Stored + Dynamic (50% comp L0 1.0x + 50% comp L6 ~6.0x!)
  Suite 4a: ASCII-to-Binary Transition Storm (each chunk starts ASCII then turns dense 256B binary)
  Suite 5: Compression Level Extremes (L1 vs L9) on realistic ~5.5x JSON and Multilingual UTF-8
Zero validation corpora are referenced or accessed.
"""

import os
import struct
import zlib
import json
import random

OUT_DIR = os.path.dirname(os.path.abspath(__file__))
SYNTH_DIR = os.path.join(OUT_DIR, "synthetic")
os.makedirs(SYNTH_DIR, exist_ok=True)


def write_gz_raw_deflate(path: str, raw_bytes: bytes, deflate_stream: bytes) -> dict:
    crc = zlib.crc32(raw_bytes) & 0xFFFFFFFF
    isize = len(raw_bytes) & 0xFFFFFFFF
    header = b"\x1f\x8b\x08\x00\x00\x00\x00\x00\x00\x03"
    trailer = struct.pack("<II", crc, isize)
    gz_bytes = header + deflate_stream + trailer
    with open(path, "wb") as f:
        f.write(gz_bytes)
    check = zlib.decompress(gz_bytes, 16 + zlib.MAX_WBITS)
    assert check == raw_bytes, f"Roundtrip failed for {path}"
    used = set(raw_bytes)
    # Also measure min/median window-local free bytes across 32 KiB windows
    win_frees = []
    step = max(32768, len(raw_bytes) // 64)
    for off in range(0, max(1, len(raw_bytes) - 32768), step):
        win_frees.append(256 - len(set(raw_bytes[off : off + 32768])))
    return {
        "name": os.path.basename(path),
        "raw_bytes": len(raw_bytes),
        "gz_bytes": len(gz_bytes),
        "ratio": round(len(raw_bytes) / max(1, len(gz_bytes)), 3),
        "unique_bytes": len(used),
        "free_bytes": 256 - len(used),
        "unique_hi_bytes": sum(1 for b in used if b >= 0x80),
        "min_win32k_free": min(win_frees) if win_frees else 256 - len(used),
        "med_win32k_free": sorted(win_frees)[len(win_frees) // 2] if win_frees else 256 - len(used),
    }


def compress_single_member(raw_bytes: bytes, level: int = 6) -> bytes:
    c = zlib.compressobj(level, zlib.DEFLATED, -15)
    return c.compress(raw_bytes) + c.flush(zlib.Z_FINISH)


def compress_mixed_segments(segments: list) -> tuple:
    """Single RFC 1952 member combining different compression levels via Z_FULL_FLUSH."""
    deflate_parts = []
    raw_parts = []
    for i, (seg_bytes, level) in enumerate(segments):
        raw_parts.append(seg_bytes)
        c = zlib.compressobj(level, zlib.DEFLATED, -15)
        is_last = (i == len(segments) - 1)
        if is_last:
            deflate_parts.append(c.compress(seg_bytes) + c.flush(zlib.Z_FINISH))
        else:
            deflate_parts.append(c.compress(seg_bytes) + c.flush(zlib.Z_FULL_FLUSH))
    return b"".join(raw_parts), b"".join(deflate_parts)


def make_utf8_42free_tokens():
    """
    Build short valid UTF-8 tokens that collectively hit EVERY legal UTF-8 byte value:
      - Printable ASCII 0x20..0x7E (95 bytes) + \t \n \r (3 bytes) + \x0c? No, keep strict JSON: \t\n\r = 98 ASCII bytes
      - Continuation bytes 0x80..0xBF (64 bytes)
      - Valid UTF-8 lead bytes 0xC2..0xF4 (51 bytes)
    Total active = 98 + 64 + 51 = 213 bytes -> EXACTLY 43 free bytes (42 if 0x0C used)!
    Let's verify:
      - 0x00..0x08 (9), 0x0B..0x0C (2), 0x0E..0x1F (18), 0x7F (1) = 30 ASCII control bytes
      - 0xC0, 0xC1 (2), 0xF5..0xFF (11) = 13 UTF-8-illegal bytes
      - 30 + 13 = 43 guaranteed unused in valid UTF-8 JSON/text (or 42 if FF/VT present).
    """
    lead_chars = []
    # 2-byte leads 0xC2..0xDF (codepoints 0x0080..0x07FF)
    for b0 in range(0xC2, 0xE0):
        # pick 4 distinct continuation bytes across 0x80..0xBF
        for b1 in (0x80 + ((b0 * 3) & 0x3F), 0x80 + ((b0 * 7 + 17) & 0x3F), 0x80 + ((b0 * 11 + 31) & 0x3F)):
            cp = ((b0 & 0x1F) << 6) | (b1 & 0x3F)
            if cp >= 0xA0:  # avoid C1 controls 0x80..0x9F if desired, or include valid UTF-8
                lead_chars.append(chr(cp))
            else:
                lead_chars.append(chr(((b0 & 0x1F) << 6) | (0xA0 & 0x3F)))
    # 3-byte leads 0xE0..0xEF
    for b0 in range(0xE0, 0xF0):
        for k in range(3):
            b1 = 0xA0 + ((b0 + k * 7) % 0x1F) if b0 == 0xE0 else (
                 0x80 + ((b0 + k * 5) % 0x1F) if b0 == 0xED else 0x80 + ((b0 * 5 + k * 19) & 0x3F))
            b2 = 0x80 + ((b0 * 13 + k * 23) & 0x3F)
            cp = ((b0 & 0x0F) << 12) | ((b1 & 0x3F) << 6) | (b2 & 0x3F)
            if not (0xD800 <= cp <= 0xDFFF):
                lead_chars.append(chr(cp))
    # 4-byte leads 0xF0..0xF4 (valid Unicode up to U+10FFFF)
    for b0 in range(0xF0, 0xF5):
        for k in range(4):
            if b0 == 0xF0:
                b1 = 0x90 + ((k * 9) % 0x2F)
            elif b0 == 0xF4:
                b1 = 0x80 + ((k * 3) % 0x0F)
            else:
                b1 = 0x80 + ((b0 * 7 + k * 13) & 0x3F)
            b2 = 0x80 + ((b0 * 11 + k * 17) & 0x3F)
            b3 = 0x80 + ((b0 * 19 + k * 29) & 0x3F)
            cp = ((b0 & 0x07) << 18) | ((b1 & 0x3F) << 12) | ((b2 & 0x3F) << 6) | (b3 & 0x3F)
            if 0x10000 <= cp <= 0x10FFFF:
                lead_chars.append(chr(cp))
    # Also ensure every continuation byte 0x80..0xBF appears explicitly in common 2-byte/3-byte chars
    for b1 in range(0x80, 0xC0):
        # 0xD0 b1 (Cyrillic) is always valid!
        cp = ((0xD0 & 0x1F) << 6) | (b1 & 0x3F)
        lead_chars.append(chr(cp))
    # Verify byte coverage
    joined = "".join(lead_chars).encode("utf-8")
    hi_cov = {b for b in joined if b >= 0x80}
    expected_hi = set(range(0x80, 0xC0)) | set(range(0xC2, 0xF5))
    assert hi_cov == expected_hi, f"Missing UTF-8 hi bytes: {sorted(expected_hi - hi_cov)}"
    return lead_chars


def gen_realistic_multilingual_utf8_json(target_bytes: int, seed: int = 42, max_dense_42free: bool = False) -> bytes:
    """
    Generate realistic Wikidata/Wikipedia multilingual JSON with ~3.8x-4.8x L6 compression ratio
    (matching realistic non-trivial entropy so 12 MiB raw -> ~2.6-3.2 MiB gz = 6-12 chunks at 256K-512K!)
    and persistent JSON schema keys keeping |activeDom| > 0 across megabytes.
    """
    rng = random.Random(seed)
    # Build large diverse multilingual word banks (500+ distinct words per script) so entropy is realistic!
    cjk_chars = [chr(c) for c in range(0x4E00, 0x6200, 3)]
    kana_chars = [chr(c) for c in range(0x3041, 0x30F6)]
    hangul_chars = [chr(c) for c in range(0xAC00, 0xB800, 5)]
    cyr_chars = [chr(c) for c in range(0x0410, 0x044F)]
    ara_chars = [chr(c) for c in range(0x0621, 0x064A)]
    dev_chars = [chr(c) for c in range(0x0905, 0x0939)]
    lat_ext = [chr(c) for c in range(0x00C0, 0x017F)]
    emoji_chars = [chr(c) for c in range(0x1F300, 0x1F64F)]

    def rand_vocab(chars, n_words, lo, hi):
        return ["".join(rng.choices(chars, k=rng.randint(lo, hi))) for _ in range(n_words)]

    v_cjk = rand_vocab(cjk_chars, 450, 3, 7)
    v_kana = rand_vocab(kana_chars, 300, 3, 6)
    v_kor = rand_vocab(hangul_chars, 300, 2, 5)
    v_cyr = rand_vocab(cyr_chars, 350, 4, 9)
    v_ara = rand_vocab(ara_chars, 300, 3, 8)
    v_dev = rand_vocab(dev_chars, 250, 3, 7)
    v_lat = rand_vocab(lat_ext, 250, 4, 8)
    v_emo = rand_vocab(emoji_chars, 120, 2, 4)
    all_ascii_printable = "".join(chr(c) for c in range(0x20, 0x7F) if chr(c) not in '"\\')
    dense_tokens = make_utf8_42free_tokens() if max_dense_42free else []

    # Semi-frequent phrases to give realistic ~4x LZ77 match density + persistent schema markers
    out = bytearray()
    qid = 100000
    tok_cursor = 0
    while len(out) < target_bytes:
        qid += 1
        ja = rng.choice(v_cjk) + rng.choice(v_kana) + rng.choice(v_cjk)
        zh = rng.choice(v_cjk) + "，" + rng.choice(v_cjk) + rng.choice(v_cjk)
        ko = rng.choice(v_kor) + " " + rng.choice(v_kor)
        ru = rng.choice(v_cyr) + " " + rng.choice(v_cyr)
        ar = rng.choice(v_ara) + " " + rng.choice(v_ara)
        hi = rng.choice(v_dev) + " " + rng.choice(v_dev)
        eu = rng.choice(v_lat) + " " + rng.choice(v_lat)
        em = rng.choice(v_emo)
        extra_field = ""
        if max_dense_42free:
            # Cycle through ALL 213 legal UTF-8 bytes every ~10 records (~6 KiB << 32 KiB window!)
            # so EVERY 32 KiB window strictly has U_free = 42..43!
            chunk_u = "".join(dense_tokens[tok_cursor : tok_cursor + 28])
            tok_cursor += 28
            if tok_cursor >= len(dense_tokens):
                tok_cursor = 0
            # Include all ASCII printable chars + \t \r (and \x0c if hitting exact 42 free)
            asc_slice = all_ascii_printable[(qid * 11) % len(all_ascii_printable) :][:24]
            if qid % 8 == 0:
                asc_slice = all_ascii_printable + "\t\r"
            extra_field = f',"raw":"{chunk_u} {asc_slice}"'
        rec = (
            f'{{"type":"item","id":"Q{qid}","modified":"2026-{(qid%12)+1:02d}-{(qid%28)+1:02d}T{(qid%24):02d}:{(qid%60):02d}:00Z",'
            f'"labels":{{"ja":"{ja}","zh":"{zh}","ko":"{ko}","ru":"{ru}","ar":"{ar}","hi":"{hi}","fr":"{eu}","em":"{em}"}},'
            f'"claims":{{"P31":[{{"mainsnak":{{"snaktype":"value","property":"P31","datavalue":{{"value":{{"entity-type":"item","numeric-id":{rng.randint(1, 999999)}}},"type":"wikibase-entityid"}}}},"type":"statement","rank":"normal"}}],'
            f'"P17":[{{"mainsnak":{{"snaktype":"value","property":"P17","datavalue":{{"value":{{"numeric-id":{rng.randint(1, 999)}}},"type":"wikibase-entityid"}}}},"type":"statement","rank":"normal"}}]}}'
            f'{extra_field}}}\n'
        ).encode("utf-8")
        out.extend(rec)
    return bytes(out[:target_bytes])


def gen_realistic_ascii_json(target_bytes: int, seed: int = 55) -> bytes:
    """Realistic ~5.2x-6.2x L6 ASCII Wikidata JSON (like cg_wd-16: ~16 MiB raw -> ~2.6-3.0 MiB gz)."""
    rng = random.Random(seed)
    syls = [
        "al", "ber", "cor", "den", "el", "for", "gar", "hel", "in", "jor", "kal", "lor", "mar", "nor",
        "or", "per", "quar", "ren", "sal", "tor", "ul", "ver", "wen", "xan", "yor", "zen", "an", "ed",
        "ing", "ion", "ist", "ment", "ness", "ous", "tion", "able", "ward", "land", "berg", "ville",
    ]
    words = ["".join(rng.choices(syls, k=rng.randint(2, 4))) for _ in range(1800)]
    props = ["P31", "P279", "P17", "P131", "P361", "P569", "P570", "P106", "P27", "P19", "P21", "P625"]
    out = bytearray()
    qid = 1000000
    while len(out) < target_bytes:
        qid += 1
        w1, w2, w3, w4 = rng.choice(words), rng.choice(words), rng.choice(words), rng.choice(words)
        p1, p2 = rng.choice(props), rng.choice(props)
        hex_hash = f"{rng.getrandbits(48):012x}"
        rec = (
            f'{{"type":"item","id":"Q{qid}","lastrevid":{100000000 + rng.randint(0, 99999999)},'
            f'"modified":"2026-{(qid%12)+1:02d}-{(qid%28)+1:02d}T{(qid%24):02d}:{(qid%60):02d}:{(qid%59):02d}Z",'
            f'"labels":{{"en":{{"language":"en","value":"{w1.title()} {w2} of {w3}"}},'
            f'"de":{{"language":"de","value":"{w2.title()} {w4} ({w1})"}}}},'
            f'"descriptions":{{"en":{{"language":"en","value":"{w3} {w4} entity hash {hex_hash} in {w1}"}}}},'
            f'"claims":{{"{p1}":[{{"mainsnak":{{"snaktype":"value","property":"{p1}","datavalue":{{"value":{{"entity-type":"item","numeric-id":{rng.randint(1, 5000000)}}},"type":"wikibase-entityid"}}}},"type":"statement","rank":"normal"}}],'
            f'"{p2}":[{{"mainsnak":{{"snaktype":"value","property":"{p2}","datavalue":{{"value":{{"entity-type":"item","numeric-id":{rng.randint(1, 500000)}}},"type":"wikibase-entityid"}}}},"type":"statement","rank":"normal"}}]}}}}\n'
        ).encode("ascii")
        out.extend(rec)
    return bytes(out[:target_bytes])


def gen_utf8_gradual_scripts(target_bytes: int, seed: int = 101) -> bytes:
    """Starts pure ASCII JSON (~2 MiB), then gradually introduces Latin1 -> Cyrillic -> Arabic -> CJK -> Emoji."""
    rng = random.Random(seed)
    cjk = [chr(c) for c in range(0x4E00, 0x5600, 5)]
    cyr = [chr(c) for c in range(0x0410, 0x044F)]
    ara = [chr(c) for c in range(0x0621, 0x064A)]
    lat = [chr(c) for c in range(0x00C0, 0x017F)]
    emo = [chr(c) for c in range(0x1F300, 0x1F64F)]
    asc = [chr(c) for c in range(0x61, 0x7B)]

    def mk(ch, n, l):
        return ["".join(rng.choices(ch, k=l)) for _ in range(n)]

    pools = [
        ("ascii", mk(asc, 600, 6)),
        ("latin1", mk(lat, 400, 6)),
        ("cyrillic", mk(cyr, 400, 6)),
        ("arabic", mk(ara, 400, 6)),
        ("cjk", mk(cjk, 500, 4)),
        ("emoji", mk(emo, 200, 3)),
    ]
    out = bytearray()
    stage_len = target_bytes // len(pools)
    qid = 1
    for s_idx, (sname, vocab) in enumerate(pools):
        cum = []
        for k in range(s_idx + 1):
            cum.extend(pools[k][1])
        stage_end = min(target_bytes, (s_idx + 1) * stage_len)
        while len(out) < stage_end:
            qid += 1
            v1, v2, v3 = rng.choice(vocab), rng.choice(cum), rng.choice(cum)
            rec = (
                f'{{"type":"item","id":"Q{qid}","stage":"{sname}",'
                f'"label":"{v1} {v2}","desc":"Entity {qid} {v3} {v1} rev {rng.randint(100000,999999)}",'
                f'"claims":{{"P31":{rng.randint(1,999999)},"P279":{rng.randint(1,50000)},"rank":"normal"}}}}\n'
            ).encode("utf-8")
            out.extend(rec)
    return bytes(out[:target_bytes])


def gen_dense_bin256_nonextinct(target_bytes: int, persistent_hdr_bytes: int, period_bytes: int, seed: int = 77) -> bytes:
    """
    Dense 256-byte binary (~2.1x-2.4x ratio, matching cg_binary-8!) where ALL 256 byte values
    appear in every 32 KiB window (U_free = 0 ALWAYS!) AND a persistent `persistent_hdr_bytes`
    header repeats every `period_bytes` keeping |activeDom(W_o)| >= persistent_hdr_bytes FOREVER!
    """
    rng = random.Random(seed)
    hdr = bytes((i * 37 + 13) & 0xFF for i in range(persistent_hdr_bytes))
    # 512 structured binary record templates -> realistic ~2.1x compression
    templates = [bytes(rng.randrange(256) for _ in range(96)) for _ in range(256)]
    perm_base = list(range(256))
    out = bytearray()
    rec_id = 0
    while len(out) < target_bytes:
        rec_id += 1
        out.extend(hdr)
        rem = period_bytes - persistent_hdr_bytes
        if rem <= 0:
            continue
        body = bytearray()
        # Every 4th record inject a shuffled 256-byte permutation + fresh random bytes so U_free == 0
        if rec_id % 4 == 0 and len(body) + 256 <= rem:
            p = perm_base[:]
            rng.shuffle(p)
            body.extend(bytes(p))
        # Mix ~40% fresh random bytes (so compression ratio stays ~2.0-2.4x like ELF!) and ~60% template matches
        while len(body) < rem:
            if rng.random() < 0.35:
                n = min(32, rem - len(body))
                body.extend(rng.randbytes(n))
            else:
                tpl = bytearray(rng.choice(templates))
                for _ in range(6):
                    tpl[rng.randrange(len(tpl))] = rng.randrange(256)
                n = min(len(tpl), rem - len(body))
                body.extend(tpl[:n])
        out.extend(body[:rem])
    return bytes(out[:target_bytes])


def gen_dense_bin256_extinct(target_bytes: int, seed: int = 88) -> bytes:
    """Dense 256-byte binary (~2.1x ratio) that goes extinct after ~128 KiB per chunk (6A fires)."""
    rng = random.Random(seed)
    out = bytearray()
    sec_size = 256 * 1024
    while len(out) < target_bytes:
        sec_templates = [bytes(rng.randrange(256) for _ in range(96)) for _ in range(64)]
        sec_end = min(target_bytes, len(out) + sec_size)
        # 40 KiB of unique random bytes guarantees marker extinction across section boundaries
        out.extend(rng.randbytes(min(40960, sec_end - len(out))))
        while len(out) < sec_end:
            if rng.random() < 0.32:
                out.extend(rng.randbytes(min(32, sec_end - len(out))))
            else:
                tpl = bytearray(rng.choice(sec_templates))
                for _ in range(5):
                    tpl[rng.randrange(len(tpl))] = rng.randrange(256)
                out.extend(tpl[: min(len(tpl), sec_end - len(out))])
    return bytes(out[:target_bytes])


def gen_ascii_then_bin256(target_bytes: int, ascii_prefix: int = 512 * 1024, seed: int = 99) -> bytes:
    """Repeats [512 KiB ASCII JSON + 1.5 MiB dense 256B binary] so every chunk enters PDAC then collides!"""
    out = bytearray()
    block_size = 2 * 1024 * 1024
    idx = 0
    while len(out) < target_bytes:
        need = min(block_size, target_bytes - len(out))
        a_len = min(ascii_prefix, need)
        b_len = need - a_len
        out.extend(gen_realistic_ascii_json(a_len, seed=seed + idx * 10))
        if b_len > 0:
            out.extend(gen_dense_bin256_nonextinct(b_len, 16, 1024, seed=seed + idx * 10 + 1))
        idx += 1
    return bytes(out[:target_bytes])


def main():
    manifest = []
    rng = random.Random(2026)

    print("Generating Suite 1: Realistic & Max-Dense Multilingual UTF-8 JSON...")
    raw_1a = gen_realistic_multilingual_utf8_json(12 * 1024 * 1024, seed=42, max_dense_42free=False)
    manifest.append(write_gz_raw_deflate(
        os.path.join(SYNTH_DIR, "adv1a_utf8_multilingual_json.gz"),
        raw_1a, compress_single_member(raw_1a, 6)
    ))

    raw_1b = gen_realistic_multilingual_utf8_json(12 * 1024 * 1024, seed=43, max_dense_42free=True)
    manifest.append(write_gz_raw_deflate(
        os.path.join(SYNTH_DIR, "adv1b_utf8_42free_maxdense.gz"),
        raw_1b, compress_single_member(raw_1b, 6)
    ))

    raw_1c = gen_utf8_gradual_scripts(12 * 1024 * 1024, seed=101)
    manifest.append(write_gz_raw_deflate(
        os.path.join(SYNTH_DIR, "adv1c_utf8_gradual_shift.gz"),
        raw_1c, compress_single_member(raw_1c, 6)
    ))

    print("Generating Suite 2: Dense 256-Byte Non-Extinct Repeating Binary...")
    raw_2a = gen_dense_bin256_nonextinct(8 * 1024 * 1024, persistent_hdr_bytes=10, period_bytes=1024, seed=77)
    manifest.append(write_gz_raw_deflate(
        os.path.join(SYNTH_DIR, "adv2a_bin256_nonextinct_k10.gz"),
        raw_2a, compress_single_member(raw_2a, 6)
    ))

    raw_2b = gen_dense_bin256_nonextinct(8 * 1024 * 1024, persistent_hdr_bytes=512, period_bytes=4096, seed=78)
    manifest.append(write_gz_raw_deflate(
        os.path.join(SYNTH_DIR, "adv2b_bin256_nonextinct_k512.gz"),
        raw_2b, compress_single_member(raw_2b, 6)
    ))

    raw_2c = gen_dense_bin256_extinct(8 * 1024 * 1024, seed=88)
    manifest.append(write_gz_raw_deflate(
        os.path.join(SYNTH_DIR, "adv2c_bin256_extinct.gz"),
        raw_2c, compress_single_member(raw_2c, 6)
    ))

    print("Generating Suite 3: Wild Ratio-Skew Mixed Stored + Dynamic (Exact 50/50 Compressed Split!)...")
    # Generate realistic ~5.5x JSON first so we match exact compressed byte split 50% L0 / 50% L6!
    json_12m = gen_realistic_ascii_json(12 * 1024 * 1024, seed=301)
    json_12m_comp_len = len(compress_single_member(json_12m, 6))
    incomp_match = rng.randbytes(json_12m_comp_len)
    raw_3a, def_3a = compress_mixed_segments([(incomp_match, 0), (json_12m, 6)])
    manifest.append(write_gz_raw_deflate(
        os.path.join(SYNTH_DIR, "adv3a_skew_50L0_50L6.gz"), raw_3a, def_3a
    ))

    # 3b: Reversed (50% comp L6 ~5.5x FIRST, 50% comp L0 1.0x SECOND -> tests DIOP Chunk-0 overflow & right-shift!)
    raw_3b, def_3b = compress_mixed_segments([(json_12m, 6), (incomp_match, 0)])
    manifest.append(write_gz_raw_deflate(
        os.path.join(SYNTH_DIR, "adv3b_skew_50L6_50L0.gz"), raw_3b, def_3b
    ))

    # 3c: Oscillating bimodal (4 pairs of 512K L0 stored + ~3 MiB L6 dynamic)
    segs_3c = []
    for i in range(4):
        segs_3c.append((rng.randbytes(512 * 1024), 0))
        segs_3c.append((gen_realistic_ascii_json(3 * 1024 * 1024, seed=310 + i), 6))
    raw_3c, def_3c = compress_mixed_segments(segs_3c)
    manifest.append(write_gz_raw_deflate(
        os.path.join(SYNTH_DIR, "adv3c_skew_oscillating.gz"), raw_3c, def_3c
    ))

    # 3d: Large LLC-exceeding 56 MiB raw (~8 MiB L0 stored + ~48 MiB L6 dynamic -> ~16 MiB gz!)
    json_48m = gen_realistic_ascii_json(48 * 1024 * 1024, seed=350)
    json_48m_comp_len = len(compress_single_member(json_48m, 6))
    incomp_large = rng.randbytes(json_48m_comp_len)
    raw_3d, def_3d = compress_mixed_segments([(incomp_large, 0), (json_48m, 6)])
    manifest.append(write_gz_raw_deflate(
        os.path.join(SYNTH_DIR, "adv3d_skew_large_56m.gz"), raw_3d, def_3d
    ))

    print("Generating Suite 4a: ASCII-to-Binary Transition Storm...")
    raw_4a = gen_ascii_then_bin256(8 * 1024 * 1024, ascii_prefix=512 * 1024, seed=99)
    manifest.append(write_gz_raw_deflate(
        os.path.join(SYNTH_DIR, "adv4a_ascii_to_bin256.gz"),
        raw_4a, compress_single_member(raw_4a, 6)
    ))

    print("Generating Suite 5: Compression Level Extremes (L1 vs L9)...")
    json_12m_s5 = gen_realistic_ascii_json(12 * 1024 * 1024, seed=501)
    manifest.append(write_gz_raw_deflate(
        os.path.join(SYNTH_DIR, "adv5a_json_l1.gz"),
        json_12m_s5, compress_single_member(json_12m_s5, 1)
    ))
    manifest.append(write_gz_raw_deflate(
        os.path.join(SYNTH_DIR, "adv5b_json_l9.gz"),
        json_12m_s5, compress_single_member(json_12m_s5, 9)
    ))
    manifest.append(write_gz_raw_deflate(
        os.path.join(SYNTH_DIR, "adv5c_utf8_l1.gz"),
        raw_1a, compress_single_member(raw_1a, 1)
    ))
    manifest.append(write_gz_raw_deflate(
        os.path.join(SYNTH_DIR, "adv5d_utf8_l9.gz"),
        raw_1a, compress_single_member(raw_1a, 9)
    ))

    manifest_path = os.path.join(SYNTH_DIR, "manifest.json")
    with open(manifest_path, "w") as f:
        json.dump(manifest, f, indent=2)

    print("\n=== Synthetic Adversarial Corpus Manifest ===")
    print(f"{'Name':<36} {'Raw MiB':>8} {'Gz MiB':>7} {'Ratio':>6} {'UniqB':>6} {'FreeB':>6} {'Hi>=80':>6} {'MinW32F':>7} {'MedW32F':>7}")
    for m in manifest:
        print(
            f"{m['name']:<36} {m['raw_bytes']/1048576:8.2f} {m['gz_bytes']/1048576:7.2f} "
            f"{m['ratio']:6.2f} {m['unique_bytes']:6d} {m['free_bytes']:6d} {m['unique_hi_bytes']:6d} "
            f"{m['min_win32k_free']:7d} {m['med_win32k_free']:7d}"
        )


if __name__ == "__main__":
    main()
