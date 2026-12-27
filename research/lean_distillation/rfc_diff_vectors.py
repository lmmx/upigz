#!/usr/bin/env python3
"""Differential RFC 1951/1952 dynamic Huffman & adversarial test suite.

Cross-checks valid real zlib/gzip dynamic Huffman streams, handcrafted RFC 1951
edge-case dynamic blocks, exact Lean reference vectors, and adversarial malformed
streams against both Python stdlib (zlib / gzip) and actual Lean evaluation via
``lake --dir lean env lean`` using ``#eval`` (never ``native_decide``).

Outputs a reproducible JSON receipt to ``research/lean_distillation/rfc_diff_vectors.json``.
"""

from __future__ import annotations

import gzip
import json
import pathlib
import random
import struct
import subprocess
import sys
import tempfile
import time
import zlib
from dataclasses import dataclass
from typing import Dict, List, Optional, Sequence, Tuple

# RFC 1951 §3.2.7 code length alphabet order.
CL_ORDER: List[int] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15]

# RFC 1951 §3.2.5 length base/extra table (codes 257..285).
LENGTH_TABLE: List[Tuple[int, int]] = [
    (3, 0), (4, 0), (5, 0), (6, 0), (7, 0), (8, 0), (9, 0), (10, 0),
    (11, 1), (13, 1), (15, 1), (17, 1), (19, 2), (23, 2), (27, 2), (31, 2),
    (35, 3), (43, 3), (51, 3), (59, 3), (67, 4), (83, 4), (99, 4), (115, 4),
    (131, 5), (163, 5), (195, 5), (227, 5), (258, 0),
]

# RFC 1951 §3.2.5 distance base/extra table (codes 0..29).
DIST_TABLE: List[Tuple[int, int]] = [
    (1, 0), (2, 0), (3, 0), (4, 0), (5, 1), (7, 1), (9, 2), (13, 2),
    (17, 3), (25, 3), (33, 4), (49, 4), (65, 5), (97, 5), (129, 6), (193, 6),
    (257, 7), (385, 7), (513, 8), (769, 8), (1025, 9), (1537, 9), (2049, 10), (3073, 10),
    (4097, 11), (6145, 11), (8193, 12), (12289, 12), (16385, 13), (24577, 13),
]

# Exact reference vectors from lean/Upigz/BitDecoder.lean.
LEAN_VECTOR_MEMBER_1 = bytes([
    31, 139, 8, 0, 0, 0, 0, 0, 0, 255,
    1, 2, 0, 253, 255, 72, 105,
    14, 14, 23, 77, 2, 0, 0, 0,
])
LEAN_VECTOR_PAYLOAD_1 = b"Hi"

LEAN_VECTOR_MEMBER_2 = bytes([
    31, 139, 8, 0, 0, 0, 0, 0, 0, 255,
    75, 76, 2, 66, 0,
    148, 111, 52, 215, 5, 0, 0, 0,
])
LEAN_VECTOR_PAYLOAD_2 = b"ababa"

LEAN_VECTOR_MEMBER_3 = bytes([
    31, 139, 8, 2, 0, 0, 0, 0, 0, 255,
    144, 201,
    13, 193, 1, 9, 0, 0, 0, 128, 160, 177, 245, 127, 67, 33, 46,
    236, 113, 79, 51, 5, 0, 0, 0,
])
LEAN_VECTOR_PAYLOAD_3 = b"cdcdc"


class BitWriter:
    """Exact RFC 1951 bit writer (LSB-first fields, MSB-first Huffman codes)."""

    def __init__(self) -> None:
        self._buf = bytearray()
        self._cur = 0
        self._nbits = 0

    def write_bit(self, bit: int) -> None:
        if bit & 1:
            self._cur |= 1 << self._nbits
        self._nbits += 1
        if self._nbits == 8:
            self._buf.append(self._cur)
            self._cur = 0
            self._nbits = 0

    def write_lsb(self, value: int, nbits: int) -> None:
        for i in range(nbits):
            self.write_bit((value >> i) & 1)

    def write_msb(self, value: int, nbits: int) -> None:
        for i in range(nbits - 1, -1, -1):
            self.write_bit((value >> i) & 1)

    def align_byte(self) -> None:
        if self._nbits:
            self._buf.append(self._cur)
            self._cur = 0
            self._nbits = 0

    def to_bytes(self) -> bytes:
        out = bytearray(self._buf)
        if self._nbits:
            out.append(self._cur)
        return bytes(out)


def canonical_codes(lens: Sequence[int], max_bits: int = 15) -> Dict[int, Tuple[int, int]]:
    """Assign RFC 1951 §3.2.2 canonical MSB codes for non-zero code lengths."""
    bl_count = [0] * (max_bits + 1)
    for l in lens:
        if 0 < l <= max_bits:
            bl_count[l] += 1
    next_code = [0] * (max_bits + 1)
    code = 0
    for bits in range(1, max_bits + 1):
        code = (code + bl_count[bits - 1]) << 1
        next_code[bits] = code
    table: Dict[int, Tuple[int, int]] = {}
    for sym, l in enumerate(lens):
        if l > 0:
            table[sym] = (next_code[l], l)
            next_code[l] += 1
    return table


def make_balanced_pre_lens(used_syms: Sequence[int]) -> List[int]:
    """Construct a Kraft-complete precode length array (max len <= 7) covering used_syms."""
    syms = sorted(set(used_syms))
    if not syms:
        syms = [0]
    all_candidates = list(syms) + [s for s in range(19) if s not in syms]
    n = max(2, len(syms))
    selected = all_candidates[:n]
    # Start from a complete 2-leaf tree [1, 1] and repeatedly split the shallowest leaf
    # until there are `n` leaves. Exact Kraft sum = 1 and max depth <= 5 <= 7 for n <= 19.
    depths = [1, 1]
    while len(depths) < n:
        depths.sort()
        d = depths.pop(0)
        depths.extend([d + 1, d + 1])
    assert max(depths) <= 7
    pre = [0] * 19
    for s, d in zip(selected, depths):
        pre[s] = d
    return pre


def pre_lens_hclen(pre_lens: Sequence[int]) -> int:
    """Smallest HCLEN in [4..19] covering all non-zero entries in CL_ORDER."""
    last = 3
    for i, sym in enumerate(CL_ORDER):
        if pre_lens[sym] != 0:
            last = max(last, i)
    return last + 1


def encode_lens_rle(lens: Sequence[int]) -> List[Tuple[int, int, int]]:
    """RFC 1951 §3.2.7 RLE encoding of code lengths into (sym, extra_bits, extra_val)."""
    out: List[Tuple[int, int, int]] = []
    i = 0
    n = len(lens)
    while i < n:
        val = lens[i]
        run = 1
        while i + run < n and lens[i + run] == val:
            run += 1
        i += run
        if val == 0:
            while run >= 11:
                take = min(run, 138)
                out.append((18, 7, take - 11))
                run -= take
            while run >= 3:
                take = min(run, 10)
                out.append((17, 3, take - 3))
                run -= take
            while run > 0:
                out.append((0, 0, 0))
                run -= 1
        else:
            out.append((val, 0, 0))
            run -= 1
            while run >= 3:
                take = min(run, 6)
                out.append((16, 2, take - 3))
                run -= take
            while run > 0:
                out.append((val, 0, 0))
                run -= 1
    return out


def build_dynamic_deflate(
    lit_lens: Sequence[int],
    dist_lens: Sequence[int],
    tokens: Sequence[Tuple[str, int, int]],
    *,
    cl_tokens: Optional[Sequence[Tuple[int, int, int]]] = None,
    pre_lens: Optional[Sequence[int]] = None,
    hclen: Optional[int] = None,
    bfinal: int = 1,
    btype: int = 2,
    hlit_override: Optional[int] = None,
    hdist_override: Optional[int] = None,
    raw_dist_code: Optional[Tuple[int, int]] = None,
) -> bytes:
    """Build a raw DEFLATE dynamic Huffman block with exact RFC 1951 bit packing."""
    hlit = hlit_override if hlit_override is not None else len(lit_lens)
    hdist = hdist_override if hdist_override is not None else len(dist_lens)
    combined = list(lit_lens) + list(dist_lens)
    if cl_tokens is None:
        cl_tokens = encode_lens_rle(combined)
    if pre_lens is None:
        used = [sym for sym, _, _ in cl_tokens]
        pre_lens = make_balanced_pre_lens(used)
    if hclen is None:
        hclen = pre_lens_hclen(pre_lens)

    pre_tbl = canonical_codes(pre_lens, max_bits=7)
    lit_tbl = canonical_codes(lit_lens, max_bits=15)
    dist_tbl = canonical_codes(dist_lens, max_bits=15)

    bw = BitWriter()
    bw.write_bit(bfinal)
    bw.write_lsb(btype, 2)
    bw.write_lsb(hlit - 257, 5)
    bw.write_lsb(hdist - 1, 5)
    bw.write_lsb(hclen - 4, 4)
    for i in range(hclen):
        bw.write_lsb(pre_lens[CL_ORDER[i]], 3)

    for sym, ebits, eval_ in cl_tokens:
        code, clen = pre_tbl[sym]
        bw.write_msb(code, clen)
        if ebits:
            bw.write_lsb(eval_, ebits)

    for kind, a, b in tokens:
        if kind == "lit":
            code, clen = lit_tbl[a]
            bw.write_msb(code, clen)
        elif kind == "eob":
            code, clen = lit_tbl[256]
            bw.write_msb(code, clen)
        elif kind == "ref":
            length, dist = a, b
            # Find length symbol
            lsym = None
            for idx, (base, ebits) in enumerate(LENGTH_TABLE):
                hi = base + (1 << ebits) - 1
                if base <= length <= hi:
                    lsym = 257 + idx
                    l_extra_bits = ebits
                    l_extra_val = length - base
                    break
            if lsym is None:
                raise ValueError(f"Bad match length {length}")
            code, clen = lit_tbl[lsym]
            bw.write_msb(code, clen)
            if l_extra_bits:
                bw.write_lsb(l_extra_val, l_extra_bits)
            if raw_dist_code is not None:
                d_code, d_len = raw_dist_code
                bw.write_msb(d_code, d_len)
            else:
                dsym = None
                for idx, (base, ebits) in enumerate(DIST_TABLE):
                    hi = base + (1 << ebits) - 1
                    if base <= dist <= hi:
                        dsym = idx
                        d_extra_bits = ebits
                        d_extra_val = dist - base
                        break
                if dsym is None:
                    raise ValueError(f"Bad match distance {dist}")
                code, clen = dist_tbl[dsym]
                bw.write_msb(code, clen)
                if d_extra_bits:
                    bw.write_lsb(d_extra_val, d_extra_bits)
        else:
            raise ValueError(f"Unknown token kind {kind}")

    return bw.to_bytes()


def make_gzip_member(
    deflate_bytes: bytes,
    payload: bytes,
    *,
    flg: int = 0,
    mtime: int = 0,
    xfl: int = 0,
    os_byte: int = 255,
    extra: bytes = b"",
    fname: Optional[bytes] = None,
    fcomment: Optional[bytes] = None,
    fhcrc: bool = False,
    fhcrc_flip: bool = False,
    crc_override: Optional[int] = None,
    isize_override: Optional[int] = None,
    trailer_truncate: int = 0,
    trailing_bytes: bytes = b"",
) -> bytes:
    """Wrap raw DEFLATE bytes into an RFC 1952 gzip member."""
    hdr = bytearray(b"\x1f\x8b\x08")
    actual_flg = flg
    if extra:
        actual_flg |= 0x04
    if fname is not None:
        actual_flg |= 0x08
    if fcomment is not None:
        actual_flg |= 0x10
    if fhcrc:
        actual_flg |= 0x02
    hdr.append(actual_flg)
    hdr.extend(struct.pack("<IBB", mtime & 0xFFFFFFFF, xfl & 0xFF, os_byte & 0xFF))
    if extra:
        hdr.extend(struct.pack("<H", len(extra)))
        hdr.extend(extra)
    if fname is not None:
        hdr.extend(fname + b"\x00")
    if fcomment is not None:
        hdr.extend(fcomment + b"\x00")
    if fhcrc:
        hcrc = zlib.crc32(hdr) & 0xFFFF
        if fhcrc_flip:
            hcrc ^= 1
        hdr.extend(struct.pack("<H", hcrc))

    crc = (zlib.crc32(payload) & 0xFFFFFFFF) if crc_override is None else (crc_override & 0xFFFFFFFF)
    isize = (len(payload) & 0xFFFFFFFF) if isize_override is None else (isize_override & 0xFFFFFFFF)
    trailer = struct.pack("<II", crc, isize)
    if trailer_truncate > 0:
        trailer = trailer[: max(0, len(trailer) - trailer_truncate)]
    return bytes(hdr) + deflate_bytes + trailer + trailing_bytes


def deflate_first_btypes(gzip_bytes: bytes) -> List[int]:
    """Extract the BTYPE of the first block of every gzip member in a stream (best effort)."""
    btypes: List[int] = []
    pos = 0
    while pos + 10 <= len(gzip_bytes):
        if gzip_bytes[pos : pos + 3] != b"\x1f\x8b\x08":
            break
        flg = gzip_bytes[pos + 3]
        hp = pos + 10
        if flg & 0x04:
            if hp + 2 > len(gzip_bytes):
                break
            xlen = struct.unpack_from("<H", gzip_bytes, hp)[0]
            hp += 2 + xlen
        if flg & 0x08:
            z = gzip_bytes.find(b"\x00", hp)
            if z < 0:
                break
            hp = z + 1
        if flg & 0x10:
            z = gzip_bytes.find(b"\x00", hp)
            if z < 0:
                break
            hp = z + 1
        if flg & 0x02:
            hp += 2
        if hp >= len(gzip_bytes):
            break
        btypes.append((gzip_bytes[hp] >> 1) & 0x03)
        # Advance to end of member using zlib decompressobj.
        d = zlib.decompressobj(wbits=16 + 15)
        try:
            _ = d.decompress(gzip_bytes[pos:])
        except zlib.error:
            break
        if not d.eof:
            break
        consumed = len(gzip_bytes) - pos - len(d.unused_data)
        if consumed <= 0:
            break
        pos += consumed
    return btypes


def zlib_gzip_compress(payload: bytes, level: int) -> bytes:
    c = zlib.compressobj(level=level, method=zlib.DEFLATED, wbits=16 + 15)
    return c.compress(payload) + c.flush()


def rewrite_gzip_with_all_headers(gz: bytes, payload: bytes) -> bytes:
    """Take a real zlib gzip stream and re-wrap its raw DEFLATE payload with FEXTRA+FNAME+FCOMMENT+FHCRC."""
    assert gz[:3] == b"\x1f\x8b\x08" and gz[3] == 0
    deflate_raw = gz[10:-8]
    return make_gzip_member(
        deflate_raw,
        payload,
        extra=b"UP\x02\x00xy",
        fname=b"sample.bin",
        fcomment=b"rfc1952 header test",
        fhcrc=True,
        mtime=1700000000,
        xfl=2,
        os_byte=3,
    )


def make_fixed_block_raw(lit_code_seq: Sequence[Tuple[int, int]], bfinal: int = 1) -> bytes:
    """Build a fixed Huffman block (BTYPE=01) from raw (msb_code, nbits) pairs."""
    bw = BitWriter()
    bw.write_bit(bfinal)
    bw.write_lsb(1, 2)
    for code, nbits in lit_code_seq:
        bw.write_msb(code, nbits)
    return bw.to_bytes()


def build_stored_block_raw(data: bytes, bfinal: int = 1) -> bytes:
    bw = BitWriter()
    bw.write_bit(bfinal)
    bw.write_lsb(0, 2)
    bw.align_byte()
    n = len(data)
    out = bytearray(bw.to_bytes())
    out.extend(struct.pack("<HH", n, n ^ 0xFFFF))
    out.extend(data)
    return bytes(out)


def complete_lit_lens_for_symbols(present_syms_and_lens: Dict[int, int], total_len: int = 257) -> List[int]:
    lens = [0] * total_len
    for s, l in present_syms_and_lens.items():
        lens[s] = l
    return lens


@dataclass
class VectorCase:
    name: str
    category: str
    expected_valid: bool
    data: bytes
    expected_payload: Optional[bytes] = None
    notes: str = ""
    strictness_note: Optional[str] = None
    btypes: Optional[List[int]] = None
    chunk_bytes: int = 64
    fake_hdr_offset: Optional[int] = None
    single_member_checks: bool = False
    min_blocks: int = 1
    require_dynamic_block: bool = False


def build_vectors() -> List[VectorCase]:
    cases: List[VectorCase] = []

    # --- A. Real zlib dynamic Huffman streams across levels 1, 6, 9 ---
    prose_payload = (
        b"The quick brown fox jumps over the lazy dog while the parallel gzip "
        b"decoder validates dynamic Huffman code tables, repeat codes 16/17/18, "
        b"overlapping LZ77 back-references, CRC-32 combining, and ISIZE trailers. "
        b"The quick brown fox checks every block boundary!"
    )
    json_payload = (
        b'[{"id":1,"k":"alpha","v":101,"t":"ok"},{"id":2,"k":"beta","v":202,"t":"ok"},'
        b'{"id":3,"k":"gamma","v":303,"t":"warn"},{"id":4,"k":"delta","v":404,"t":"ok"},'
        b'{"id":5,"k":"epsilon","v":505,"t":"err"},{"id":6,"k":"zeta","v":606,"t":"ok"}]'
    )
    rng = random.Random(20261227)
    # Skewed binary alphabet so zlib picks dynamic Huffman (BTYPE=10) at levels 1, 6, 9.
    skewed_alphabet = (
        [0] * 18 + [1] * 14 + [2] * 10 + [3] * 8 + [4] * 6 + [5] * 5 + [6] * 4 + [7] * 3
        + list(range(8, 32))
    )
    bin_payload = bytes(rng.choice(skewed_alphabet) for _ in range(220))
    # Repetitive RLE & short-distance overlapping matches (dist=1, 2, 3, 7).
    rle_payload = (
        b"A" * 32 + b"XY" * 20 + b"PQR" * 14 + b"0123456" * 8
        + b"B" * 28 + b"Z9" * 16 + b"MNO" * 14 + b"7654321" * 8
        + b"The quick brown fox jumps over the lazy dog with dynamic Huffman coding "
        + b"and checks every repeat code 16, 17, 18 across HLIT|HDIST boundaries! "
        + b"C" * 24 + b"kL" * 14 + b"uvw" * 12 + b"abcdefg" * 6
    )

    for label, payload in [
        ("prose", prose_payload),
        ("json", json_payload),
        ("skewed_bin", bin_payload),
        ("rle_overlap", rle_payload),
    ]:
        for level in (1, 6, 9):
            gz = zlib_gzip_compress(payload, level)
            bts = deflate_first_btypes(gz)
            assert 2 in bts, f"Expected dynamic Huffman (BTYPE=2) for zlib_{label}_L{level}, got {bts}"
            cases.append(VectorCase(
                name=f"zlib_{label}_L{level}",
                category="valid_zlib_dynamic",
                expected_valid=True,
                data=gz,
                expected_payload=payload,
                btypes=bts,
                notes=f"Real zlib.compressobj(level={level}, wbits=31), first-block BTYPE={bts}",
            ))

    # Multi-member concatenated real zlib dynamic gzip (levels 1 + 6 + 9).
    m1 = zlib_gzip_compress(prose_payload, 1)
    m2 = zlib_gzip_compress(json_payload, 6)
    m3 = zlib_gzip_compress(bin_payload, 9)
    multi_data = m1 + m2 + m3
    multi_payload = prose_payload + json_payload + bin_payload
    multi_bts = deflate_first_btypes(multi_data)
    assert all(b == 2 for b in multi_bts), f"Expected all dynamic members, got {multi_bts}"
    cases.append(VectorCase(
        name="zlib_multimember_L1_L6_L9",
        category="valid_zlib_dynamic",
        expected_valid=True,
        data=multi_data,
        expected_payload=multi_payload,
        btypes=multi_bts,
        notes="3 concatenated real zlib dynamic members across levels 1, 6, 9",
    ))

    # Real zlib dynamic gzip with FEXTRA + FNAME + FCOMMENT + FHCRC all enabled.
    all_hdr_payload = prose_payload
    all_hdr_gz = rewrite_gzip_with_all_headers(zlib_gzip_compress(all_hdr_payload, 6), all_hdr_payload)
    all_hdr_bts = deflate_first_btypes(all_hdr_gz)
    assert 2 in all_hdr_bts
    cases.append(VectorCase(
        name="zlib_all_headers_fhcrc",
        category="valid_zlib_dynamic",
        expected_valid=True,
        data=all_hdr_gz,
        expected_payload=all_hdr_payload,
        btypes=all_hdr_bts,
        notes="Real zlib dynamic stream with FEXTRA + FNAME + FCOMMENT + FHCRC all enabled",
    ))

    # --- B. Handcrafted RFC 1951 edge-case dynamic streams ---
    # 1. Repeat code 16 (copy previous non-zero length 3..6 times).
    #    LitLen: 0..3 -> len 2? No, 4 symbols of len 2 -> Kraft=1.
    #    Use 257 litLen entries: 'a'(97)=2, 'b'(98)=2, 'c'(99)=2, EOB(256)=2 -> no repeat-16 for 4 isolated.
    #    Better: symbols 97,98,99,100 all len 3, 101..103 len 3, 256 len 3 -> 8 symbols of len 3 (Kraft=1).
    lit_rep16 = [0] * 257
    for s in [97, 98, 99, 100, 101, 102, 103, 256]:
        lit_rep16[s] = 3
    # Manually emit cl_tokens with explicit repeat code 16 (97=3, rep16 x 6 covers 98..103).
    cl_rep16 = (
        encode_lens_rle(lit_rep16[:97])
        + [(3, 0, 0), (16, 2, 3)]  # 3 once, then repeated 6 times -> 97..103 = 3
        + encode_lens_rle(lit_rep16[104:256])
        + [(3, 0, 0), (0, 0, 0)]   # sym 256 = 3, dist[0] = 0
    )
    assert any(s == 16 for s, _, _ in cl_rep16)
    d_rep16 = build_dynamic_deflate(
        lit_rep16, [0],
        [("lit", ord("a"), 0), ("lit", ord("b"), 0), ("lit", ord("g"), 0), ("eob", 0, 0)],
        cl_tokens=cl_rep16,
    )
    cases.append(VectorCase(
        name="hand_dyn_repeat_16",
        category="valid_handcrafted_dynamic",
        expected_valid=True,
        data=make_gzip_member(d_rep16, b"abg"),
        expected_payload=b"abg",
        btypes=[2],
        notes="Explicit precode repeat symbol 16 (copies len=3 six times across 98..103)",
    ))

    # 2. Repeat code 17 (zero run length 3..10).
    lit_rep17 = [0] * 257
    lit_rep17[97] = 1  # 'a'
    lit_rep17[256] = 1  # EOB
    # Build explicit cl_tokens using ONLY symbol 17 for zeros (no 18).
    def zeros_with_17(count: int) -> List[Tuple[int, int, int]]:
        res: List[Tuple[int, int, int]] = []
        while count >= 3:
            take = min(count, 10)
            res.append((17, 3, take - 3))
            count -= take
        while count > 0:
            res.append((0, 0, 0))
            count -= 1
        return res

    cl_rep17 = zeros_with_17(97) + [(1, 0, 0)] + zeros_with_17(256 - 98) + [(1, 0, 0), (0, 0, 0)]
    assert any(s == 17 for s, _, _ in cl_rep17) and all(s != 18 for s, _, _ in cl_rep17)
    d_rep17 = build_dynamic_deflate(
        lit_rep17, [0],
        [("lit", ord("a"), 0), ("eob", 0, 0)],
        cl_tokens=cl_rep17,
    )
    cases.append(VectorCase(
        name="hand_dyn_repeat_17",
        category="valid_handcrafted_dynamic",
        expected_valid=True,
        data=make_gzip_member(d_rep17, b"a"),
        expected_payload=b"a",
        btypes=[2],
        notes="Explicit precode repeat symbol 17 (3..10 zeros, no code 18)",
    ))

    # 3. Repeat code 18 (zero run length 11..138).
    lit_rep18 = [0] * 257
    lit_rep18[65] = 1
    lit_rep18[256] = 1
    cl_rep18 = [(18, 7, 65 - 11), (1, 0, 0), (18, 7, 138 - 11), (18, 7, (256 - 66 - 138) - 11), (1, 0, 0), (0, 0, 0)]
    assert any(s == 18 for s, _, _ in cl_rep18)
    d_rep18 = build_dynamic_deflate(
        lit_rep18, [0],
        [("lit", ord("A"), 0), ("eob", 0, 0)],
        cl_tokens=cl_rep18,
    )
    cases.append(VectorCase(
        name="hand_dyn_repeat_18",
        category="valid_handcrafted_dynamic",
        expected_valid=True,
        data=make_gzip_member(d_rep18, b"A"),
        expected_payload=b"A",
        btypes=[2],
        notes="Explicit precode repeat symbol 18 (11..138 zeros, including max run 138)",
    ))

    # 4. Cross-boundary HLIT | HDIST repeat (repeat-16 crossing from litLen[256] into dist[0..3]).
    #    LitLen: 257 entries, sym 97('a')=2, sym 98('b')=2, sym 256(EOB)=2, sym 257(len=3)=2 (need HLIT=258!).
    #    Dist: 4 entries, all len=2 (Kraft=1).
    #    Repeat-16 after sym 257(=2) repeats length 2 four times, filling dist[0], dist[1], dist[2], dist[3]!
    #    Wait: sym 256=2, sym 257=2, then rep16 with extra=1 (count=4) crosses boundary into dist[0..3]!
    lit_cross = [0] * 258
    lit_cross[97] = 2
    lit_cross[98] = 2
    lit_cross[256] = 2
    lit_cross[257] = 2  # length 3
    dist_cross = [2, 2, 2, 2]  # dists 1, 2, 3, 4 (all Kraft-complete: 4 * 2^-2 = 1)
    cl_cross = (
        encode_lens_rle(lit_cross[:256])
        + [(2, 0, 0), (16, 2, 2)]  # 256=2, then 5 copies -> 257=2 and dist[0..3]=2!
    )
    # Sanity check total decoded lengths = 258 + 4 = 262
    total_cross = 256 + 1 + 5
    assert total_cross == len(lit_cross) + len(dist_cross)
    d_cross = build_dynamic_deflate(
        lit_cross, dist_cross,
        [("lit", ord("a"), 0), ("lit", ord("b"), 0), ("ref", 3, 2), ("eob", 0, 0)],
        cl_tokens=cl_cross,
    )
    cases.append(VectorCase(
        name="hand_dyn_cross_hlit_hdist_repeat16",
        category="valid_handcrafted_dynamic",
        expected_valid=True,
        data=make_gzip_member(d_cross, b"ababa"),
        expected_payload=b"ababa",
        btypes=[2],
        notes="Repeat-16 crosses HLIT|HDIST boundary (covers litLen[257] and dist[0..3])",
    ))

    # 5. Cross-boundary HLIT | HDIST zero repeat-17 (starts at litLen[257], covers dist[0..2]).
    lit_cross17 = [0] * 258
    lit_cross17[97] = 1
    lit_cross17[256] = 1
    dist_cross17 = [0, 0, 0]
    cl_cross17 = (
        encode_lens_rle(lit_cross17[:256])
        + [(1, 0, 0), (17, 3, 1)]  # 256=1, then 4 zeros -> 257=0, dist[0..2]=0
    )
    d_cross17 = build_dynamic_deflate(
        lit_cross17, dist_cross17,
        [("lit", ord("a"), 0), ("lit", ord("a"), 0), ("eob", 0, 0)],
        cl_tokens=cl_cross17,
    )
    cases.append(VectorCase(
        name="hand_dyn_cross_hlit_hdist_repeat17",
        category="valid_handcrafted_dynamic",
        expected_valid=True,
        data=make_gzip_member(d_cross17, b"aa"),
        expected_payload=b"aa",
        btypes=[2],
        notes="Repeat-17 crosses HLIT|HDIST boundary (zeroes litLen[257] and dist[0..2])",
    ))

    # 6. Single-symbol length-1 EOB-only lit/len tree (empty payload!).
    lit_eob_only = [0] * 257
    lit_eob_only[256] = 1
    d_eob_only = build_dynamic_deflate(lit_eob_only, [0], [("eob", 0, 0)])
    cases.append(VectorCase(
        name="hand_dyn_single_sym_eob_only",
        category="valid_handcrafted_dynamic",
        expected_valid=True,
        data=make_gzip_member(d_eob_only, b""),
        expected_payload=b"",
        btypes=[2],
        notes="RFC 1951 single-symbol len-1 lit/len tree (EOB 256 only, empty payload) + empty dist tree",
    ))

    # 7. Empty distance tree (literals-only dynamic block).
    lit_only = [0] * 257
    lit_only[ord("x")] = 2
    lit_only[ord("y")] = 2
    lit_only[ord("z")] = 2
    lit_only[256] = 2
    d_empty_dist = build_dynamic_deflate(
        lit_only, [0],
        [("lit", ord("x"), 0), ("lit", ord("y"), 0), ("lit", ord("z"), 0), ("eob", 0, 0)],
    )
    cases.append(VectorCase(
        name="hand_dyn_empty_dist_tree",
        category="valid_handcrafted_dynamic",
        expected_valid=True,
        data=make_gzip_member(d_empty_dist, b"xyz"),
        expected_payload=b"xyz",
        btypes=[2],
        notes="Dynamic block with all-zero (empty) distance tree, literals only",
    ))

    # 8. Single-symbol length-1 distance tree (RFC 1951 special case, dist=1 RLE).
    lit_sdist = [0] * 258
    lit_sdist[ord("Q")] = 2
    lit_sdist[ord("R")] = 2
    lit_sdist[256] = 2
    lit_sdist[257] = 2  # len=3
    d_single_dist = build_dynamic_deflate(
        lit_sdist, [1],  # single symbol dist=0 (distance 1) with len=1
        [("lit", ord("Q"), 0), ("ref", 3, 1), ("lit", ord("R"), 0), ("eob", 0, 0)],
    )
    cases.append(VectorCase(
        name="hand_dyn_single_sym_dist_len1",
        category="valid_handcrafted_dynamic",
        expected_valid=True,
        data=make_gzip_member(d_single_dist, b"QQQQR"),
        expected_payload=b"QQQQR",
        btypes=[2],
        notes="Single-symbol length-1 distance tree (RFC 1951 §3.2.7), dist=1 overlapping match",
    ))

    # 9. Max code length 15 (Kraft-complete skewed chain 1, 2, ..., 14, 15, 15).
    lit_max15 = [0] * 257
    for idx, l in enumerate(range(1, 15)):
        lit_max15[65 + idx] = l  # 'A'..'N' -> lengths 1..14
    lit_max15[65 + 14] = 15      # 'O' -> length 15
    lit_max15[256] = 15          # EOB -> length 15
    d_max15 = build_dynamic_deflate(
        lit_max15, [0],
        [("lit", 65, 0), ("lit", 65 + 13, 0), ("lit", 65 + 14, 0), ("eob", 0, 0)],
    )
    cases.append(VectorCase(
        name="hand_dyn_max_codelen_15",
        category="valid_handcrafted_dynamic",
        expected_valid=True,
        data=make_gzip_member(d_max15, b"ANO"),
        expected_payload=b"ANO",
        btypes=[2],
        notes="Kraft-complete dynamic lit/len tree hitting exact RFC 1951 max code length 15",
    ))

    # 10. Explicit dynamic overlapping matches at dist=1, 2, 3, 7.
    # Use lit_lens length 262: 4 syms at len 3 (A,B,256,258=len4) + 8 syms at len 4 (C,D,E,F,G,259=len5,260=len6,261=len7).
    # Kraft: 4/8 + 8/16 = 1!
    lit_ov = [0] * 262
    for s in [65, 66, 256, 258]:
        lit_ov[s] = 3
    for s in [67, 68, 69, 70, 71, 259, 260, 261]:
        lit_ov[s] = 4
    # dists 1, 2, 3, 7 -> dist codes 0, 1, 2, 5 (base 7, extra 1, val 0)
    dist_ov = [2, 2, 2, 0, 0, 2]  # 4 * 2^-2 = 1
    ov_tokens = [
        ("lit", 65, 0), ("ref", 4, 1),
        ("lit", 66, 0), ("lit", 67, 0), ("ref", 5, 2),
        ("lit", 68, 0), ("lit", 69, 0), ("lit", 70, 0), ("ref", 6, 3),
        ("lit", 65, 0), ("lit", 66, 0), ("lit", 67, 0), ("lit", 68, 0),
        ("lit", 69, 0), ("lit", 70, 0), ("lit", 71, 0), ("ref", 7, 7),
        ("eob", 0, 0),
    ]
    ov_payload = b"AAAAA" + b"BCBCBCB" + b"DEFDEFDEF" + b"ABCDEFGABCDEFG"
    d_ov = build_dynamic_deflate(lit_ov, dist_ov, ov_tokens)
    cases.append(VectorCase(
        name="hand_dyn_overlapping_d1_d2_d3_d7",
        category="valid_handcrafted_dynamic",
        expected_valid=True,
        data=make_gzip_member(d_ov, ov_payload),
        expected_payload=ov_payload,
        btypes=[2],
        notes="Handcrafted dynamic block with explicit overlapping matches at dist=1, 2, 3, 7",
    ))

    # --- C. Exact Lean reference vectors ---
    cases.append(VectorCase(
        name="lean_vectorMember1_stored",
        category="valid_lean_reference",
        expected_valid=True,
        data=LEAN_VECTOR_MEMBER_1,
        expected_payload=LEAN_VECTOR_PAYLOAD_1,
        btypes=[0],
        notes="Exact BitDecoder.vectorMember1 (stored block BTYPE=00)",
    ))
    cases.append(VectorCase(
        name="lean_vectorMember2_fixed",
        category="valid_lean_reference",
        expected_valid=True,
        data=LEAN_VECTOR_MEMBER_2,
        expected_payload=LEAN_VECTOR_PAYLOAD_2,
        btypes=[1],
        notes="Exact BitDecoder.vectorMember2 (fixed Huffman BTYPE=01, overlapping match)",
    ))
    cases.append(VectorCase(
        name="lean_vectorMember3_dynamic_fhcrc",
        category="valid_lean_reference",
        expected_valid=True,
        data=LEAN_VECTOR_MEMBER_3,
        expected_payload=LEAN_VECTOR_PAYLOAD_3,
        btypes=[2],
        notes="Exact BitDecoder.vectorMember3 (dynamic Huffman BTYPE=10 + FHCRC)",
    ))
    cases.append(VectorCase(
        name="lean_three_member_concat",
        category="valid_lean_reference",
        expected_valid=True,
        data=LEAN_VECTOR_MEMBER_1 + LEAN_VECTOR_MEMBER_2 + LEAN_VECTOR_MEMBER_3,
        expected_payload=LEAN_VECTOR_PAYLOAD_1 + LEAN_VECTOR_PAYLOAD_2 + LEAN_VECTOR_PAYLOAD_3,
        btypes=[0, 1, 2],
        notes="Exact concatenation vectorMember1 ++ vectorMember2 ++ vectorMember3",
    ))

    # --- D. Adversarial malformed streams (all failure classes) ---
    # Helpers for building valid minimal dynamic trees
    valid_lit = [0] * 257
    valid_lit[65] = 1
    valid_lit[256] = 1
    valid_dist = [0]

    # 1. Oversubscribed precode (3 symbols of len 1).
    bad_pre_over = [0] * 19
    bad_pre_over[0] = 1
    bad_pre_over[1] = 1
    bad_pre_over[2] = 1
    bw = BitWriter()
    bw.write_bit(1)
    bw.write_lsb(2, 2)
    bw.write_lsb(0, 5)   # HLIT=257
    bw.write_lsb(0, 5)   # HDIST=1
    bw.write_lsb(15, 4)  # HCLEN=19
    for s in CL_ORDER:
        bw.write_lsb(bad_pre_over[s], 3)
    bw.write_msb(0, 8)
    cases.append(VectorCase(
        name="adv_oversubscribed_precode",
        category="adversarial_malformed",
        expected_valid=False,
        data=make_gzip_member(bw.to_bytes(), b""),
        notes="Precode tree has 3 symbols of length 1 (Kraft sum = 3/2 > 1)",
    ))

    # 2. Oversubscribed litLen (3 symbols of len 1).
    lit_over = [0] * 257
    lit_over[65] = 1
    lit_over[66] = 1
    lit_over[256] = 1
    # build_dynamic_deflate still writes header bits; canonical_codes handles it for packing.
    d_lit_over = build_dynamic_deflate(lit_over, valid_dist, [("eob", 0, 0)])
    cases.append(VectorCase(
        name="adv_oversubscribed_litlen",
        category="adversarial_malformed",
        expected_valid=False,
        data=make_gzip_member(d_lit_over, b""),
        notes="LitLen tree has 3 symbols of length 1 (Kraft sum = 3/2 > 1)",
    ))

    # 3. Oversubscribed dist (3 symbols of len 1).
    d_dist_over = build_dynamic_deflate(valid_lit, [1, 1, 1], [("eob", 0, 0)])
    cases.append(VectorCase(
        name="adv_oversubscribed_dist",
        category="adversarial_malformed",
        expected_valid=False,
        data=make_gzip_member(d_dist_over, b""),
        notes="Dist tree has 3 symbols of length 1 (Kraft sum = 3/2 > 1)",
    ))

    # 4. Incomplete precode (only 1 symbol of len 1).
    bad_pre_inc = [0] * 19
    bad_pre_inc[0] = 1
    bw = BitWriter()
    bw.write_bit(1)
    bw.write_lsb(2, 2)
    bw.write_lsb(0, 5)
    bw.write_lsb(0, 5)
    bw.write_lsb(15, 4)
    for s in CL_ORDER:
        bw.write_lsb(bad_pre_inc[s], 3)
    bw.write_msb(0, 8)
    cases.append(VectorCase(
        name="adv_incomplete_precode",
        category="adversarial_malformed",
        expected_valid=False,
        data=make_gzip_member(bw.to_bytes(), b""),
        notes="Precode tree has only 1 symbol of length 1 (Kraft sum = 1/2 < 1)",
    ))

    # 5. Incomplete litLen (2 symbols of len 2 -> Kraft sum = 1/2 < 1).
    lit_inc = [0] * 257
    lit_inc[65] = 2
    lit_inc[256] = 2
    d_lit_inc = build_dynamic_deflate(lit_inc, valid_dist, [("eob", 0, 0)])
    cases.append(VectorCase(
        name="adv_incomplete_litlen",
        category="adversarial_malformed",
        expected_valid=False,
        data=make_gzip_member(d_lit_inc, b""),
        notes="LitLen tree has 2 symbols of length 2 (Kraft sum = 1/2 < 1)",
    ))

    # 6. Incomplete dist (2 symbols of len 2 -> Kraft sum = 1/2 < 1).
    d_dist_inc = build_dynamic_deflate(valid_lit, [2, 2], [("eob", 0, 0)])
    cases.append(VectorCase(
        name="adv_incomplete_dist",
        category="adversarial_malformed",
        expected_valid=False,
        data=make_gzip_member(d_dist_inc, b""),
        notes="Dist tree has 2 symbols of length 2 (Kraft sum = 1/2 < 1)",
    ))

    # 7. Missing EOB 256 (litLen[256] = 0, complete tree on 'A' and 'B').
    lit_no_eob = [0] * 257
    lit_no_eob[65] = 1
    lit_no_eob[66] = 1
    d_no_eob = build_dynamic_deflate(lit_no_eob, valid_dist, [("lit", 65, 0), ("lit", 66, 0)])
    cases.append(VectorCase(
        name="adv_missing_eob_256",
        category="adversarial_malformed",
        expected_valid=False,
        data=make_gzip_member(d_no_eob, b"AB"),
        notes="Complete litLen tree with code length 0 for EOB symbol 256",
    ))

    # 8. HLIT > 286 (287 and 288).
    for bad_hlit in (287, 288):
        lit_bad = [0] * bad_hlit
        lit_bad[65] = 1
        lit_bad[256] = 1
        d_bad_hlit = build_dynamic_deflate(lit_bad, valid_dist, [("eob", 0, 0)], hlit_override=bad_hlit)
        cases.append(VectorCase(
            name=f"adv_hlit_{bad_hlit}",
            category="adversarial_malformed",
            expected_valid=False,
            data=make_gzip_member(d_bad_hlit, b""),
            notes=f"Invalid HLIT={bad_hlit} (> 286)",
        ))

    # 9. HDIST > 30 (31 and 32).
    for bad_hdist in (31, 32):
        dist_bad = [0] * bad_hdist
        d_bad_hdist = build_dynamic_deflate(valid_lit, dist_bad, [("eob", 0, 0)], hdist_override=bad_hdist)
        cases.append(VectorCase(
            name=f"adv_hdist_{bad_hdist}",
            category="adversarial_malformed",
            expected_valid=False,
            data=make_gzip_member(d_bad_hdist, b""),
            notes=f"Invalid HDIST={bad_hdist} (> 30)",
        ))

    # 10. Repeat-16 at index 0.
    cl_rep16_0 = [(16, 2, 0), (1, 0, 0)]
    d_rep16_0 = build_dynamic_deflate(valid_lit, valid_dist, [("eob", 0, 0)], cl_tokens=cl_rep16_0)
    cases.append(VectorCase(
        name="adv_repeat16_at_index_0",
        category="adversarial_malformed",
        expected_valid=False,
        data=make_gzip_member(d_rep16_0, b""),
        notes="Repeat code 16 emitted before any previous code length exists",
    ))

    # 11. Repeat overflow (16, 17, 18).
    # Total lengths = 257 + 1 = 258.
    cl_ov16 = encode_lens_rle(valid_lit) + [(16, 2, 0)]  # needs 3 more, only 1 left
    d_ov16 = build_dynamic_deflate(valid_lit, valid_dist, [("eob", 0, 0)], cl_tokens=cl_ov16)
    cases.append(VectorCase(
        name="adv_repeat16_overflow",
        category="adversarial_malformed",
        expected_valid=False,
        data=make_gzip_member(d_ov16, b""),
        notes="Repeat code 16 overflows HLIT+HDIST=258 (257 + 3 = 260)",
    ))

    cl_ov17 = encode_lens_rle(valid_lit) + [(17, 3, 0)]  # needs 3 more, only 1 left
    d_ov17 = build_dynamic_deflate(valid_lit, valid_dist, [("eob", 0, 0)], cl_tokens=cl_ov17)
    cases.append(VectorCase(
        name="adv_repeat17_overflow",
        category="adversarial_malformed",
        expected_valid=False,
        data=make_gzip_member(d_ov17, b""),
        notes="Repeat code 17 overflows HLIT+HDIST=258 (257 + 3 = 260)",
    ))

    cl_ov18 = encode_lens_rle(valid_lit) + [(18, 7, 0)]  # needs 11 more, only 1 left
    d_ov18 = build_dynamic_deflate(valid_lit, valid_dist, [("eob", 0, 0)], cl_tokens=cl_ov18)
    cases.append(VectorCase(
        name="adv_repeat18_overflow",
        category="adversarial_malformed",
        expected_valid=False,
        data=make_gzip_member(d_ov18, b""),
        notes="Repeat code 18 overflows HLIT+HDIST=258 (257 + 11 = 268)",
    ))

    # 12. Reserved lit/len 286, 287 (fixed Huffman: 8-bit MSB codes 198, 199)
    #     and reserved dist 30, 31 (fixed Huffman: 5-bit MSB codes 30, 31).
    cases.append(VectorCase(
        name="adv_reserved_litlen_286",
        category="adversarial_malformed",
        expected_valid=False,
        data=make_gzip_member(make_fixed_block_raw([(198, 8), (0, 7)]), b""),
        notes="Fixed Huffman reserved lit/len symbol 286 (8-bit MSB code 198)",
    ))
    cases.append(VectorCase(
        name="adv_reserved_litlen_287",
        category="adversarial_malformed",
        expected_valid=False,
        data=make_gzip_member(make_fixed_block_raw([(199, 8), (0, 7)]), b""),
        notes="Fixed Huffman reserved lit/len symbol 287 (8-bit MSB code 199)",
    ))
    # For reserved dist 30/31: emit literal 'a' (48+97=145, 8 bits), len=3 (sym 257 => 7-bit code 1),
    # then 5-bit dist code 30 or 31, then EOB (7-bit code 0).
    for dsym in (30, 31):
        cases.append(VectorCase(
            name=f"adv_reserved_dist_{dsym}",
            category="adversarial_malformed",
            expected_valid=False,
            data=make_gzip_member(make_fixed_block_raw([(145, 8), (1, 7), (dsym, 5), (0, 7)]), b"a"),
            notes=f"Fixed Huffman reserved distance code {dsym}",
        ))

    # 13. BTYPE = 11.
    cases.append(VectorCase(
        name="adv_btype_11",
        category="adversarial_malformed",
        expected_valid=False,
        data=make_gzip_member(bytes([0x07, 0x00]), b""),
        notes="Reserved DEFLATE block header BTYPE=11",
    ))

    # 14. Bad FHCRC (1-bit flip).
    cases.append(VectorCase(
        name="adv_bad_fhcrc",
        category="adversarial_malformed",
        expected_valid=False,
        data=make_gzip_member(d_eob_only, b"", fhcrc=True, fhcrc_flip=True),
        notes="1-bit flip in RFC 1952 FHCRC CRC-16 field",
    ))

    # 15. Bad CRC32.
    bad_crc_deflate = build_stored_block_raw(b"Hi")
    cases.append(VectorCase(
        name="adv_bad_crc32",
        category="adversarial_malformed",
        expected_valid=False,
        data=make_gzip_member(bad_crc_deflate, b"Hi", crc_override=zlib.crc32(b"Hi") ^ 1),
        notes="1-bit flip in trailer CRC-32",
    ))

    # 16. Bad ISIZE.
    cases.append(VectorCase(
        name="adv_bad_isize",
        category="adversarial_malformed",
        expected_valid=False,
        data=make_gzip_member(bad_crc_deflate, b"Hi", isize_override=3),
        notes="Trailer ISIZE mismatch (3 != 2)",
    ))

    # 17. Truncated trailer.
    cases.append(VectorCase(
        name="adv_truncated_trailer",
        category="adversarial_malformed",
        expected_valid=False,
        data=make_gzip_member(bad_crc_deflate, b"Hi", trailer_truncate=1),
        notes="7-byte truncated gzip trailer",
    ))

    # 18. Trailing garbage.
    cases.append(VectorCase(
        name="adv_trailing_garbage",
        category="adversarial_malformed",
        expected_valid=False,
        data=make_gzip_member(bad_crc_deflate, b"Hi", trailing_bytes=b"\xff"),
        notes="1 trailing garbage byte after complete gzip member",
    ))

    # 19. Reserved gzip header flags (0x20, 0x40, 0x80).
    for rflag in (0x20, 0x40, 0x80):
        cases.append(VectorCase(
            name=f"adv_reserved_flg_0x{rflag:02x}",
            category="adversarial_malformed",
            expected_valid=False,
            data=make_gzip_member(bad_crc_deflate, b"Hi", flg=rflag),
            notes=f"Reserved RFC 1952 header flag bit 0x{rflag:02X} set",
        ))

    # 20. Multi-member adversarial cases (member 1 valid, member 2 corrupted/truncated).
    cases.append(VectorCase(
        name="adv_mm_truncated_member2",
        category="adversarial_malformed",
        expected_valid=False,
        data=LEAN_VECTOR_MEMBER_1 + LEAN_VECTOR_MEMBER_2[:-3],
        notes="Valid member 1 followed by member 2 truncated by 3 trailer bytes",
    ))
    m2_bad_crc = bytearray(LEAN_VECTOR_MEMBER_2)
    m2_bad_crc[-8] ^= 0xFF
    cases.append(VectorCase(
        name="adv_mm_bad_crc_member2",
        category="adversarial_malformed",
        expected_valid=False,
        data=LEAN_VECTOR_MEMBER_1 + bytes(m2_bad_crc),
        notes="Valid member 1 followed by member 2 with flipped CRC-32 byte",
    ))
    m2_bad_isize = bytearray(LEAN_VECTOR_MEMBER_2)
    m2_bad_isize[-1] ^= 0x01
    cases.append(VectorCase(
        name="adv_mm_bad_isize_member2",
        category="adversarial_malformed",
        expected_valid=False,
        data=LEAN_VECTOR_MEMBER_1 + bytes(m2_bad_isize),
        notes="Valid member 1 followed by member 2 with corrupted ISIZE byte",
    ))

    return cases


def zlib_gzip_multiblock_dynamic(payload: bytes, level: int, split_at: Optional[int] = None) -> bytes:
    """Compress payload into a multi-block gzip stream using zlib.compressobj(wbits=31) with Z_BLOCK flush."""
    mid = len(payload) // 2 if split_at is None else split_at
    c = zlib.compressobj(level=level, method=zlib.DEFLATED, wbits=16 + 15)
    part1 = c.compress(payload[:mid]) + c.flush(zlib.Z_BLOCK)
    part2 = c.compress(payload[mid:]) + c.flush()
    gz = part1 + part2
    assert zlib.decompress(gz, wbits=16 + 15) == payload
    assert ((gz[10] >> 1) & 0x03) == 2, f"Expected first block BTYPE=2 (dynamic), got {(gz[10] >> 1) & 0x03}"
    return gz


def build_large_and_compositional_vectors() -> List[VectorCase]:
    """Build 16 larger multi-block dynamic zlib, embedded fake-header, and mixed multi-member vectors."""
    cases: List[VectorCase] = []

    # --- E1. 1 KiB–4 KiB multi-block dynamic zlib streams (levels 1, 6, 9) ---
    json_parts = []
    for i in range(42):
        status = ["ok", "warn", "err", "pending"][i % 4]
        json_parts.append(
            f'{{"id":{i},"name":"item_{i:02d}","val":{(i * 37) % 997},"status":"{status}","tag":"alpha_{i % 7}"}}'
        )
    large_json = ("[" + ",".join(json_parts) + "]").encode("ascii")
    assert 1024 <= len(large_json) <= 4096

    prose_unit = (
        b"The quick brown fox jumps over the lazy dog while the parallel gzip decoder "
        b"validates dynamic Huffman code tables, repeat codes 16/17/18, overlapping LZ77 "
        b"back-references, CRC-32 combining, and ISIZE trailers across every block boundary. "
        b"Speculative multi-member framing skips embedded fake headers safely and falls back "
        b"to exact sequential semantics when retry caps are exhausted. "
    )
    large_prose = (prose_unit * 10)[:3200]
    assert 1024 <= len(large_prose) <= 4096

    rng = random.Random(20261228)
    skewed_alpha = (
        [0] * 20 + [1] * 14 + [2] * 10 + [3] * 8 + [4] * 6 + [5] * 5 + [6] * 4 + [7] * 3
        + list(range(8, 40))
    )
    large_bin = bytes(rng.choice(skewed_alpha) for _ in range(2048))
    assert 1024 <= len(large_bin) <= 4096

    large_rle = (
        b"Dynamic Huffman RLE/overlap check: 0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz!@#$%^&*()-_=+[]{}|;:,.<>?/~` "
        + b"A" * 160 + b"XY" * 120 + b"PQR" * 90 + b"01234567" * 50
        + b"Second half block: alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigma tau upsilon! "
        + b"B" * 150 + b"Z9" * 110 + b"MNO" * 80 + b"76543210" * 45
        + b"Final dynamic segment with distinct symbols and repeating phrases for overlap dist=1,2,3,7,8: "
        + b"C" * 140 + b"kL" * 100 + b"uvw" * 75 + b"abcdefgh" * 40
    )
    assert 1024 <= len(large_rle) <= 4096

    chunk_schedule = {1: 16, 6: 64, 9: 256}
    for label, payload in [
        ("json", large_json),
        ("prose", large_prose),
        ("skewed_bin", large_bin),
        ("rle_overlap", large_rle),
    ]:
        for level in (1, 6, 9):
            gz = zlib_gzip_multiblock_dynamic(payload, level)
            cases.append(VectorCase(
                name=f"large_zlib_{label}_L{level}",
                category="valid_large_multiblock_dynamic",
                expected_valid=True,
                data=gz,
                expected_payload=payload,
                btypes=[2],
                chunk_bytes=chunk_schedule[level],
                single_member_checks=True,
                min_blocks=2,
                require_dynamic_block=True,
                notes=(
                    f"Genuine {len(payload)}-byte multi-block dynamic zlib.compressobj"
                    f"(level={level}, wbits=31, Z_BLOCK flush); chunkBytes={chunk_schedule[level]}"
                ),
            ))

    # --- E2. Embedded fake valid gzip headers (vectorMember1 verbatim!) ---
    # 1. Stored member carrying verbatim vectorMember1 bytes, followed by real vectorMember1.
    stored_fake_m1 = make_gzip_member(
        build_stored_block_raw(LEAN_VECTOR_MEMBER_1, bfinal=1),
        LEAN_VECTOR_MEMBER_1,
    )
    fake_off_stored = stored_fake_m1.find(LEAN_VECTOR_MEMBER_1)
    assert fake_off_stored == 15
    cases.append(VectorCase(
        name="embedded_fake_header_stored",
        category="valid_embedded_fake_header",
        expected_valid=True,
        data=stored_fake_m1 + LEAN_VECTOR_MEMBER_1,
        expected_payload=LEAN_VECTOR_MEMBER_1 + LEAN_VECTOR_PAYLOAD_1,
        btypes=[0, 0],
        chunk_bytes=16,
        fake_hdr_offset=fake_off_stored,
        single_member_checks=False,
        notes="Stored member containing verbatim vectorMember1 at byte 15 (triggers probeHeaderCandidate) ++ real vectorMember1",
    ))

    # 2. Pure zlib dynamic member whose decompressed payload contains verbatim vectorMember1 twice.
    dyn_fake_payload = (
        b"Prefix before embedded valid gzip header: "
        + LEAN_VECTOR_MEMBER_1
        + b" middle text exercising dynamic Huffman trees and back-references! "
        + LEAN_VECTOR_MEMBER_1
        + b" suffix: The quick brown fox jumps over the lazy dog 0123456789! " * 4
    )
    dyn_fake_gz = zlib_gzip_multiblock_dynamic(dyn_fake_payload, 6)
    cases.append(VectorCase(
        name="embedded_fake_header_dynamic",
        category="valid_embedded_fake_header",
        expected_valid=True,
        data=dyn_fake_gz,
        expected_payload=dyn_fake_payload,
        btypes=[2],
        chunk_bytes=64,
        single_member_checks=True,
        min_blocks=2,
        require_dynamic_block=True,
        notes="Genuine multi-block dynamic zlib member whose payload embeds verbatim vectorMember1 twice",
    ))

    # 3. Single valid member: genuine zlib dynamic block + Z_SYNC_FLUSH + stored block with verbatim
    #    vectorMember1 on the wire (so probeHeaderCandidate fires inside a dynamic member!).
    dyn_prefix = (
        b"Dynamic Huffman block preceding a byte-aligned stored block carrying verbatim "
        b"vectorMember1 bytes on the wire to trigger probeHeaderCandidate! " * 4
    )
    c_raw = zlib.compressobj(level=6, method=zlib.DEFLATED, wbits=-15)
    raw_dyn = c_raw.compress(dyn_prefix) + c_raw.flush(zlib.Z_SYNC_FLUSH)
    stored_suffix = LEAN_VECTOR_MEMBER_1 + b" trailing bytes after fake gzip header"
    raw_stored_fake = build_stored_block_raw(stored_suffix, bfinal=1)
    combined_payload = dyn_prefix + stored_suffix
    combined_gz = make_gzip_member(raw_dyn + raw_stored_fake, combined_payload)
    wire_fake_off = combined_gz.find(LEAN_VECTOR_MEMBER_1)
    assert wire_fake_off > 10
    assert ((combined_gz[10] >> 1) & 0x03) == 2
    assert zlib.decompress(combined_gz, wbits=16 + 15) == combined_payload
    cases.append(VectorCase(
        name="embedded_fake_header_dyn_stored_probe",
        category="valid_embedded_fake_header",
        expected_valid=True,
        data=combined_gz,
        expected_payload=combined_payload,
        btypes=[2],
        chunk_bytes=16,
        fake_hdr_offset=wire_fake_off,
        single_member_checks=True,
        min_blocks=2,
        require_dynamic_block=True,
        notes=f"Valid dynamic+stored member with verbatim vectorMember1 on wire at byte {wire_fake_off} (triggers probeHeaderCandidate)",
    ))

    # --- E3. Mixed multi-member dynamic + stored + fixed + FHCRC stream ---
    mm_dyn_payload = (
        b"Multi-member dynamic+FHCRC header segment with FEXTRA, FNAME, FCOMMENT, and CRC-16! "
        b"Followed by stored vectorMember1, fixed vectorMember2, and dynamic+FHCRC vectorMember3. "
        + prose_unit
    )
    mm_dyn_fhcrc = rewrite_gzip_with_all_headers(zlib_gzip_compress(mm_dyn_payload, 6), mm_dyn_payload)
    mm_data = mm_dyn_fhcrc + LEAN_VECTOR_MEMBER_1 + LEAN_VECTOR_MEMBER_2 + LEAN_VECTOR_MEMBER_3
    mm_payload = mm_dyn_payload + LEAN_VECTOR_PAYLOAD_1 + LEAN_VECTOR_PAYLOAD_2 + LEAN_VECTOR_PAYLOAD_3
    mm_bts = deflate_first_btypes(mm_data)
    assert mm_bts == [2, 0, 1, 2], f"Expected [2, 0, 1, 2], got {mm_bts}"
    cases.append(VectorCase(
        name="multimember_dyn_stored_fixed_fhcrc",
        category="valid_multimember_mixed",
        expected_valid=True,
        data=mm_data,
        expected_payload=mm_payload,
        btypes=mm_bts,
        chunk_bytes=16,
        single_member_checks=False,
        notes="4-member stream: dynamic(all-headers+FHCRC) + stored(vectorMember1) + fixed(vectorMember2) + dynamic+FHCRC(vectorMember3)",
    ))

    # --- E4. Genuine >65 KiB 3-block dynamic Huffman RLE extinction stream ---
    def _write_dyn_block(
        bw: BitWriter,
        bfinal: int,
        lit_syms: Sequence[int],
        dist_count: int,
        tokens: Sequence[Tuple[str, int, int]],
    ) -> None:
        # Build Kraft-complete canonical lengths (balanced binary tree of leaves).
        l_used = sorted(set(lit_syms) | {256})
        l_depths = [1, 1]
        while len(l_depths) < len(l_used):
            l_depths.sort()
            d = l_depths.pop(0)
            l_depths.extend([d + 1, d + 1])
        lit_lens = [0] * max(258, max(l_used) + 1)
        for s, d in zip(l_used, l_depths):
            lit_lens[s] = d
        if dist_count == 1:
            dist_lens = [1]
        else:
            d_depths = [1, 1]
            while len(d_depths) < dist_count:
                d_depths.sort()
                d = d_depths.pop(0)
                d_depths.extend([d + 1, d + 1])
            dist_lens = d_depths
        cl_tokens = encode_lens_rle(lit_lens + dist_lens)
        pre_lens = make_balanced_pre_lens([sym for sym, _, _ in cl_tokens])
        hclen = pre_lens_hclen(pre_lens)
        pre_tbl = canonical_codes(pre_lens, max_bits=7)
        lit_tbl = canonical_codes(lit_lens, max_bits=15)
        dist_tbl = canonical_codes(dist_lens, max_bits=15)
        bw.write_bit(bfinal)
        bw.write_lsb(2, 2)
        bw.write_lsb(len(lit_lens) - 257, 5)
        bw.write_lsb(len(dist_lens) - 1, 5)
        bw.write_lsb(hclen - 4, 4)
        for i in range(hclen):
            bw.write_lsb(pre_lens[CL_ORDER[i]], 3)
        for sym, ebits, eval_ in cl_tokens:
            code, clen = pre_tbl[sym]
            bw.write_msb(code, clen)
            if ebits:
                bw.write_lsb(eval_, ebits)
        for kind, a, b in tokens:
            if kind == "lit":
                code, clen = lit_tbl[a]
                bw.write_msb(code, clen)
            elif kind == "eob":
                code, clen = lit_tbl[256]
                bw.write_msb(code, clen)
            elif kind == "ref":
                length, dist = a, b
                lsym = 285 if length == 258 else next(
                    257 + idx
                    for idx, (base, ebits) in enumerate(LENGTH_TABLE)
                    if base <= length <= base + (1 << ebits) - 1
                )
                lbase, lebits = LENGTH_TABLE[lsym - 257]
                code, clen = lit_tbl[lsym]
                bw.write_msb(code, clen)
                if lebits:
                    bw.write_lsb(length - lbase, lebits)
                dsym = next(
                    idx
                    for idx, (base, ebits) in enumerate(DIST_TABLE)
                    if base <= dist <= base + (1 << ebits) - 1
                )
                dbase, debits = DIST_TABLE[dsym]
                dcode, dclen = dist_tbl[dsym]
                bw.write_msb(dcode, dclen)
                if debits:
                    bw.write_lsb(dist - dbase, debits)

    bw34 = BitWriter()
    p0_toks: List[Tuple[str, int, int]] = []
    p0_chunks: List[bytes] = []
    for i in range(128):
        ch = 65 + (i % 16)
        p0_toks.append(("lit", ch, 0))
        p0_toks.append(("ref", 257, 1))
        p0_chunks.append(bytes([ch]) * 258)
    p0_toks.append(("eob", 0, 0))
    p0_out = b"".join(p0_chunks)
    assert len(p0_out) == 33024
    _write_dyn_block(bw34, 0, list(range(65, 81)) + [284], 1, p0_toks)

    p1_head = b"BLK1-MID"
    p1_tail = b"END1"
    p1_toks: List[Tuple[str, int, int]] = (
        [("lit", x, 0) for x in p1_head]
        + [("ref", 200, 32768)]
        + [("lit", ord("!"), 0)]
        + [("ref", 200, 10)]
        + [("lit", x, 0) for x in p1_tail]
        + [("eob", 0, 0)]
    )
    buf34 = bytearray(p0_out)
    buf34.extend(p1_head)
    s1 = len(buf34) - 32768
    for j in range(200):
        buf34.append(buf34[s1 + (j % 32768)])
    buf34.append(ord("!"))
    s2 = len(buf34) - 10
    for j in range(200):
        buf34.append(buf34[s2 + (j % 10)])
    buf34.extend(p1_tail)
    p1_out = bytes(buf34[len(p0_out):])
    assert len(p1_out) == 413
    p1_lits = list(set(p1_head) | {ord("!")} | set(p1_tail))
    _write_dyn_block(bw34, 0, p1_lits + [283], 30, p1_toks)

    p2_head = b"BLK2-TAIL"
    p2_tail = b"DONE"
    p2_toks: List[Tuple[str, int, int]] = (
        [("lit", x, 0) for x in p2_head]
        + [("ref", 200, 413)]
        + [("ref", 100, 1000)]
        + [("lit", x, 0) for x in p2_tail]
        + [("eob", 0, 0)]
    )
    p2_start = len(buf34)
    buf34.extend(p2_head)
    s3 = len(buf34) - 413
    for j in range(200):
        buf34.append(buf34[s3 + (j % 413)])
    s4 = len(buf34) - 1000
    for j in range(100):
        buf34.append(buf34[s4 + (j % 1000)])
    buf34.extend(p2_tail)
    p2_out = bytes(buf34[p2_start:])
    assert len(p2_out) == 313
    p34_out = bytes(buf34)
    assert len(p34_out) == 33750
    p2_lits = list(set(p2_head) | set(p2_tail))
    _write_dyn_block(bw34, 1, p2_lits + [279, 283], 20, p2_toks)

    gz34 = make_gzip_member(bw34.to_bytes(), p34_out)
    assert zlib.decompress(gz34, wbits=31) == p34_out
    cases.append(VectorCase(
        name="large_3block_rle_34k_extinction",
        category="valid_large_extinction",
        expected_valid=True,
        data=gz34,
        expected_payload=p34_out,
        btypes=[2, 2, 2],
        chunk_bytes=64,
        single_member_checks=True,
        min_blocks=3,
        require_dynamic_block=True,
        notes=(
            f"Genuine 3-block dynamic striped-RLE stream ({len(p34_out)} B uncompressed, "
            f"{len(gz34)} B compressed); block 0 >32 KiB (marker extinction, 9 checkpoints), "
            f"block 1 uses dist=32768 & overlap dist=10, block 2 uses dist=413 & dist=1000"
        ),
    ))
    ext34_p1_bytes = p1_out
    ext34_p2_bytes = p2_out
    _ = (ext34_p1_bytes, ext34_p2_bytes)

    # --- E5. 6-member heterogeneous stream with in-window fake header at byte 23 >= scanStart=18 ---
    inwin_payload = b"A" * 8 + LEAN_VECTOR_MEMBER_1
    inwin_member = make_gzip_member(
        build_stored_block_raw(inwin_payload, bfinal=1),
        inwin_payload,
    )
    inwin_fake_off = inwin_member.find(LEAN_VECTOR_MEMBER_1)
    assert inwin_fake_off == 23
    m6_fixed_payload = b"fixed-block-payload-6"
    m6_fixed = make_gzip_member(
        make_fixed_block_raw(
            [(48 + b, 8) for b in m6_fixed_payload] + [(0, 7)],
            bfinal=1,
        ),
        m6_fixed_payload,
    )
    m6_rle_payload = b"R" * 128 + b"S" * 128 + b"T" * 64 + prose_unit
    m6_rle_gz = zlib_gzip_compress(m6_rle_payload, 6)
    mm6_data = (
        mm_dyn_fhcrc
        + LEAN_VECTOR_MEMBER_1
        + LEAN_VECTOR_MEMBER_2
        + inwin_member
        + m6_fixed
        + m6_rle_gz
    )
    mm6_payload = (
        mm_dyn_payload
        + LEAN_VECTOR_PAYLOAD_1
        + LEAN_VECTOR_PAYLOAD_2
        + inwin_payload
        + m6_fixed_payload
        + m6_rle_payload
    )
    inwin_global_off = len(mm_dyn_fhcrc) + len(LEAN_VECTOR_MEMBER_1) + len(LEAN_VECTOR_MEMBER_2) + inwin_fake_off
    assert mm6_data[inwin_global_off : inwin_global_off + len(LEAN_VECTOR_MEMBER_1)] == LEAN_VECTOR_MEMBER_1
    assert zlib.decompress(inwin_member, wbits=31) == inwin_payload
    assert gzip.decompress(mm6_data) == mm6_payload
    cases.append(VectorCase(
        name="multimember_6_mixed_fhcrc_fakehdr",
        category="valid_multimember_mixed",
        expected_valid=True,
        data=mm6_data,
        expected_payload=mm6_payload,
        btypes=deflate_first_btypes(mm6_data),
        chunk_bytes=16,
        fake_hdr_offset=inwin_global_off,
        single_member_checks=False,
        notes=(
            f"6-member stream: dynamic(all-headers+FHCRC) + stored + fixed + "
            f"in-window fake-header stored (local off={inwin_fake_off} >= 18, global off={inwin_global_off}) + "
            f"fixed + dynamic RLE"
        ),
    ))

    return cases


def test_python_stdlib(data: bytes) -> Dict[str, object]:
    """Check data against gzip.decompress, zlib.decompress(wbits=31), and zlib.decompressobj(wbits=31)."""
    out: Dict[str, object] = {}

    try:
        dec = gzip.decompress(data)
        out["gzip_ok"] = True
        out["gzip_len"] = len(dec)
        out["gzip_crc32"] = f"0x{zlib.crc32(dec) & 0xFFFFFFFF:08x}"
        out["_gzip_bytes"] = dec
    except Exception as exc:
        out["gzip_ok"] = False
        out["gzip_err"] = f"{type(exc).__name__}: {exc}"

    try:
        dec = zlib.decompress(data, wbits=16 + 15)
        out["zlib_decompress_ok"] = True
        out["zlib_decompress_len"] = len(dec)
        out["zlib_decompress_crc32"] = f"0x{zlib.crc32(dec) & 0xFFFFFFFF:08x}"
        out["_zlib_bytes"] = dec
    except Exception as exc:
        out["zlib_decompress_ok"] = False
        out["zlib_decompress_err"] = f"{type(exc).__name__}: {exc}"

    try:
        dobj = zlib.decompressobj(wbits=16 + 15)
        dec = dobj.decompress(data)
        out["zlib_dobj_ok"] = bool(dobj.eof)
        out["zlib_dobj_eof"] = bool(dobj.eof)
        out["zlib_dobj_unused_len"] = len(dobj.unused_data)
    except Exception as exc:
        out["zlib_dobj_ok"] = False
        out["zlib_dobj_err"] = f"{type(exc).__name__}: {exc}"

    return out


def bytes_to_lean_list(bs: bytes) -> str:
    if len(bs) > 128:
        return f'(hexToBytes "{bs.hex()}")'
    return "[" + ", ".join(str(b) for b in bs) + "]"


def build_lean_harness(
    base_cases: Sequence[VectorCase],
    comp_cases: Sequence[VectorCase],
    heavy_adv_names: Sequence[str],
) -> str:
    base_by_name = {c.name: c for c in base_cases}
    lines = [
        "import Upigz.Composition",
        "import Upigz.BackwardPhi",
        "import Upigz.BitDecoder",
        "import Upigz.BoundaryDiscovery",
        "import Upigz.MultiMemberPlan",
        "import Upigz.CheckpointEncoder",
        "import Upigz.RingReplay",
        "import Upigz.ParallelSchedule",
        "import Upigz.EndToEnd",
        "import Upigz.IndependentSpec",
        "import Upigz.ScheduledDecode",
        "",
        "open Upigz.Composition",
        "open Upigz.BackwardPhi",
        "open Upigz.StreamIntegrity",
        "open Upigz.BitDecoder",
        "open Upigz.BoundaryDiscovery",
        "open Upigz.MultiMemberPlan",
        "open Upigz.CheckpointEncoder",
        "open Upigz.RingReplay",
        "open Upigz.ParallelSchedule",
        "open Upigz.EndToEnd",
        "open Upigz.IndependentSpec",
        "open Upigz.ScheduledDecode",
        "",
        "-- Verify compiled theorem declarations exist in the .olean artifacts.",
        "#check @Upigz.BoundaryDiscovery.prefilter_not_complete_counterexample",
        "#check @Upigz.BoundaryDiscovery.prefilter_false_positive_counterexample",
        "#check @Upigz.BoundaryDiscovery.retry_cap_exhaustion_counterexample",
        "#check @Upigz.MultiMemberPlan.embeddedFakeHeaderMember_triggers_probe",
        "#check @Upigz.MultiMemberPlan.embedded_fake_header_reconciled_vector",
        "#check @Upigz.ParallelSchedule.naive_pool_deadlock_counterexample",
        "#check @Upigz.EndToEnd.compositional_parallel_closure",
        "#check @Upigz.EndToEnd.compositional_vectors_kernel",
        "#check @Upigz.EndToEnd.replayTypedBlocksSplit2T_matches_pipelined_and_barrier",
        "#check @Upigz.EndToEnd.split2T_checkpoint_extinction_kernel",
        "#check @Upigz.IndependentSpec.decodeGzipMemberOne_iff_GzipMemberRel",
        "#check @Upigz.IndependentSpec.decodeAllMembers_iff_GzipStreamRel",
        "#check @Upigz.IndependentSpec.GzipMemberRel_exact_consumption",
        "#check @Upigz.IndependentSpec.GzipStreamRel_concat_members",
        "#check @Upigz.ScheduledDecode.scheduledMember_terminal_eq_rfc1952",
        "#check @Upigz.ScheduledDecode.scheduledMember_terminates_fair",
        "#check @Upigz.ScheduledDecode.selectW5Dispatch_scheduled_eq_rfc1952",
        "#check @Upigz.ScheduledDecode.scheduled_multimember_composition_and_publication",
        "#check @Upigz.ScheduledDecode.gap_closure_unified_theorem",
        "#check @Upigz.ScheduledDecode.inWindowFakeHeaderMember_hits_scanner",
        "#check @Upigz.ScheduledDecode.scheduled_vectors_kernel",
        "",
        "private def hexNibble (b : UInt8) : UInt8 :=",
        "  if 48 ≤ b && b ≤ 57 then b - 48",
        "  else if 97 ≤ b && b ≤ 102 then b - 87",
        "  else if 65 ≤ b && b ≤ 70 then b - 55",
        "  else 0",
        "",
        "private def hexPairsTR : List UInt8 → List UInt8 → List UInt8",
        "  | a :: b :: rest, acc => hexPairsTR rest (((hexNibble a) <<< 4 ||| hexNibble b) :: acc)",
        "  | _, acc => acc.reverse",
        "",
        "private def hexToBytes (s : String) : List UInt8 :=",
        "  hexPairsTR s.toUTF8.toList []",
        "",
        "private def poisonedCands : List Nat := [1, 13, 19, 999]",
        "private def heavyPoisonedCands : List Nat := [1, 3, 5, 13, 18, 19, 23, 31, 64, 127, 255, 999, 99999]",
        "private def allPaths : List W5DispatchPath :=",
        "  [ .direct1T",
        "  , .w3M3aTokenRing",
        "  , .w5HighThreadTokenRing",
        "  , .w5HighThread6A",
        "  , .w5SplitDirect2T",
        "  , .fallbackDirect",
        "  ]",
        "private def compPaths : List W5DispatchPath :=",
        "  [ .direct1T",
        "  , .w3M3aTokenRing",
        "  , .w5HighThread6A",
        "  , .w5SplitDirect2T",
        "  ]",
        "",
        "private def pathName : W5DispatchPath → String",
        "  | .direct1T => \"direct1T\"",
        "  | .w3M3aTokenRing => \"w3M3aTokenRing\"",
        "  | .w5HighThreadTokenRing => \"w5HighThreadTokenRing\"",
        "  | .w5HighThread6A => \"w5HighThread6A\"",
        "  | .w5SplitDirect2T => \"w5SplitDirect2T\"",
        "  | .fallbackDirect => \"fallbackDirect\"",
        "",
        "private def blockTypeCode : BlockType → String",
        "  | .stored => \"0\"",
        "  | .fixed => \"1\"",
        "  | .dynamic => \"2\"",
        "",
        "private def checkValid (name : String) (bs expected : List UInt8) : String :=",
        "  let refRes := decodeAllMembers rfc1952MemberDecoder.toMemberDecoder bs",
        "  let refOk := refRes == some expected",
        "  let badPaths := allPaths.filterMap fun p =>",
        "    if decodeStreamSpeculative p (fun _ => poisonedCands) bs == some expected then none",
        "    else some (pathName p)",
        "  let refTag := match refRes with | some out => s!\"some({out.length})\" | none => \"none\"",
        "  s!\"{name}|VALID|{refOk}|{refTag}|{badPaths.length}|{String.intercalate \",\" badPaths}\"",
        "",
        "private def checkInvalid (name : String) (bs : List UInt8) : String :=",
        "  let refRes := decodeAllMembers rfc1952MemberDecoder.toMemberDecoder bs",
        "  let refOk := refRes.isNone",
        "  let badPaths := allPaths.filterMap fun p =>",
        "    if (decodeStreamSpeculative p (fun _ => poisonedCands) bs).isNone then none",
        "    else some (pathName p)",
        "  let refTag := match refRes with | some out => s!\"some({out.length})\" | none => \"none\"",
        "  s!\"{name}|INVALID|{refOk}|{refTag}|{badPaths.length}|{String.intercalate \",\" badPaths}\"",
        "",
        "private def checkCpsSorted : List Checkpoint → Bool",
        "  | [] => true",
        "  | [_] => true",
        "  | a :: b :: rest => a.outPos < b.outPos && checkCpsSorted (b :: rest)",
        "",
        "private def checkCpsGap (maxGap : Nat) : List Checkpoint → Bool",
        "  | [] => true",
        "  | [_] => true",
        "  | a :: b :: rest => b.outPos - a.outPos ≤ maxGap && checkCpsGap maxGap (b :: rest)",
        "",
        "private def maxConsecGap : List Checkpoint → Nat",
        "  | [] => 0",
        "  | [_] => 0",
        "  | a :: b :: rest => max (b.outPos - a.outPos) (maxConsecGap (b :: rest))",
        "",
        "private def checkCpsValid (cmdsLen : Nat) (cps : List Checkpoint) : Bool :=",
        "  if cmdsLen == 0 then cps.length == 1",
        "  else cps.all fun cp => cp.cmdIdx < cmdsLen",
        "",
        "private def checkLargeCase (name : String) (chunkBytes : Nat) (fakeOff : Option Nat)",
        "    (doSingle : Bool) (minBlocks : Nat) (requireDyn : Bool) (bs expected : List UInt8) : String :=",
        "  let refRes := decodeAllMembers rfc1952MemberDecoder.toMemberDecoder bs",
        "  let refOk := refRes == some expected",
        "  let badHeavy := allPaths.filterMap fun p =>",
        "    if decodeStreamSpeculative p (fun _ => heavyPoisonedCands) bs == some expected then none",
        "    else some (pathName p)",
        "  let badComp := compPaths.filterMap fun p =>",
        "    if decodeStreamCompositional p 4 chunkBytes bs == some expected then none",
        "    else some (pathName p)",
        "  let plannedOk := decodePlannedStream bs chunkBytes == some expected",
        "  let probeOk := match fakeOff with",
        "    | none => true",
        "    | some off => (probeHeaderCandidate bs off).isSome",
        "  let singleInfo : String :=",
        "    if !doSingle then \"SKIP|0|_|true|true|true|0|0\"",
        "    else",
        "      match parseGzipHeader bs with",
        "      | none => \"NONE|0|_|false|false|false|0|0\"",
        "      | some hdrEnd =>",
        "          match planAndDecodeTypedMember bs hdrEnd 4 chunkBytes with",
        "          | none => \"PLAN_NONE|0|_|false|false|false|0|0\"",
        "          | some (_, blocks) =>",
        "              let btypes := String.intercalate \",\" (blocks.map fun p => blockTypeCode p.1)",
        "              let hasDyn := blocks.any fun p => p.1 == .dynamic",
        "              let blockMetaOk := blocks.length ≥ minBlocks && (!requireDyn || hasDyn)",
        "              let want := some (expected, crc32 expected, isize expected)",
        "              let ringW3Ok := replayBlocksOnBoundedRing Upigz.RingReplay.w3RewindAt blocks == want",
        "              let ringW5Ok := replayBlocksOnBoundedRing Upigz.RingReplay.w5HTRewindAt blocks == want",
        "              let syms := (blocks.map Prod.snd).flatten",
        "              let tbl := encodeCheckpoints4K 32768 syms",
        "              let totalLen := outEnd 32768 tbl.cmds",
        "              let lastOut := match tbl.checkpoints.getLast? with | some cp => cp.outPos | none => 0",
        "              let tailGap := totalLen - lastOut",
        "              let maxGap := max (maxConsecGap tbl.checkpoints) tailGap",
        "              let ckptOk := !tbl.checkpoints.isEmpty && checkCpsValid tbl.cmds.length tbl.checkpoints &&",
        "                            checkCpsSorted tbl.checkpoints && checkCpsGap 4354 tbl.checkpoints &&",
        "                            tailGap ≤ 4354 && totalLen == 32768 + expected.length",
        "              let status := if blockMetaOk && ringW3Ok && ringW5Ok && ckptOk then \"OK\" else \"FAIL\"",
        "              s!\"{status}|{blocks.length}|{btypes}|{ringW3Ok}|{ringW5Ok}|{ckptOk}|{tbl.checkpoints.length}|{maxGap}\"",
        "  s!\"COMP|{name}|{refOk}|{badHeavy.length}|{String.intercalate \",\" badHeavy}|{badComp.length}|{String.intercalate \",\" badComp}|{plannedOk}|{probeOk}|{singleInfo}\"",
        "",
        "private def checkHeavyAdv (name : String) (bs : List UInt8) : String :=",
        "  let badHeavy := allPaths.filterMap fun p =>",
        "    if (decodeStreamSpeculative p (fun _ => heavyPoisonedCands) bs).isNone then none",
        "    else some (pathName p)",
        "  let badComp := compPaths.filterMap fun p =>",
        "    if (decodeStreamCompositional p 4 16 bs).isNone then none",
        "    else some (pathName p)",
        "  let plannedOk := (decodePlannedStream bs 16).isNone",
        "  s!\"HEAVY_ADV|{name}|{badHeavy.length}|{badComp.length}|{plannedOk}\"",
        "",
        "private def checkCkptWindowExtract (name : String) (bs expected : List UInt8) (n : Nat) : String :=",
        "  match parseGzipHeader bs with",
        "  | none => s!\"CKPT_WIN|{name}|false|hdr_none\"",
        "  | some hdrEnd =>",
        "      match planAndDecodeTypedMember bs hdrEnd 4 16 with",
        "      | none => s!\"CKPT_WIN|{name}|false|plan_none\"",
        "      | some (_, blocks) =>",
        "          let syms := (blocks.map Prod.snd).flatten",
        "          let tbl := encodeCheckpoints4K n syms",
        "          let totalLen := n + expected.length",
        "          match extractWindowViaCheckpoints (initWindow n) tbl totalLen with",
        "          | none => s!\"CKPT_WIN|{name}|false|extract_none\"",
        "          | some φ =>",
        "              match Upigz.Speculative.resolve (liftSyms n syms) (initWindow n) with",
        "              | none => s!\"CKPT_WIN|{name}|false|resolve_none\"",
        "              | some out =>",
        "                  if h : n ≤ out.length then",
        "                    let refφ := extractWindow out h",
        "                    let eq := (List.ofFn fun (j : Fin n) => φ.slot j == refφ.slot j).all id",
        "                    s!\"CKPT_WIN|{name}|{eq}|n={n},cps={tbl.checkpoints.length},len={expected.length}\"",
        "                  else s!\"CKPT_WIN|{name}|false|short_out\"",
        "",
        "private def checkCkptTailBytes (name : String) (bs expected : List UInt8) (n tailK : Nat) : String :=",
        "  match parseGzipHeader bs with",
        "  | none => s!\"CKPT_TAIL|{name}|false|hdr_none\"",
        "  | some hdrEnd =>",
        "      match planAndDecodeTypedMember bs hdrEnd 4 64 with",
        "      | none => s!\"CKPT_TAIL|{name}|false|plan_none\"",
        "      | some (_, blocks) =>",
        "          let syms := (blocks.map Prod.snd).flatten",
        "          let tbl := encodeCheckpoints4K n syms",
        "          let totalLen := n + expected.length",
        "          let k := min tailK expected.length",
        "          let ok := (List.range k).all fun i =>",
        "            let pos := totalLen - k + i",
        "            let wantByte := expected[expected.length - k + i]!",
        "            traceBackCheckedWithCheckpoints (initWindow n) tbl pos == some (.byte wantByte)",
        "          s!\"CKPT_TAIL|{name}|{ok}|n={n},checked={k},cps={tbl.checkpoints.length}\"",
        "",
        "private def checkNaiveDeadlock : Bool :=",
        "  let held := [1]",
        "  let canPrefetch := held.length < 1",
        "  let canPublish := held.contains 0",
        "  !canPrefetch && !canPublish",
        "",
        "private def checkCounterexamples : List String :=",
        "  let c1 := (prefilterDynamicBits storedHiBytes 0 == false) && (decodeDeflateBlockStep storedHiBytes 0).isSome",
        "  let c2 := (prefilterDynamicBits storedWithFakeDynHeader 40 == true) &&",
        "            (match decodeDeflateBlockStep storedWithFakeDynHeader 0 with | some (next, _, _, _) => next != 40 | none => false)",
        "  let c3 := (match runWithBoundedRetry (strideTwoDecoder 12) 4 0 12 [1, 3, 5, 7, 9] with",
        "             | some (endPos, fin, syms, retries) =>",
        "                 retries == 4 && decodeUntilStop (strideTwoDecoder 12) 0 12 == some (endPos, fin, syms)",
        "             | none => false)",
        "  let c4 := (probeHeaderCandidate embeddedFakeHeaderMember 15).isSome",
        "  let c5 := (decodePlannedStream (embeddedFakeHeaderMember ++ vectorMember1) 16 ==",
        "             some (vectorMember1 ++ vectorPayload1))",
        "  let c6 := checkNaiveDeadlock",
        "  [ s!\"CX|prefilter_not_complete_counterexample|{c1}\"",
        "  , s!\"CX|prefilter_false_positive_counterexample|{c2}\"",
        "  , s!\"CX|retry_cap_exhaustion_counterexample|{c3}\"",
        "  , s!\"CX|embeddedFakeHeaderMember_triggers_probe|{c4}\"",
        "  , s!\"CX|embedded_fake_header_reconciled_vector|{c5}\"",
        "  , s!\"CX|naive_pool_deadlock_counterexample|{c6}\"",
        "  ]",
        "",
        "private def checkScheduled (name : String) (chunkBytes : Nat) (bs expected : List UInt8) : String :=",
        "  let b1 := compPaths.filterMap fun p => if decodeStreamScheduled 1 (by decide) p 4 chunkBytes bs == some expected then none else some s!\"{pathName p}@cap1\"",
        "  let b2 := compPaths.filterMap fun p => if decodeStreamScheduled 2 (by decide) p 4 chunkBytes bs == some expected then none else some s!\"{pathName p}@cap2\"",
        "  let b4 := compPaths.filterMap fun p => if decodeStreamScheduled 4 (by decide) p 4 chunkBytes bs == some expected then none else some s!\"{pathName p}@cap4\"",
        "  let bad := b1 ++ b2 ++ b4",
        "  s!\"SCHED|{name}|{bad.length}|{String.intercalate \",\" bad}\"",
        "",
        "private def checkScheduledInvalid (name : String) (chunkBytes : Nat) (bs : List UInt8) : String :=",
        "  let b1 := compPaths.filterMap fun p => if (decodeStreamScheduled 1 (by decide) p 4 chunkBytes bs).isNone then none else some s!\"{pathName p}@cap1\"",
        "  let b2 := compPaths.filterMap fun p => if (decodeStreamScheduled 2 (by decide) p 4 chunkBytes bs).isNone then none else some s!\"{pathName p}@cap2\"",
        "  let b4 := compPaths.filterMap fun p => if (decodeStreamScheduled 4 (by decide) p 4 chunkBytes bs).isNone then none else some s!\"{pathName p}@cap4\"",
        "  let bad := b1 ++ b2 ++ b4",
        "  s!\"SCHED|{name}|{bad.length}|{String.intercalate \",\" bad}\"",
        "",
        "private def checkExtinction34k (bs p1 p2 : List UInt8) : String :=",
        "  let p0 := ((List.range 128).map fun i => List.replicate 258 (UInt8.ofNat (65 + i % 16))).flatten",
        "  let expected := p0 ++ p1 ++ p2",
        "  match parseGzipHeader bs with",
        "  | none => \"EXT34K|false|hdr_none|0|0|false|false|false\"",
        "  | some hdrEnd =>",
        "      match planAndDecodeTypedMember bs hdrEnd 4 64 with",
        "      | none => \"EXT34K|false|plan_none|0|0|false|false|false\"",
        "      | some (_, blocks) =>",
        "          match blocks with",
        "          | (_, cP) :: (_, cA) :: _ =>",
        "              let allDyn := blocks.length == 3 && blocks.all fun p => p.1 == .dynamic",
        "              let φP_ok := match extractChunkWindowMap4K? 32768 cP with | some φ => isAllBytesB φ | none => false",
        "              let dsA_ok := Upigz.Wave5Composition.directSuffixDecode cA (Upigz.RingLinear.tailN 32768 p0) == some p1",
        "              let schedOk := decodeMemberScheduled 4 (by decide) .w5SplitDirect2T 4 64 bs == some (expected, [])",
        "              let syms := (blocks.map Prod.snd).flatten",
        "              let tbl := encodeCheckpoints4K 32768 syms",
        "              let totalLen := outEnd 32768 tbl.cmds",
        "              let lastOut := match tbl.checkpoints.getLast? with | some cp => cp.outPos | none => 0",
        "              let tailGap := totalLen - lastOut",
        "              let maxGap := max (maxConsecGap tbl.checkpoints) tailGap",
        "              let ckptOk := tbl.checkpoints.length ≥ 9 && checkCpsValid tbl.cmds.length tbl.checkpoints &&",
        "                            checkCpsSorted tbl.checkpoints && checkCpsGap 4354 tbl.checkpoints &&",
        "                            tailGap ≤ 4354 && totalLen == 32768 + expected.length",
        "              let expLenOk := expected.length == 33750 && allDyn",
        "              let ok := expLenOk && φP_ok && dsA_ok && schedOk && ckptOk",
        "              s!\"EXT34K|{ok}|len={expected.length},blks={blocks.length}|{tbl.checkpoints.length}|{maxGap}|{φP_ok}|{dsA_ok}|{schedOk}\"",
        "          | _ => s!\"EXT34K|false|blks={blocks.length}|0|0|false|false|false\"",
        "",
    ]

    # Single batched #eval emitting all results cleanly as one newline-joined string.
    lines.append("#eval IO.println <| String.intercalate \"\\n\" (")
    lines.append("  [")
    eval_entries: List[str] = []
    for c in base_cases:
        bs_str = bytes_to_lean_list(c.data)
        if c.expected_valid:
            assert c.expected_payload is not None
            exp_str = bytes_to_lean_list(c.expected_payload)
            eval_entries.append(f'    checkValid "{c.name}" {bs_str} {exp_str}')
        else:
            eval_entries.append(f'    checkInvalid "{c.name}" {bs_str}')
    for c in comp_cases:
        if c.name == "large_3block_rle_34k_extinction":
            continue
        bs_str = bytes_to_lean_list(c.data)
        assert c.expected_payload is not None
        exp_str = bytes_to_lean_list(c.expected_payload)
        fake_str = "none" if c.fake_hdr_offset is None else f"(some {c.fake_hdr_offset})"
        do_single = "true" if c.single_member_checks else "false"
        req_dyn = "true" if c.require_dynamic_block else "false"
        eval_entries.append(
            f'    checkLargeCase "{c.name}" {c.chunk_bytes} {fake_str} {do_single} '
            f'{c.min_blocks} {req_dyn} {bs_str} {exp_str}'
        )
    for adv_name in heavy_adv_names:
        c = base_by_name[adv_name]
        eval_entries.append(f'    checkHeavyAdv "{c.name}" {bytes_to_lean_list(c.data)}')

    # Exact CheckpointEncoder.extractWindowViaCheckpoints checks (n=64 where all dists <= 64).
    ov_case = base_by_name["hand_dyn_overlapping_d1_d2_d3_d7"]
    eval_entries.append(
        f'    checkCkptWindowExtract "{ov_case.name}" {bytes_to_lean_list(ov_case.data)} '
        f'{bytes_to_lean_list(ov_case.expected_payload or b"")} 64'
    )
    large_by_name = {c.name: c for c in comp_cases}
    # Check exact extractWindowViaCheckpoints on a real large zlib dynamic stream with n=2048 (dist < 2048).
    # Plus tail traceBackCheckedWithCheckpoints at n=32768 on large_zlib_prose_L6 (3200 bytes).
    lp6 = large_by_name["large_zlib_prose_L6"]
    eval_entries.append(
        f'    checkCkptTailBytes "{lp6.name}" {bytes_to_lean_list(lp6.data)} '
        f'{bytes_to_lean_list(lp6.expected_payload or b"")} 32768 64'
    )
    lj6 = large_by_name["large_zlib_json_L6"]
    eval_entries.append(
        f'    checkCkptWindowExtract "{lj6.name}" {bytes_to_lean_list(lj6.data)} '
        f'{bytes_to_lean_list(lj6.expected_payload or b"")} 2880'
    )
    # ScheduledDecode checks across 4 core paths and cap in {1, 2, 4}.
    for sname in [
        "multimember_dyn_stored_fixed_fhcrc",
        "multimember_6_mixed_fhcrc_fakehdr",
        "embedded_fake_header_stored",
        "embedded_fake_header_dyn_stored_probe",
    ]:
        sc = large_by_name[sname]
        eval_entries.append(
            f'    checkScheduled "{sc.name}" {sc.chunk_bytes} '
            f'{bytes_to_lean_list(sc.data)} {bytes_to_lean_list(sc.expected_payload or b"")}'
        )
    for bad_name in [
        "adv_mm_truncated_member2",
        "adv_mm_bad_crc_member2",
        "adv_mm_bad_isize_member2",
    ]:
        bc = base_by_name[bad_name]
        eval_entries.append(
            f'    checkScheduledInvalid "{bc.name}" 16 {bytes_to_lean_list(bc.data)}'
        )
    ext34 = large_by_name["large_3block_rle_34k_extinction"]
    assert ext34.expected_payload is not None
    ext34_p1 = ext34.expected_payload[33024:33437]
    ext34_p2 = ext34.expected_payload[33437:]
    eval_entries.append(
        f'    checkExtinction34k {bytes_to_lean_list(ext34.data)} '
        f'{bytes_to_lean_list(ext34_p1)} {bytes_to_lean_list(ext34_p2)}'
    )
    lines.append(",\n".join(eval_entries))
    lines.append("  ] ++ checkCounterexamples")
    lines.append(")")
    lines.append("")
    return "\n".join(lines)


def run_lean_batch(
    repo_root: pathlib.Path,
    base_cases: Sequence[VectorCase],
    comp_cases: Sequence[VectorCase],
    heavy_adv_names: Sequence[str],
) -> Tuple[Dict[str, object], float]:
    lean_src = build_lean_harness(base_cases, comp_cases, heavy_adv_names)
    t0 = time.monotonic()
    with tempfile.TemporaryDirectory(prefix="upigz_rfc_diff_") as tmpdir:
        tmp_lean = pathlib.Path(tmpdir) / "DiffCheck.lean"
        tmp_lean.write_text(lean_src, encoding="utf-8")
        proc = subprocess.run(
            ["lake", "--dir", "lean", "env", "lean", str(tmp_lean)],
            cwd=str(repo_root),
            capture_output=True,
            text=True,
            check=False,
        )
    elapsed = time.monotonic() - t0
    if proc.returncode != 0:
        raise RuntimeError(
            f"Lean batch evaluation failed (rc={proc.returncode}):\n"
            f"STDOUT:\n{proc.stdout}\nSTDERR:\n{proc.stderr}"
        )

    base_results: Dict[str, Dict[str, object]] = {}
    comp_results: Dict[str, Dict[str, object]] = {}
    heavy_adv_results: Dict[str, Dict[str, object]] = {}
    ckpt_window_results: List[Dict[str, object]] = []
    ckpt_tail_results: List[Dict[str, object]] = []
    cx_results: List[Dict[str, object]] = []
    sched_results: List[Dict[str, object]] = []
    ext34k_result: Optional[Dict[str, object]] = None

    theorem_names = {
        "prefilter_not_complete_counterexample": "Upigz.BoundaryDiscovery.prefilter_not_complete_counterexample",
        "prefilter_false_positive_counterexample": "Upigz.BoundaryDiscovery.prefilter_false_positive_counterexample",
        "retry_cap_exhaustion_counterexample": "Upigz.BoundaryDiscovery.retry_cap_exhaustion_counterexample",
        "embeddedFakeHeaderMember_triggers_probe": "Upigz.MultiMemberPlan.embeddedFakeHeaderMember_triggers_probe",
        "embedded_fake_header_reconciled_vector": "Upigz.MultiMemberPlan.embedded_fake_header_reconciled_vector",
        "naive_pool_deadlock_counterexample": "Upigz.ParallelSchedule.naive_pool_deadlock_counterexample",
    }

    for raw_line in proc.stdout.splitlines():
        line = raw_line.strip()
        if not line or "|" not in line:
            continue
        parts = line.split("|")
        if parts[0] == "COMP":
            # COMP|name|refOk|badHeavyLen|badHeavy|badCompLen|badComp|plannedOk|probeOk|
            #   singleStatus|blockCount|btypes|ringW3Ok|ringW5Ok|ckptOk|cpCount|maxGap
            if len(parts) != 17:
                raise RuntimeError(f"Malformed COMP line: {line}")
            (
                _, name, ref_ok_s, bad_h_cnt, bad_h_s, bad_c_cnt, bad_c_s,
                planned_s, probe_s, s_status, b_cnt_s, btypes_s,
                rw3_s, rw5_s, ckpt_s, cp_cnt_s, max_gap_s,
            ) = parts
            comp_results[name] = {
                "ref_ok": ref_ok_s == "true",
                "heavy_poison_mismatch_count": int(bad_h_cnt),
                "heavy_poison_mismatches": [p for p in bad_h_s.split(",") if p],
                "heavy_poison_dispatches_checked": 6,
                "compositional_mismatch_count": int(bad_c_cnt),
                "compositional_mismatches": [p for p in bad_c_s.split(",") if p],
                "compositional_dispatches_checked": 4,
                "planned_stream_ok": planned_s == "true",
                "probe_header_ok": probe_s == "true",
                "single_member_status": s_status,
                "decoded_block_count": int(b_cnt_s),
                "decoded_block_types": [] if btypes_s == "_" else [int(x) for x in btypes_s.split(",")],
                "ring_replay_w3_ok": rw3_s == "true",
                "ring_replay_w5ht_ok": rw5_s == "true",
                "checkpoint_4k_ok": ckpt_s == "true",
                "checkpoint_count": int(cp_cnt_s),
                "checkpoint_max_gap_bytes": int(max_gap_s),
            }
        elif parts[0] == "HEAVY_ADV":
            _, name, bad_h_cnt, bad_c_cnt, planned_s = parts
            heavy_adv_results[name] = {
                "heavy_poison_all_6_rejected": int(bad_h_cnt) == 0,
                "compositional_all_4_rejected": int(bad_c_cnt) == 0,
                "planned_stream_rejected": planned_s == "true",
            }
        elif parts[0] == "CKPT_WIN":
            _, name, ok_s, detail = parts
            ckpt_window_results.append({"name": name, "ok": ok_s == "true", "detail": detail})
        elif parts[0] == "CKPT_TAIL":
            _, name, ok_s, detail = parts
            ckpt_tail_results.append({"name": name, "ok": ok_s == "true", "detail": detail})
        elif parts[0] == "SCHED":
            _, name, bad_cnt_s, bad_s = parts
            sched_results.append({
                "name": name,
                "ok": int(bad_cnt_s) == 0,
                "checks_total": 12,
                "mismatches": [p for p in bad_s.split(",") if p],
            })
        elif parts[0] == "EXT34K":
            _, ok_s, detail, cp_cnt_s, max_gap_s, phi_p_s, ds_a_s, sched_ok_s = parts
            ext34k_result = {
                "name": "large_3block_rle_34k_extinction",
                "ok": ok_s == "true",
                "detail": detail,
                "checkpoint_count": int(cp_cnt_s),
                "checkpoint_max_gap_bytes": int(max_gap_s),
                "phi_p_all_bytes": phi_p_s == "true",
                "direct_suffix_a_ok": ds_a_s == "true",
                "scheduled_split2t_ok": sched_ok_s == "true",
            }
        elif parts[0] == "CX":
            _, name, ok_s = parts
            cx_results.append({
                "name": name,
                "theorem": theorem_names.get(name, name),
                "eval_ok": ok_s == "true",
            })
        elif len(parts) == 6:
            name, kind, ref_ok_s, ref_tag, bad_cnt_s, bad_paths_s = parts
            base_results[name] = {
                "kind": kind,
                "ref_ok": ref_ok_s == "true",
                "ref_result": ref_tag,
                "dispatch_mismatch_count": int(bad_cnt_s),
                "dispatch_mismatches": [p for p in bad_paths_s.split(",") if p],
                "dispatches_checked": 6,
            }

    return {
        "base": base_results,
        "comp": comp_results,
        "heavy_adv": heavy_adv_results,
        "ckpt_window": ckpt_window_results,
        "ckpt_tail": ckpt_tail_results,
        "counterexamples": cx_results,
        "scheduled": sched_results,
        "ext34k": ext34k_result,
    }, elapsed


def main() -> int:
    script_path = pathlib.Path(__file__).resolve()
    repo_root = script_path.parents[2]
    out_json = script_path.with_name("rfc_diff_vectors.json")

    base_cases = build_vectors()
    comp_cases = build_large_and_compositional_vectors()
    heavy_adv_names = [
        "adv_bad_fhcrc",
        "adv_bad_crc32",
        "adv_bad_isize",
        "adv_trailing_garbage",
        "adv_reserved_flg_0x20",
        "adv_btype_11",
        "adv_mm_truncated_member2",
        "adv_mm_bad_crc_member2",
        "adv_mm_bad_isize_member2",
    ]
    lean_out, lean_elapsed = run_lean_batch(repo_root, base_cases, comp_cases, heavy_adv_names)

    base_results = lean_out["base"]  # type: ignore[assignment]
    comp_results = lean_out["comp"]  # type: ignore[assignment]
    heavy_adv_results = lean_out["heavy_adv"]  # type: ignore[assignment]
    ckpt_window_results = lean_out["ckpt_window"]  # type: ignore[assignment]
    ckpt_tail_results = lean_out["ckpt_tail"]  # type: ignore[assignment]
    cx_results = lean_out["counterexamples"]  # type: ignore[assignment]
    sched_results = lean_out["scheduled"]  # type: ignore[assignment]
    ext34k_result = lean_out["ext34k"]  # type: ignore[assignment]

    if len(base_results) != len(base_cases):
        missing = [c.name for c in base_cases if c.name not in base_results]
        raise RuntimeError(f"Missing Lean results for base vectors: {missing}")
    comp_non_34k = [c for c in comp_cases if c.name != "large_3block_rle_34k_extinction"]
    if len(comp_results) != len(comp_non_34k):
        missing = [c.name for c in comp_non_34k if c.name not in comp_results]
        raise RuntimeError(f"Missing Lean results for compositional vectors: {missing}")
    if ext34k_result is None:
        raise RuntimeError("Missing Lean EXT34K result")

    records: List[Dict[str, object]] = []
    valid_total = 0
    valid_mismatches = 0
    dispatch_checks_total = 0
    dispatch_checks_passed = 0
    adv_total = 0
    adv_lean_rejected = 0
    adv_dispatch_all_rejected = 0
    zlib_strictness_notes: List[Dict[str, str]] = []

    for c in base_cases:
        py = test_python_stdlib(c.data)
        gzip_bytes = py.pop("_gzip_bytes", None)
        zlib_bytes = py.pop("_zlib_bytes", None)
        lr = base_results[c.name]

        dispatch_checks_total += 6
        dispatch_checks_passed += 6 - int(lr["dispatch_mismatch_count"])

        rec: Dict[str, object] = {
            "name": c.name,
            "category": c.category,
            "expected_valid": c.expected_valid,
            "compressed_len": len(c.data),
            "expected_payload_len": len(c.expected_payload) if c.expected_payload is not None else None,
            "btypes": c.btypes,
            "notes": c.notes,
            "python_stdlib": py,
            "lean": lr,
        }

        if c.expected_valid:
            valid_total += 1
            py_gzip_exact = gzip_bytes == c.expected_payload
            py_zlib_exact = (
                zlib_bytes == c.expected_payload
                if c.category != "valid_lean_reference" or c.name != "lean_three_member_concat"
                else None
            )
            if c.name == "zlib_multimember_L1_L6_L9":
                py_zlib_exact = None  # zlib.decompress stops after first member unless looped
            rec["python_gzip_exact_match"] = py_gzip_exact
            rec["python_zlib_decompress_exact_match"] = py_zlib_exact
            ok = bool(lr["ref_ok"]) and int(lr["dispatch_mismatch_count"]) == 0 and py_gzip_exact
            if not ok:
                valid_mismatches += 1
            rec["status"] = "PASS" if ok else "FAIL"
            if py_zlib_exact is False and py_gzip_exact:
                note = "gzip.decompress handles multi-member concatenation; single-shot zlib.decompress(wbits=31) handles single member only."
                rec["strictness_note"] = note
                zlib_strictness_notes.append({"vector": c.name, "difference": note})
        else:
            adv_total += 1
            lean_rej = bool(lr["ref_ok"])
            all_disp_rej = int(lr["dispatch_mismatch_count"]) == 0
            if lean_rej:
                adv_lean_rejected += 1
            if all_disp_rej:
                adv_dispatch_all_rejected += 1
            rec["status"] = "PASS" if (lean_rej and all_disp_rej) else "FAIL"

            # Explicitly document any stdlib vs Lean strictness delta (never hide it!).
            diffs: List[str] = []
            if py.get("gzip_ok"):
                diffs.append(
                    f"Python gzip.decompress ACCEPTED this vector (len={py.get('gzip_len')}), whereas Lean rejected it."
                )
            if py.get("zlib_decompress_ok"):
                diffs.append(
                    f"Python zlib.decompress(wbits=31) ACCEPTED this vector (len={py.get('zlib_decompress_len')}), whereas Lean rejected it."
                )
            if py.get("zlib_dobj_ok") and c.name == "adv_trailing_garbage":
                diffs.append(
                    f"Python zlib.decompressobj(wbits=31) reached eof=True with unused_data={py.get('zlib_dobj_unused_len')} byte(s) (streaming API leaves trailing bytes unconsumed), whereas Lean decodeAllMembers rejects trailing garbage."
                )
            elif py.get("zlib_dobj_ok") and not py.get("gzip_ok"):
                diffs.append(
                    f"Python zlib.decompressobj(wbits=31) returned eof=True (unused_data={py.get('zlib_dobj_unused_len')}), whereas Lean rejected it."
                )
            if diffs:
                joined = " ".join(diffs)
                rec["strictness_note"] = joined
                zlib_strictness_notes.append({"vector": c.name, "difference": joined})

        records.append(rec)

    comp_passed = 0
    comp_dispatch_total = 0
    comp_dispatch_passed = 0
    planned_passed = 0
    ring_w3_passed = 0
    ring_w5ht_passed = 0
    ckpt_4k_total = 0
    ckpt_4k_passed = 0
    ckpt_max_gap_seen = 0
    probe_total = 0
    probe_passed = 0

    for c in comp_cases:
        py = test_python_stdlib(c.data)
        gzip_bytes = py.pop("_gzip_bytes", None)
        zlib_bytes = py.pop("_zlib_bytes", None)
        valid_total += 1
        py_gzip_exact = gzip_bytes == c.expected_payload
        if c.name == "large_3block_rle_34k_extinction":
            ok = bool(ext34k_result["ok"]) and py_gzip_exact
            if ext34k_result["ok"]:
                comp_passed += 1
            else:
                valid_mismatches += 1
            ckpt_max_gap_seen = max(ckpt_max_gap_seen, int(ext34k_result["checkpoint_max_gap_bytes"]))
            records.append({
                "name": c.name,
                "category": c.category,
                "expected_valid": True,
                "compressed_len": len(c.data),
                "expected_payload_len": len(c.expected_payload) if c.expected_payload is not None else None,
                "btypes": c.btypes,
                "chunk_bytes": c.chunk_bytes,
                "fake_hdr_offset": None,
                "notes": c.notes,
                "python_stdlib": py,
                "python_gzip_exact_match": py_gzip_exact,
                "python_zlib_decompress_exact_match": zlib_bytes == c.expected_payload,
                "lean": ext34k_result,
                "status": "PASS" if ok else "FAIL",
            })
            continue
        cr = comp_results[c.name]

        dispatch_checks_total += 6
        dispatch_checks_passed += 6 - int(cr["heavy_poison_mismatch_count"])
        comp_dispatch_total += 4
        comp_dispatch_passed += 4 - int(cr["compositional_mismatch_count"])
        if cr["planned_stream_ok"]:
            planned_passed += 1
        if c.fake_hdr_offset is not None:
            probe_total += 1
            if cr["probe_header_ok"]:
                probe_passed += 1

        single_ok = True
        if c.single_member_checks:
            ckpt_4k_total += 1
            if cr["ring_replay_w3_ok"]:
                ring_w3_passed += 1
            if cr["ring_replay_w5ht_ok"]:
                ring_w5ht_passed += 1
            if cr["checkpoint_4k_ok"]:
                ckpt_4k_passed += 1
            ckpt_max_gap_seen = max(ckpt_max_gap_seen, int(cr["checkpoint_max_gap_bytes"]))
            single_ok = cr["single_member_status"] == "OK"

        is_multimember = c.name in (
            "embedded_fake_header_stored",
            "multimember_dyn_stored_fixed_fhcrc",
            "multimember_6_mixed_fhcrc_fakehdr",
        )
        py_zlib_exact = None if is_multimember else (zlib_bytes == c.expected_payload)

        ok = (
            bool(cr["ref_ok"])
            and int(cr["heavy_poison_mismatch_count"]) == 0
            and int(cr["compositional_mismatch_count"]) == 0
            and bool(cr["planned_stream_ok"])
            and bool(cr["probe_header_ok"])
            and single_ok
            and py_gzip_exact
        )
        if ok:
            comp_passed += 1
        else:
            valid_mismatches += 1

        records.append({
            "name": c.name,
            "category": c.category,
            "expected_valid": True,
            "compressed_len": len(c.data),
            "expected_payload_len": len(c.expected_payload) if c.expected_payload is not None else None,
            "btypes": cr["decoded_block_types"] if c.single_member_checks else c.btypes,
            "chunk_bytes": c.chunk_bytes,
            "fake_hdr_offset": c.fake_hdr_offset,
            "notes": c.notes,
            "python_stdlib": py,
            "python_gzip_exact_match": py_gzip_exact,
            "python_zlib_decompress_exact_match": py_zlib_exact,
            "lean": {
                "ref_ok": cr["ref_ok"],
                "heavy_poison_mismatch_count": cr["heavy_poison_mismatch_count"],
                "heavy_poison_mismatches": cr["heavy_poison_mismatches"],
                "dispatches_checked": 6,
                "compositional_mismatch_count": cr["compositional_mismatch_count"],
                "compositional_mismatches": cr["compositional_mismatches"],
                "compositional_dispatches_checked": 4,
                "planned_stream_ok": cr["planned_stream_ok"],
                "probe_header_ok": cr["probe_header_ok"],
                "single_member_status": cr["single_member_status"],
                "decoded_block_count": cr["decoded_block_count"],
                "decoded_block_types": cr["decoded_block_types"],
                "ring_replay_w3_ok": cr["ring_replay_w3_ok"],
                "ring_replay_w5ht_ok": cr["ring_replay_w5ht_ok"],
                "checkpoint_4k_ok": cr["checkpoint_4k_ok"],
                "checkpoint_count": cr["checkpoint_count"],
                "checkpoint_max_gap_bytes": cr["checkpoint_max_gap_bytes"],
            },
            "status": "PASS" if ok else "FAIL",
        })

    heavy_adv_passed = sum(
        1 for v in heavy_adv_results.values()
        if v["heavy_poison_all_6_rejected"]
        and v["compositional_all_4_rejected"]
        and v["planned_stream_rejected"]
    )
    ckpt_win_passed = sum(1 for r in ckpt_window_results if r["ok"])
    ckpt_tail_passed = sum(1 for r in ckpt_tail_results if r["ok"])
    cx_passed = sum(1 for r in cx_results if r["eval_ok"])
    sched_passed = sum(1 for r in sched_results if r["ok"])

    summary = {
        "schema_version": 3,
        "script": "research/lean_distillation/rfc_diff_vectors.py",
        "lean_eval_method": "lake --dir lean env lean with #eval and #check (no native_decide)",
        "lean_eval_seconds": round(lean_elapsed, 3),
        "poisoned_candidates": [1, 13, 19, 999],
        "heavy_poisoned_candidates": [1, 3, 5, 13, 18, 19, 23, 31, 64, 127, 255, 999, 99999],
        "dispatch_paths": [
            "direct1T",
            "w3M3aTokenRing",
            "w5HighThreadTokenRing",
            "w5HighThread6A",
            "w5SplitDirect2T",
            "fallbackDirect",
        ],
        "compositional_dispatch_paths": [
            "direct1T",
            "w3M3aTokenRing",
            "w5HighThread6A",
            "w5SplitDirect2T",
        ],
        "totals": {
            "total_vectors": len(records),
            "base_vectors": len(base_cases),
            "large_and_compositional_vectors": len(comp_cases),
            "valid_vectors": valid_total,
            "valid_mismatches": valid_mismatches,
            "adversarial_vectors": adv_total,
            "adversarial_lean_rejected": adv_lean_rejected,
            "adversarial_all_dispatches_rejected": adv_dispatch_all_rejected,
            "dispatch_parity_checks_total": dispatch_checks_total,
            "dispatch_parity_checks_passed": dispatch_checks_passed,
        },
        "compositional_checks_summary": {
            "vectors_total": len(comp_cases),
            "vectors_passed": comp_passed,
            "compositional_dispatch_checks_total": comp_dispatch_total,
            "compositional_dispatch_checks_passed": comp_dispatch_passed,
            "planned_stream_passed": planned_passed,
            "planned_stream_total": len(comp_non_34k),
            "fake_header_probes_passed": probe_passed,
            "fake_header_probes_total": probe_total,
            "single_member_ring_and_checkpoint_total": ckpt_4k_total,
            "ring_replay_w3_passed": ring_w3_passed,
            "ring_replay_w5ht_passed": ring_w5ht_passed,
            "checkpoint_4k_passed": ckpt_4k_passed,
            "checkpoint_4k_max_gap_bytes": ckpt_max_gap_seen,
            "checkpoint_4k_gap_limit_bytes": 4354,
            "heavy_poisoned_adversarial_passed": heavy_adv_passed,
            "heavy_poisoned_adversarial_total": len(heavy_adv_names),
            "checkpoint_window_extract_passed": ckpt_win_passed,
            "checkpoint_window_extract_total": len(ckpt_window_results),
            "checkpoint_tail_traceback_passed": ckpt_tail_passed,
            "checkpoint_tail_traceback_total": len(ckpt_tail_results),
            "counterexamples_passed": cx_passed,
            "counterexamples_total": len(cx_results),
            "scheduled_decode_passed": sched_passed,
            "scheduled_decode_total": len(sched_results),
            "extinction_34k_ok": bool(ext34k_result["ok"]),
        },
        "scheduled_decode_checks": sched_results,
        "extinction_34k_check": ext34k_result,
        "heavy_poisoned_adversarial_checks": heavy_adv_results,
        "checkpoint_window_extract_checks": ckpt_window_results,
        "checkpoint_tail_traceback_checks": ckpt_tail_results,
        "counterexample_checks": cx_results,
        "zlib_vs_lean_strictness_notes": zlib_strictness_notes,
        "vectors": records,
    }

    out_json.write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")

    print(
        f"Vectors: {len(records)} total "
        f"({len(base_cases)} base + {len(comp_cases)} large/compositional; "
        f"{valid_total} valid, {valid_mismatches} valid mismatches; "
        f"{adv_total} adversarial, {adv_lean_rejected}/{adv_total} Lean rejected, "
        f"{adv_dispatch_all_rejected}/{adv_total} all-6-dispatch rejected; "
        f"dispatch parity {dispatch_checks_passed}/{dispatch_checks_total}; "
        f"compositional parity {comp_dispatch_passed}/{comp_dispatch_total}; "
        f"planned {planned_passed}/{len(comp_non_34k)}; "
        f"ring W3 {ring_w3_passed}/{ckpt_4k_total}, W5HT {ring_w5ht_passed}/{ckpt_4k_total}; "
        f"ckpt4K {ckpt_4k_passed}/{ckpt_4k_total} (max gap {ckpt_max_gap_seen} <= 4354); "
        f"ckptWin {ckpt_win_passed}/{len(ckpt_window_results)}, "
        f"ckptTail {ckpt_tail_passed}/{len(ckpt_tail_results)}; "
        f"probes {probe_passed}/{probe_total}; "
        f"heavyAdv {heavy_adv_passed}/{len(heavy_adv_names)}; "
        f"scheduled {sched_passed}/{len(sched_results)}; "
        f"ext34k {'PASS' if ext34k_result['ok'] else 'FAIL'} (cps={ext34k_result['checkpoint_count']}, maxGap={ext34k_result['checkpoint_max_gap_bytes']}); "
        f"counterexamples {cx_passed}/{len(cx_results)}; "
        f"Lean #eval {lean_elapsed:.2f}s)"
    )
    if zlib_strictness_notes:
        print(f"Documented zlib vs Lean strictness notes: {len(zlib_strictness_notes)}")
        for n in zlib_strictness_notes:
            print(f"  - {n['vector']}: {n['difference']}")

    all_ok = (
        valid_mismatches == 0
        and adv_lean_rejected == adv_total
        and adv_dispatch_all_rejected == adv_total
        and comp_passed == len(comp_cases)
        and heavy_adv_passed == len(heavy_adv_names)
        and ckpt_win_passed == len(ckpt_window_results)
        and ckpt_tail_passed == len(ckpt_tail_results)
        and cx_passed == len(cx_results)
        and sched_passed == len(sched_results)
        and bool(ext34k_result["ok"])
    )
    return 0 if all_ok else 1


if __name__ == "__main__":
    sys.exit(main())
