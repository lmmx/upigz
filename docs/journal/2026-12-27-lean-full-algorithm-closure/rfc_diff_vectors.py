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
    return "[" + ", ".join(str(b) for b in bs) + "]"


def build_lean_harness(cases: Sequence[VectorCase]) -> str:
    lines = [
        "import Upigz.BitDecoder",
        "import Upigz.EndToEnd",
        "",
        "open Upigz.StreamIntegrity",
        "open Upigz.BitDecoder",
        "open Upigz.EndToEnd",
        "",
        "private def poisonedCands : List Nat := [1, 13, 19, 999]",
        "private def allPaths : List W5DispatchPath :=",
        "  [ .direct1T",
        "  , .w3M3aTokenRing",
        "  , .w5HighThreadTokenRing",
        "  , .w5HighThread6A",
        "  , .w5SplitDirect2T",
        "  , .fallbackDirect",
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
    ]

    # Single batched #eval emitting all results cleanly as one newline-joined string.
    lines.append("#eval IO.println <| String.intercalate \"\\n\" [")
    eval_entries: List[str] = []
    for c in cases:
        bs_str = bytes_to_lean_list(c.data)
        if c.expected_valid:
            assert c.expected_payload is not None
            exp_str = bytes_to_lean_list(c.expected_payload)
            eval_entries.append(f'  checkValid "{c.name}" {bs_str} {exp_str}')
        else:
            eval_entries.append(f'  checkInvalid "{c.name}" {bs_str}')
    lines.append(",\n".join(eval_entries))
    lines.append("]")
    lines.append("")
    return "\n".join(lines)


def run_lean_batch(repo_root: pathlib.Path, cases: Sequence[VectorCase]) -> Tuple[Dict[str, Dict[str, object]], float]:
    lean_src = build_lean_harness(cases)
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

    results: Dict[str, Dict[str, object]] = {}
    for raw_line in proc.stdout.splitlines():
        line = raw_line.strip()
        if not line or "|" not in line:
            continue
        parts = line.split("|")
        if len(parts) != 6:
            continue
        name, kind, ref_ok_s, ref_tag, bad_cnt_s, bad_paths_s = parts
        results[name] = {
            "kind": kind,
            "ref_ok": ref_ok_s == "true",
            "ref_result": ref_tag,
            "dispatch_mismatch_count": int(bad_cnt_s),
            "dispatch_mismatches": [p for p in bad_paths_s.split(",") if p],
            "dispatches_checked": 6,
        }
    return results, elapsed


def main() -> int:
    script_path = pathlib.Path(__file__).resolve()
    repo_root = script_path.parents[2]
    out_json = script_path.with_name("rfc_diff_vectors.json")

    cases = build_vectors()
    lean_results, lean_elapsed = run_lean_batch(repo_root, cases)

    if len(lean_results) != len(cases):
        missing = [c.name for c in cases if c.name not in lean_results]
        raise RuntimeError(f"Missing Lean results for vectors: {missing}")

    records: List[Dict[str, object]] = []
    valid_total = 0
    valid_mismatches = 0
    dispatch_checks_total = 0
    dispatch_checks_passed = 0
    adv_total = 0
    adv_lean_rejected = 0
    adv_dispatch_all_rejected = 0
    zlib_strictness_notes: List[Dict[str, str]] = []

    for c in cases:
        py = test_python_stdlib(c.data)
        gzip_bytes = py.pop("_gzip_bytes", None)
        zlib_bytes = py.pop("_zlib_bytes", None)
        lr = lean_results[c.name]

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

    summary = {
        "schema_version": 1,
        "script": "research/lean_distillation/rfc_diff_vectors.py",
        "lean_eval_method": "lake --dir lean env lean with #eval (no native_decide)",
        "lean_eval_seconds": round(lean_elapsed, 3),
        "poisoned_candidates": [1, 13, 19, 999],
        "dispatch_paths": [
            "direct1T",
            "w3M3aTokenRing",
            "w5HighThreadTokenRing",
            "w5HighThread6A",
            "w5SplitDirect2T",
            "fallbackDirect",
        ],
        "totals": {
            "total_vectors": len(records),
            "valid_vectors": valid_total,
            "valid_mismatches": valid_mismatches,
            "adversarial_vectors": adv_total,
            "adversarial_lean_rejected": adv_lean_rejected,
            "adversarial_all_dispatches_rejected": adv_dispatch_all_rejected,
            "dispatch_parity_checks_total": dispatch_checks_total,
            "dispatch_parity_checks_passed": dispatch_checks_passed,
        },
        "zlib_vs_lean_strictness_notes": zlib_strictness_notes,
        "vectors": records,
    }

    out_json.write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")

    print(
        f"Vectors: {len(records)} total "
        f"({valid_total} valid, {valid_mismatches} valid mismatches; "
        f"{adv_total} adversarial, {adv_lean_rejected}/{adv_total} Lean rejected, "
        f"{adv_dispatch_all_rejected}/{adv_total} all-6-dispatch rejected; "
        f"dispatch parity {dispatch_checks_passed}/{dispatch_checks_total}; "
        f"Lean #eval {lean_elapsed:.2f}s)"
    )
    if zlib_strictness_notes:
        print(f"Documented zlib vs Lean strictness notes: {len(zlib_strictness_notes)}")
        for n in zlib_strictness_notes:
            print(f"  - {n['vector']}: {n['difference']}")

    if valid_mismatches != 0 or adv_lean_rejected != adv_total or adv_dispatch_all_rejected != adv_total:
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
