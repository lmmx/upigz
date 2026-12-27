#!/usr/bin/env python3
"""
Handcrafted Adversarial RFC 1951/1952 Bitstream Generator (Suite 4b-4f & 5e-5f).
Generates exact collision storms, fixed-block streams, interleaved dynamic+fixed streams,
small stored-block collision streams, and multi-member mixed streams.
All streams are verified round-trip with stdlib zlib.
"""

import os
import struct
import zlib
import random
from gen_adversarial import gen_realistic_ascii_json, write_gz_raw_deflate, gen_dense_bin256_extinct

OUT_DIR = os.path.dirname(os.path.abspath(__file__))
SYNTH_DIR = os.path.join(OUT_DIR, "synthetic")
os.makedirs(SYNTH_DIR, exist_ok=True)


def gen_incremental_collision_storm(step_bytes: int, n_steps: int, seed: int) -> tuple:
    """
    Starts with 2.0 MiB pure ASCII JSON (so chunks 0 & 1+ start ASCII, and speculative chunks
    enter Palette-Direct with K ~ 40..60 mapped to 0x80..0xBC!), THEN every `step_bytes`
    introduces 1 NEW high byte (0x80, 0x81, 0x82, ..., 0xF4) inside a forced dynamic block
    (using Z_SYNC_FLUSH so the 32 KiB LZ77 sliding window stays LIVE across blocks!).
    Even better: to make sure Chunk 1 ITSELF starts with 512 KiB ASCII and then hits the
    1-byte-per-block collision storm, we emit:
      - Chunk 0 prefix: 2.5 MiB ASCII JSON (~400 KiB gz -> fills Chunk 0 at 256K or 512K!)
      - Speculative region: 512 KiB ASCII JSON (Palette-Direct engages with 0x80..0xB8!)
      - Then `n_steps` blocks of `step_bytes` ASCII JSON, each preceded by a tiny injection of
        new byte `0x80 + (i % 115)` (repeated 4 times so it stays alive in dynamic literals!).
    """
    base_ascii = gen_realistic_ascii_json(6 * 1024 * 1024, seed=seed)
    c = zlib.compressobj(6, zlib.DEFLATED, -15)
    raw_parts = []
    def_parts = []

    # Prefix: 3.0 MiB pure ASCII (covers Chunk 0 + initial 512K ASCII prefix of speculative chunks)
    cursor = 0
    prefix_len = 3 * 1024 * 1024
    seg = base_ascii[cursor : cursor + prefix_len]
    cursor += prefix_len
    raw_parts.append(seg)
    def_parts.append(c.compress(seg) + c.flush(zlib.Z_SYNC_FLUSH))

    # Now incremental 1-new-byte-per-block storm!
    # Every 115 blocks, wrap back to a fresh ASCII section? No, 115 new bytes 0x80..0xF2!
    # Repeat for 2 waves (or 115 steps = 4.1 MiB at 36K/step!)
    rng = random.Random(seed + 7)
    for step in range(n_steps):
        # Introduce ONE new colliding byte starting at 0x80, 0x81, ...
        new_byte = 0x80 + (step % 120)
        # Keep the chunk compressible ASCII JSON with persistent keys + inject `new_byte`
        if cursor + step_bytes > len(base_ascii):
            base_ascii = gen_realistic_ascii_json(6 * 1024 * 1024, seed=seed + step + 100)
            cursor = 0
        chunk_body = bytearray(base_ascii[cursor : cursor + step_bytes])
        cursor += step_bytes
        # Put new_byte at offset 64 (right at start of block!) and at offset step_bytes//2
        # so it is emitted as a literal in this dynamic block!
        chunk_body[64] = new_byte
        if len(chunk_body) > 512:
            chunk_body[len(chunk_body) // 2] = new_byte
        seg_b = bytes(chunk_body)
        raw_parts.append(seg_b)
        is_last = (step == n_steps - 1)
        if is_last:
            def_parts.append(c.compress(seg_b) + c.flush(zlib.Z_FINISH))
        else:
            def_parts.append(c.compress(seg_b) + c.flush(zlib.Z_SYNC_FLUSH))

    return b"".join(raw_parts), b"".join(def_parts)


def gen_all_fixed_ascii(target_bytes: int, seed: int = 404) -> tuple:
    """Pure ASCII JSON compressed with 100% FIXED Huffman blocks (Z_FIXED, BTYPE=01)!"""
    raw = gen_realistic_ascii_json(target_bytes, seed=seed)
    c = zlib.compressobj(6, zlib.DEFLATED, -15, 8, zlib.Z_FIXED)
    deflate = c.compress(raw) + c.flush(zlib.Z_FINISH)
    return raw, deflate


def gen_interleaved_dyn_and_fixed_ascii(target_bytes: int, seed: int = 405) -> tuple:
    """
    Pure ASCII JSON alternating 128 KiB Dynamic blocks (BTYPE=10) and 16 KiB Fixed blocks (BTYPE=01)
    while PRESERVING the LZ77 window across transitions (via Z_SYNC_FLUSH + strategy toggle?
    Wait: Python zlib doesn't expose deflateParams, so we use a 15-line raw fixed-block emitter
    right after Z_SYNC_FLUSH! Wait: a raw fixed-block with literals only OR matches into the
    prior dynamic block! Even simpler: let's emit valid RFC 1951 BTYPE=01 fixed Huffman literals
    for a 16 KiB ASCII segment — zero window reset, preserves all prior 32 KiB LZ77 history!).
    """
    # RFC 1951 fixed Huffman bit codes (MSB-first reversed to LSB-first for deflate bitstream):
    def rev_bits(val, n):
        r = 0
        for _ in range(n):
            r = (r << 1) | (val & 1)
            val >>= 1
        return r

    fix_lit_code = {}
    for sym in range(0, 144):
        fix_lit_code[sym] = (rev_bits(0x30 + sym, 8), 8)
    for sym in range(144, 256):
        fix_lit_code[sym] = (rev_bits(0x190 + (sym - 144), 9), 9)
    fix_eob = (rev_bits(0, 7), 7)  # sym 256: 7 bits of 0

    def encode_fixed_block_literals(data: bytes, bfinal: int = 0) -> bytes:
        # Emit BTYPE=01 fixed block containing `data` as literals + EOB, then empty stored block
        # to realign cleanly to byte boundary (exactly like Z_SYNC_FLUSH)!
        out = bytearray()
        bitbuf = 0
        bitcnt = 0

        def put(bits, n):
            nonlocal bitbuf, bitcnt
            bitbuf |= bits << bitcnt
            bitcnt += n
            while bitcnt >= 8:
                out.append(bitbuf & 0xFF)
                bitbuf >>= 8
                bitcnt -= 8

        # Header: BFINAL (1 bit), BTYPE=01 (2 bits: 1, 0 -> value 1)
        put(bfinal, 1)
        put(1, 2)
        for b in data:
            code, clen = fix_lit_code[b]
            put(code, clen)
        put(fix_eob[0], fix_eob[1])
        if not bfinal:
            # Append empty stored block (BFINAL=0, BTYPE=00) to byte-align cleanly!
            put(0, 3)
            if bitcnt > 0:
                out.append(bitbuf & 0xFF)
                bitbuf = 0
                bitcnt = 0
            out.extend(b"\x00\x00\xff\xff")
        else:
            if bitcnt > 0:
                out.append(bitbuf & 0xFF)
        return bytes(out)

    # Note: zlib compressobj's internal sliding window won't know about our injected fixed block
    # unless we feed it with Z_FULL_FLUSH OR feed a separate dynamic block with Z_FULL_FLUSH?
    # Wait: if we do Z_FULL_FLUSH, markers die on the fixed block? NO! Only the compressor clears
    # its hash table; the DECODER's sliding window still has all previous bytes! If we emit a
    # 4 KiB fixed block (<< 32 KiB!) after Z_SYNC_FLUSH, wait: zlib's compressobj would think its
    # window is missing those 4 KiB and emit wrong distances!
    # SOLUTION: Use Z_FULL_FLUSH after the fixed block? No, we want markers to SURVIVE the fixed block!
    # Better solution: write a tiny 40-line LZ77 + fixed/dynamic OR simply compress with `Z_FIXED`
    # for 16 KiB with `zdict` = last 32 KiB of raw!
    # WAIT A SECOND!! `zlib.compressobj(6, zlib.DEFLATED, -15, 8, strategy, zdict=prev_32k)`!!
    # YES!! Python's `zlib.compressobj(..., zdict=prev_32k)` initializes the compressor's exact
    # 32 KiB sliding window with `prev_32k`, emitting valid back-references directly into `prev_32k`
    # WITHOUT emitting `prev_32k` into the bitstream!!
    raw_all = gen_realistic_ascii_json(target_bytes, seed=seed)
    raw_parts = []
    def_parts = []
    pos = 0
    step = 0
    while pos < len(raw_all):
        # Alternate 192 KiB Dynamic (BTYPE=10) and 16 KiB Fixed (BTYPE=01)!
        is_fixed = (step % 2 == 1)
        seg_len = 16384 if is_fixed else 196608
        end = min(len(raw_all), pos + seg_len)
        seg = raw_all[pos:end]
        zdict = raw_all[max(0, pos - 32768) : pos]
        strat = zlib.Z_FIXED if is_fixed else zlib.Z_DEFAULT_STRATEGY
        c = zlib.compressobj(6, zlib.DEFLATED, -15, 8, strat, zdict)
        is_last = (end == len(raw_all))
        if is_last:
            def_parts.append(c.compress(seg) + c.flush(zlib.Z_FINISH))
        else:
            def_parts.append(c.compress(seg) + c.flush(zlib.Z_SYNC_FLUSH))
        raw_parts.append(seg)
        pos = end
        step += 1
    return b"".join(raw_parts), b"".join(def_parts)


def gen_small_stored_collisions(target_bytes: int, seed: int = 406) -> tuple:
    """
    Pure ASCII JSON dynamic blocks (~128 KiB each), interrupted every 64 KiB by a tiny 64-byte
    STORED block (BTYPE=00, level=0) containing byte 0x80 (colliding with Palette-Direct's first
    allocated palette code 0x80!), while preserving the 32 KiB LZ77 window across the stored block!
    """
    raw_all = gen_realistic_ascii_json(target_bytes, seed=seed)
    raw_parts = []
    def_parts = []
    pos = 0
    step = 0
    while pos < len(raw_all):
        is_stored = (step >= 4 and step % 2 == 1)
        if is_stored:
            # Tiny 64-byte stored block with byte 0x80 + (step % 32) inside!
            coll_b = 0x80 + ((step // 2) % 32)
            seg = bytes([coll_b] * 4) + b'{"stored":"collision_probe_block_64_bytes_exact_padding_1234"}'
            seg = seg[:64]
            c = zlib.compressobj(0, zlib.DEFLATED, -15)
            is_last = False
            def_parts.append(c.compress(seg) + c.flush(zlib.Z_SYNC_FLUSH))
            raw_parts.append(seg)
        else:
            seg_len = 98304
            end = min(len(raw_all), pos + seg_len)
            seg = raw_all[pos:end]
            # Build exact prev 32 KiB window from raw_parts
            prev_bytes = b"".join(raw_parts[-4:])[-32768:]
            c = zlib.compressobj(6, zlib.DEFLATED, -15, 8, zlib.Z_DEFAULT_STRATEGY, prev_bytes)
            is_last = (end == len(raw_all))
            if is_last:
                def_parts.append(c.compress(seg) + c.flush(zlib.Z_FINISH))
            else:
                def_parts.append(c.compress(seg) + c.flush(zlib.Z_SYNC_FLUSH))
            raw_parts.append(seg)
            pos = end
        step += 1
    return b"".join(raw_parts), b"".join(def_parts)


def gen_multimember_mixed() -> dict:
    """3-member RFC 1952 gzip stream: Member 0 = 4 MiB ASCII JSON, Member 1 = 4 MiB dense binary, Member 2 = 24 KiB short ASCII."""
    m0 = gen_realistic_ascii_json(4 * 1024 * 1024, seed=601)
    m1 = gen_dense_bin256_extinct(4 * 1024 * 1024, seed=602)
    m2 = gen_realistic_ascii_json(24 * 1024, seed=603)
    gz_parts = []
    for raw in (m0, m1, m2):
        c = zlib.compressobj(6, zlib.DEFLATED, -15)
        df = c.compress(raw) + c.flush(zlib.Z_FINISH)
        hdr = b"\x1f\x8b\x08\x00\x00\x00\x00\x00\x00\x03"
        trl = struct.pack("<II", zlib.crc32(raw) & 0xFFFFFFFF, len(raw) & 0xFFFFFFFF)
        gz_parts.append(hdr + df + trl)
    gz = b"".join(gz_parts)
    path = os.path.join(SYNTH_DIR, "adv5f_multimember_mixed.gz")
    with open(path, "wb") as f:
        f.write(gz)
    # Verify multi-member roundtrip
    d = zlib.decompressobj(16 + zlib.MAX_WBITS)
    out = bytearray()
    rem = gz
    members = 0
    while rem:
        d = zlib.decompressobj(16 + zlib.MAX_WBITS)
        out.extend(d.decompress(rem))
        rem = d.unused_data
        members += 1
    assert members == 3 and bytes(out) == m0 + m1 + m2
    return {
        "name": os.path.basename(path),
        "members": members,
        "raw_bytes": len(out),
        "gz_bytes": len(gz),
    }


def main():
    results = []
    print("Generating Suite 4b: 1 new colliding byte every 36 KiB dynamic block (>32K thrash guard)...")
    raw_4b, def_4b = gen_incremental_collision_storm(step_bytes=36 * 1024, n_steps=160, seed=401)
    results.append(write_gz_raw_deflate(os.path.join(SYNTH_DIR, "adv4b_1newbyte_per_36k.gz"), raw_4b, def_4b))

    print("Generating Suite 4c: 1 new colliding byte every 8 KiB dynamic block (<32K thrash guard)...")
    raw_4c, def_4c = gen_incremental_collision_storm(step_bytes=8 * 1024, n_steps=480, seed=402)
    results.append(write_gz_raw_deflate(os.path.join(SYNTH_DIR, "adv4c_1newbyte_per_8k.gz"), raw_4c, def_4c))

    print("Generating Suite 4d: 100% Fixed-Block (BTYPE=01) Pure ASCII JSON...")
    raw_4d, def_4d = gen_all_fixed_ascii(8 * 1024 * 1024, seed=404)
    results.append(write_gz_raw_deflate(os.path.join(SYNTH_DIR, "adv4d_all_fixed_ascii.gz"), raw_4d, def_4d))

    print("Generating Suite 4e: Interleaved Dynamic (192K) + Fixed (16K) Pure ASCII JSON...")
    raw_4e, def_4e = gen_interleaved_dyn_and_fixed_ascii(8 * 1024 * 1024, seed=405)
    results.append(write_gz_raw_deflate(os.path.join(SYNTH_DIR, "adv4e_interleaved_dyn_fix.gz"), raw_4e, def_4e))

    print("Generating Suite 4f: ASCII Dynamic + 64B Colliding Stored Blocks every 96 KiB...")
    raw_4f, def_4f = gen_small_stored_collisions(8 * 1024 * 1024, seed=406)
    results.append(write_gz_raw_deflate(os.path.join(SYNTH_DIR, "adv4f_small_stored_coll.gz"), raw_4f, def_4f))

    print("Generating Suite 5f: Multi-Member Mixed (4M ASCII + 4M Bin + 24K Short)...")
    mm = gen_multimember_mixed()

    print("\n=== Handcrafted Adversarial Suite Manifest ===")
    print(f"{'Name':<36} {'Raw MiB':>8} {'Gz MiB':>7} {'Ratio':>6} {'UniqB':>6} {'FreeB':>6} {'Hi>=80':>6}")
    for m in results:
        print(
            f"{m['name']:<36} {m['raw_bytes']/1048576:8.2f} {m['gz_bytes']/1048576:7.2f} "
            f"{m['ratio']:6.2f} {m['unique_bytes']:6d} {m['free_bytes']:6d} {m['unique_hi_bytes']:6d}"
        )
    print(f"Multi-member: {mm}")


if __name__ == "__main__":
    main()
