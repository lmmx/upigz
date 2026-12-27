//! Differential semantic twins for the 5 compositional Lean 4 modules:
//! 1. `Upigz.BoundaryDiscovery` (bit-level probes, bounded retry, suffix independence, counterexamples)
//! 2. `Upigz.MultiMemberPlan` (speculative header probing, chunk planning, reconciliation, embedded fake headers)
//! 3. `Upigz.CheckpointEncoder` (4 KiB checkpoint encoding, gap bound, checked lookup & window extraction)
//! 4. `Upigz.RingReplay` (real bounded rolling-ring replay for stored/fixed/dynamic blocks at W3/W5HT thresholds)
//! 5. `Upigz.ParallelSchedule` (bounded-credit out-of-order pipeline simulator, deadlock counterexample, 2T equivalence)

use crate::deflate::{
    crc32, write_dynamic_block, write_fixed_block, write_stored_block, BitWriter, DEFLATE_WINDOW,
};
use crate::dynamic_rfc::{
    decode_all_members, decode_deflate_block_step, decode_deflate_stream, decode_gzip_member_one,
    kraft_check, parse_gzip_header, read_bit, read_bits_lsb, read_precode_lens, read_u16_le,
    CL_ORDER, VECTOR_MEMBER_3, VECTOR_PAYLOAD_3, W3_REWIND_AT, W5_HT_REWIND_AT,
};
use crate::strengthened::{
    find_cmd_from, select_checkpoint, trace_back_checked, RingItem, VECTOR_MEMBER_1,
    VECTOR_MEMBER_2, VECTOR_PAYLOAD_1, VECTOR_PAYLOAD_2,
};
use crate::w2::{
    build_offset_cmds, crc_combine_fast, encode_symbols, encode_trailer, parse_trailer,
    Checkpoint, OffsetCmd, OffsetCmdKind, TokenCmd,
};
use crate::{
    all_true_boundaries, decode_until_stop, dists_within_lz77, extract_window, init_window,
    resolve_lz77, resolve_sym, short_init_window, BlockDecoder, BlockStep, BlockType, LZ77Symbol,
    WindowMap, WindowSym,
};

/// Default 4 KiB checkpoint stride (`Upigz.CheckpointEncoder.checkpointStride4K`).
pub const CHECKPOINT_STRIDE_4K: usize = 4096;

/// Maximum DEFLATE back-reference length (`258`).
pub const DEFLATE_MAX_LEN: usize = 258;

/// Proven DEFLATE 4 KiB checkpoint gap bound (`4096 + 258 = 4354`).
pub const CHECKPOINT_4K_GAP_BOUND: usize = CHECKPOINT_STRIDE_4K + DEFLATE_MAX_LEN;

/// Exact byte literal of `Upigz.MultiMemberPlan.embeddedFakeHeaderMember` (48 bytes):
/// a valid RFC 1952 member whose stored-block payload is literally `VECTOR_MEMBER_1`
/// beginning at byte offset `15`.
pub const EMBEDDED_FAKE_HEADER_MEMBER: &[u8] = &[
    31, 139, 8, 0, 0, 0, 0, 0, 0, 255, // 10-byte RFC 1952 header
    1, 25, 0, 230, 255, // final stored block header (len = 25)
    31, 139, 8, 0, 0, 0, 0, 0, 0, 255, // embedded VECTOR_MEMBER_1 starts at byte 15
    1, 2, 0, 253, 255, 72, 105, // stored "Hi"
    14, 14, 23, 77, 2, 0, 0, 0, // embedded trailer
    114, 64, 204, 45, 25, 0, 0, 0, // outer trailer (CRC32 = 0x2DCC4072, ISIZE = 25)
];

/// Deterministic xorshift64* PRNG local to `compositional`.
pub struct CompRng(pub u64);

impl CompRng {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn range(&mut self, upper: usize) -> usize {
        (self.next_u64() as usize) % upper
    }

    fn byte(&mut self) -> u8 {
        self.next_u64() as u8
    }

    fn bool(&mut self) -> bool {
        (self.next_u64() & 1) == 1
    }
}

/// Summary report counters for all 5 compositional twins.
#[derive(Default, Debug, Clone)]
pub struct CompositionalReport {
    // 1. BoundaryDiscovery
    pub bd_stored_probe_cases: usize,
    pub bd_dynamic_prefilter_cases: usize,
    pub bd_bounded_retry_cases: usize,
    pub bd_bounded_retry_max_used: usize,
    pub bd_counterexample_cases: usize,
    pub bd_suffix_indep_cases: usize,
    pub bd_cursor_exact_cases: usize,
    // 2. MultiMemberPlan
    pub mm_embedded_lean_cases: usize,
    pub mm_embedded_stored_cases: usize,
    pub mm_embedded_dynamic_cases: usize,
    pub mm_plan_stream_cases: usize,
    pub mm_prefix_inv_cases: usize,
    pub mm_malformed_reject_cases: usize,
    // 3. CheckpointEncoder
    pub cp_stream_cases: usize,
    pub cp_total_checkpoints: usize,
    pub cp_max_gap_seen: usize,
    pub cp_lookup_checks: usize,
    pub cp_short_history_bot_checks: usize,
    pub cp_window_extract_checks: usize,
    // 4. RingReplay
    pub rr_stream_cases: usize,
    pub rr_max_stream_bytes: usize,
    pub rr_w3_rewinds: usize,
    pub rr_w5ht_rewinds: usize,
    pub rr_zero_pad_checks: usize,
    pub rr_invalid_dist_checks: usize,
    // 5. ParallelSchedule
    pub ps_valid_runs: usize,
    pub ps_malformed_runs: usize,
    pub ps_total_steps: usize,
    pub ps_deadlock_counterexample_checks: usize,
    pub ps_split_2t_cases: usize,
    // 6. Gap closure (67K extinction, in-window fake header, non-oracle ScheduledDecode)
    pub gc_extinction_67k_cases: usize,
    pub gc_in_window_fake_hdr_cases: usize,
    pub gc_scheduled_member_cases: usize,
    pub gc_scheduled_malformed_cases: usize,
}

// =========================================================================
// Shared stream helpers
// =========================================================================

struct Rfc1951FullDecoder<'a> {
    data: &'a [u8],
}

impl<'a> BlockDecoder for Rfc1951FullDecoder<'a> {
    fn step(&self, bitpos: usize) -> Option<BlockStep> {
        decode_deflate_block_step(self.data, bitpos)
    }
}

/// Generate a multi-block RFC 1951 stream targeting at least `target_bytes` uncompressed output,
/// mixing stored, fixed Huffman, and dynamic Huffman blocks with overlapping back-references
/// and optionally a large stored block (>= 32 KiB) to stress `pushStoredRing`.
fn build_large_deflate_stream(
    rng: &mut CompRng,
    target_bytes: usize,
    dynamic_heavy: bool,
    include_big_stored: bool,
) -> (Vec<u8>, Vec<(BlockType, Vec<LZ77Symbol>)>, Vec<u8>, Vec<usize>) {
    let mut bw = BitWriter::default();
    let mut blocks: Vec<(BlockType, Vec<LZ77Symbol>)> = Vec::new();
    let mut out: Vec<u8> = Vec::with_capacity(target_bytes + 4096);
    let mut starts: Vec<usize> = Vec::new();
    let mut big_stored_done = !include_big_stored;

    while out.len() < target_bytes {
        let remaining = target_bytes.saturating_sub(out.len());
        let btype = if !big_stored_done && out.len() >= target_bytes / 2 {
            big_stored_done = true;
            BlockType::Stored
        } else if dynamic_heavy {
            match rng.range(10) {
                0 => BlockType::Stored,
                1 | 2 => BlockType::Fixed,
                _ => BlockType::Dynamic,
            }
        } else {
            match rng.range(4) {
                0 => BlockType::Stored,
                1 => BlockType::Fixed,
                _ => BlockType::Dynamic,
            }
        };

        let is_big_stored = include_big_stored
            && big_stored_done
            && btype == BlockType::Stored
            && out.len() >= target_bytes / 2
            && !blocks.iter().any(|(bt, syms)| *bt == BlockType::Stored && syms.len() >= DEFLATE_WINDOW);

        let mut syms: Vec<LZ77Symbol> = Vec::new();
        let block_start = bw.bitpos();
        starts.push(block_start);

        let bfinal = match btype {
            BlockType::Stored => {
                let len = if is_big_stored {
                    DEFLATE_WINDOW + 1234
                } else {
                    let cap = remaining.min(1024).max(16);
                    16 + rng.range(cap)
                };
                let mut raw = Vec::with_capacity(len);
                for i in 0..len {
                    // Mix pseudo-random and patterned bytes
                    let b = if i % 64 < 8 { (i as u8).wrapping_mul(7) } else { rng.byte() };
                    raw.push(b);
                }
                let final_flag = out.len() + raw.len() >= target_bytes;
                write_stored_block(&mut bw, final_flag, &raw);
                for &b in &raw {
                    syms.push(LZ77Symbol::Literal(b));
                }
                out.extend_from_slice(&raw);
                final_flag
            }
            BlockType::Fixed | BlockType::Dynamic => {
                let target_blk = if target_bytes >= 65536 {
                    (8192 + rng.range(16384)).min(remaining + 258)
                } else {
                    (512 + rng.range(2048)).min(remaining + 258)
                };
                let mut produced = 0usize;
                // Ensure the block starts with enough history if buffer is empty
                if out.is_empty() {
                    for _ in 0..64 {
                        let b = rng.byte();
                        out.push(b);
                        syms.push(LZ77Symbol::Literal(b));
                        produced += 1;
                    }
                }
                while produced < target_blk {
                    let avail = out.len().min(DEFLATE_WINDOW);
                    if avail > 0 && rng.range(100) < 82 {
                        let dist = match rng.range(10) {
                            0..=2 => 1 + rng.range(12.min(avail)), // overlapping matches
                            3..=4 => avail, // max distance boundary
                            5 => (257.min(avail)).max(1),
                            6 => (DEFLATE_WINDOW / 2).min(avail).max(1),
                            _ => 1 + rng.range(avail),
                        };
                        let len = match rng.range(6) {
                            0 => 258,
                            1..=2 => 100 + rng.range(159),
                            _ => 3 + rng.range(120),
                        };
                        let sym = LZ77Symbol::Reference { len, dist };
                        let start = out.len() - dist;
                        for i in 0..len {
                            let b = out[start + (i % dist)];
                            out.push(b);
                        }
                        syms.push(sym);
                        produced += len;
                    } else {
                        let b = rng.byte();
                        out.push(b);
                        syms.push(LZ77Symbol::Literal(b));
                        produced += 1;
                    }
                }
                let final_flag = out.len() >= target_bytes;
                if btype == BlockType::Fixed {
                    write_fixed_block(&mut bw, final_flag, &syms);
                } else {
                    write_dynamic_block(&mut bw, final_flag, &syms);
                }
                final_flag
            }
        };
        blocks.push((btype, syms));
        if bfinal {
            break;
        }
    }
    (bw.finish(), blocks, out, starts)
}

fn wrap_gzip(raw_deflate: &[u8], uncompressed: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(10 + raw_deflate.len() + 8);
    out.extend_from_slice(&[0x1f, 0x8b, 0x08, 0x00, 0, 0, 0, 0, 0x00, 0xff]);
    out.extend_from_slice(raw_deflate);
    out.extend_from_slice(&encode_trailer(crc32(uncompressed), uncompressed.len() as u32));
    out
}

fn encode_stored_block_vec(bfinal: bool, data: &[u8]) -> Vec<u8> {
    let mut bw = BitWriter::default();
    write_stored_block(&mut bw, bfinal, data);
    bw.finish()
}

fn bitrev8(b: u8) -> u8 {
    b.reverse_bits()
}

fn write_bits_lsb_raw(buf: &mut Vec<u8>, bit_pos: &mut usize, val: usize, nbits: usize) {
    for i in 0..nbits {
        let bit = ((val >> i) & 1) as u8;
        let byte_idx = *bit_pos / 8;
        let bit_idx = *bit_pos % 8;
        if byte_idx >= buf.len() {
            buf.push(0);
        }
        buf[byte_idx] |= bit << bit_idx;
        *bit_pos += 1;
    }
}

fn write_code_msb_raw(buf: &mut Vec<u8>, bit_pos: &mut usize, code: usize, len: usize) {
    for i in 0..len {
        let bit = (code >> (len - 1 - i)) & 1;
        write_bits_lsb_raw(buf, bit_pos, bit, 1);
    }
}

/// Build a single genuine RFC 1951 dynamic Huffman block whose *compressed bitstream* contains
/// a byte-aligned valid RFC 1952 header + valid first DEFLATE block (fixed empty final block):
/// `[0x1f, 0x8b, 0x08, 0x00, 0, 0, 0, 0, 0, 0x03, 0x03, 0x00]`, padded with dynamic literals
/// to reach `target_compressed_bytes`.
/// Returns `(raw_deflate_bytes, fake_header_byte_offset, decoded_payload)`.
fn build_dynamic_block_with_embedded_fake_header(
    prefix_literals: usize,
    suffix_literals: usize,
) -> (Vec<u8>, usize, Vec<u8>) {
    // 12-byte valid gzip member prefix (valid RFC 1952 header + valid BTYPE=01 BFINAL=1 EOB block).
    // All bytes have bitrev8(b) <= 248 < 255, so each maps bijectively to an 8-bit canonical code!
    const FAKE_HDR: [u8; 12] = [
        0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03, 0x03, 0x00,
    ];
    for &b in &FAKE_HDR {
        assert!(bitrev8(b) < 255, "byte {b:#x} bitrev exceeds 254");
    }

    // LitLen table (HLIT = 257): symbols 0..255 have len 8 (codes 0..255), symbols 255 & 256 have len 9 (codes 510, 511).
    // Kraft sum = 255/256 + 2/512 = 1.
    // Dist table (HDIST = 1): symbol 0 has len 1 (valid single-symbol dist table in RFC 1951).
    // Precode table: lengths {1, 8, 9, 16} assigned len 2 -> Kraft sum = 4/4 = 1.
    let mut pre_lens = [0usize; 19];
    pre_lens[1] = 2;
    pre_lens[8] = 2;
    pre_lens[9] = 2;
    pre_lens[16] = 2;
    // Canonical codes for precode (all len 2, ordered by symbol index):
    // sym 1 -> 0b00, sym 8 -> 0b01, sym 9 -> 0b10, sym 16 -> 0b11
    let pre_code = |s: usize| -> (usize, usize) {
        match s {
            1 => (0, 2),
            8 => (1, 2),
            9 => (2, 2),
            16 => (3, 2),
            _ => unreachable!(),
        }
    };

    let mut buf = Vec::new();
    let mut bp = 0usize;
    // BFINAL = 1, BTYPE = 2 (dynamic)
    write_bits_lsb_raw(&mut buf, &mut bp, 1, 1);
    write_bits_lsb_raw(&mut buf, &mut bp, 2, 2);
    // HLIT = 257 (raw 0), HDIST = 1 (raw 0), HCLEN = 19 (raw 15)
    write_bits_lsb_raw(&mut buf, &mut bp, 0, 5);
    write_bits_lsb_raw(&mut buf, &mut bp, 0, 5);
    write_bits_lsb_raw(&mut buf, &mut bp, 15, 4);
    for &idx in &CL_ORDER {
        write_bits_lsb_raw(&mut buf, &mut bp, pre_lens[idx], 3);
    }
    // Emit 255 × '8' using 1 literal '8' + RLE '16' repeats (to hit byte alignment, adjust with raw '8's!)
    let (c8, l8) = pre_code(8);
    let (c9, l9) = pre_code(9);
    let (c1, l1) = pre_code(1);
    let (c16, l16) = pre_code(16);

    // Build base emission for 255 × 8:
    // Start with one '8', then remaining 254 as 42 × rep(6) + 2 raw '8's = 45 symbols = 90 + 84 = 174 bits.
    // We can shift bp by +2 bits per replacement of rep(6) (4 bits) with 3×rep? Better:
    // Replacing one rep(6) (4 bits) with 6 raw '8's (12 bits) adds +8 bits (0 mod 8).
    // Replacing one rep(6) (4 bits) with rep(3) + 3 raw '8's (4+6 = 10 bits) adds +6 bits (-2 mod 8)!
    // Adding 0, 1, 2, or 3 such splits shifts bp mod 8 by 0, 6, 4, 2!
    // What about odd bp? Check bp after HCLEN header:
    // 1 + 2 + 5 + 5 + 4 + 19*3 = 74 bits (even!).
    // Adding 2 (c8) + 42*4 + 2*2 + 2*2 (two 9s) + 2 (one 1) = 180 bits -> 74 + 180 = 254 bits (6 mod 8)!
    // So 1 split adds +6 bits -> 260 (4 mod 8), 2 splits -> 266 (2 mod 8), 3 splits -> 272 (0 mod 8)!
    write_code_msb_raw(&mut buf, &mut bp, c8, l8);
    let mut rem_8 = 254usize;
    let mut splits_left = 3usize;
    while rem_8 >= 6 {
        if splits_left > 0 {
            write_code_msb_raw(&mut buf, &mut bp, c16, l16);
            write_bits_lsb_raw(&mut buf, &mut bp, 0, 2); // repeat 3
            for _ in 0..3 {
                write_code_msb_raw(&mut buf, &mut bp, c8, l8);
            }
            splits_left -= 1;
        } else {
            write_code_msb_raw(&mut buf, &mut bp, c16, l16);
            write_bits_lsb_raw(&mut buf, &mut bp, 3, 2); // repeat 6
        }
        rem_8 -= 6;
    }
    for _ in 0..rem_8 {
        write_code_msb_raw(&mut buf, &mut bp, c8, l8);
    }
    // Two '9's (symbols 255, 256)
    write_code_msb_raw(&mut buf, &mut bp, c9, l9);
    write_code_msb_raw(&mut buf, &mut bp, c9, l9);
    // One '1' (dist symbol 0)
    write_code_msb_raw(&mut buf, &mut bp, c1, l1);
    assert_eq!(bp % 8, 0, "dynamic body must start byte-aligned (bp={bp})");

    let mut payload = Vec::with_capacity(prefix_literals + FAKE_HDR.len() + suffix_literals);
    // Prefix literals (each 8 bits, keeping byte alignment)
    for i in 0..prefix_literals {
        let sym = (i * 37 + 13) % 255;
        write_code_msb_raw(&mut buf, &mut bp, sym, 8);
        payload.push(sym as u8);
    }
    let fake_offset = bp / 8;
    assert_eq!(bp % 8, 0);
    // Emit the 12 fake header bytes verbatim into the compressed dynamic payload
    for &b in &FAKE_HDR {
        let sym = bitrev8(b) as usize;
        assert!(sym < 255);
        write_code_msb_raw(&mut buf, &mut bp, sym, 8);
        payload.push(sym as u8);
    }
    // Suffix literals
    for i in 0..suffix_literals {
        let sym = (i * 53 + 7) % 255;
        write_code_msb_raw(&mut buf, &mut bp, sym, 8);
        payload.push(sym as u8);
    }
    // EOB symbol 256 -> canonical code 511 (9 ones)
    write_code_msb_raw(&mut buf, &mut bp, 511, 9);

    (buf, fake_offset, payload)
}

// =========================================================================
// 1. Upigz.BoundaryDiscovery twin
// =========================================================================

/// Mirror of `Upigz.BoundaryDiscovery.prefilterDynamicBits`.
pub fn prefilter_dynamic_bits(bs: &[u8], bit_pos: usize) -> bool {
    match (read_bit(bs, bit_pos), read_bits_lsb(bs, bit_pos + 1, 2)) {
        (Some(false), Some((2, p3))) => {
            let Some((hlit_raw, p1)) = read_bits_lsb(bs, p3, 5) else {
                return false;
            };
            let Some((hdist_raw, p2)) = read_bits_lsb(bs, p1, 5) else {
                return false;
            };
            let Some((hclen_raw, p4)) = read_bits_lsb(bs, p2, 4) else {
                return false;
            };
            if hlit_raw <= 29 && hdist_raw <= 29 {
                let Some((_, pre_lens)) = read_precode_lens(bs, p4, hclen_raw + 4) else {
                    return false;
                };
                kraft_check(&pre_lens, 7) == Some(0)
            } else {
                false
            }
        }
        _ => false,
    }
}

/// Mirror of `Upigz.BoundaryDiscovery.probeStoredBlock`.
pub fn probe_stored_block(bs: &[u8], bit_pos: usize) -> bool {
    match (read_bit(bs, bit_pos), read_bits_lsb(bs, bit_pos + 1, 2)) {
        (Some(false), Some((0, p3))) => {
            let bp = p3.div_ceil(8);
            match (read_u16_le(bs, bp), read_u16_le(bs, bp + 2)) {
                (Some(len), Some(nlen)) => len + nlen == 65535 && bp + 4 + len <= bs.len(),
                _ => false,
            }
        }
        _ => false,
    }
}

fn run_with_bounded_retry_aux<D: BlockDecoder>(
    d: &D,
    max_retries: usize,
    used: usize,
    cur: usize,
    stop: usize,
    cands: &[usize],
) -> Option<(usize, bool, Vec<LZ77Symbol>, usize)> {
    let Some((&s, rest)) = cands.split_first() else {
        let (end_pos, fin, syms) = decode_until_stop(d, cur, stop)?;
        return Some((end_pos, fin, syms, used));
    };
    if used >= max_retries {
        let (end_pos, fin, syms) = decode_until_stop(d, cur, stop)?;
        return Some((end_pos, fin, syms, used));
    }
    if s <= cur || s >= stop {
        return run_with_bounded_retry_aux(d, max_retries, used, cur, stop, rest);
    }
    let (end_pos, fin, syms) = decode_until_stop(d, cur, s)?;
    if fin {
        return Some((end_pos, true, syms, used));
    }
    let used_next = if end_pos == s { used } else { used + 1 };
    let (end_final, fin_final, mut rest_syms, final_used) =
        run_with_bounded_retry_aux(d, max_retries, used_next, end_pos, stop, rest)?;
    let mut merged = syms;
    merged.append(&mut rest_syms);
    Some((end_final, fin_final, merged, final_used))
}

/// Mirror of `Upigz.BoundaryDiscovery.runWithBoundedRetry`.
pub fn run_with_bounded_retry<D: BlockDecoder>(
    d: &D,
    max_retries: usize,
    p: usize,
    stop: usize,
    cands: &[usize],
) -> Option<(usize, bool, Vec<LZ77Symbol>, usize)> {
    run_with_bounded_retry_aux(d, max_retries, 0, p, stop, cands)
}

fn run_with_bounded_retry_partitions_aux<D: BlockDecoder>(
    d: &D,
    max_retries: usize,
    used: usize,
    cur: usize,
    stop: usize,
    cands: &[usize],
) -> Option<(usize, bool, Vec<Vec<LZ77Symbol>>, usize)> {
    let Some((&s, rest)) = cands.split_first() else {
        let (end_pos, fin, syms) = decode_until_stop(d, cur, stop)?;
        return Some((end_pos, fin, vec![syms], used));
    };
    if used >= max_retries {
        let (end_pos, fin, syms) = decode_until_stop(d, cur, stop)?;
        return Some((end_pos, fin, vec![syms], used));
    }
    if s <= cur || s >= stop {
        return run_with_bounded_retry_partitions_aux(d, max_retries, used, cur, stop, rest);
    }
    let (end_pos, fin, syms) = decode_until_stop(d, cur, s)?;
    if fin {
        return Some((end_pos, true, vec![syms], used));
    }
    let used_next = if end_pos == s { used } else { used + 1 };
    let (end_final, fin_final, mut chunks, final_used) =
        run_with_bounded_retry_partitions_aux(d, max_retries, used_next, end_pos, stop, rest)?;
    let mut out = Vec::with_capacity(1 + chunks.len());
    out.push(syms);
    out.append(&mut chunks);
    Some((end_final, fin_final, out, final_used))
}

/// Mirror of `Upigz.BoundaryDiscovery.runWithBoundedRetryPartitions`.
pub fn run_with_bounded_retry_partitions<D: BlockDecoder>(
    d: &D,
    max_retries: usize,
    p: usize,
    stop: usize,
    cands: &[usize],
) -> Option<(usize, bool, Vec<Vec<LZ77Symbol>>, usize)> {
    run_with_bounded_retry_partitions_aux(d, max_retries, 0, p, stop, cands)
}

/// Mirror of `Upigz.BoundaryDiscovery.strideTwoDecoder`.
struct StrideTwoDecoder {
    stop_at: usize,
}

impl BlockDecoder for StrideTwoDecoder {
    fn step(&self, p: usize) -> Option<BlockStep> {
        if p < self.stop_at {
            Some(BlockStep {
                next_bitpos: p + 2,
                bfinal: p + 2 >= self.stop_at,
                btype: BlockType::Stored,
                syms: vec![LZ77Symbol::Literal(p as u8)],
            })
        } else {
            None
        }
    }
}

fn bit_eq_from(bs1: &[u8], bs2: &[u8], lo: usize, hi: usize) -> bool {
    (lo..hi).all(|q| read_bit(bs1, q) == read_bit(bs2, q))
}

pub fn verify_boundary_discovery(rng: &mut CompRng, rep: &mut CompositionalReport) {
    // 1. Explicit Lean counterexample 1: prefilter_not_complete_counterexample
    let stored_hi = encode_stored_block_vec(true, b"Hi");
    assert!(!prefilter_dynamic_bits(&stored_hi, 0));
    assert!(decode_deflate_block_step(&stored_hi, 0).is_some());
    rep.bd_counterexample_cases += 1;

    // 2. Explicit Lean counterexample 2: prefilter_false_positive_counterexample
    let mut stored_with_fake_dyn = encode_stored_block_vec(false, &[4, 0, 36, 9]);
    stored_with_fake_dyn.extend_from_slice(&encode_stored_block_vec(true, &[]));
    assert!(prefilter_dynamic_bits(&stored_with_fake_dyn, 40));
    let dec_fake = Rfc1951FullDecoder {
        data: &stored_with_fake_dyn,
    };
    let bounds_fake = all_true_boundaries(&dec_fake, 0);
    assert_eq!(bounds_fake, vec![0, 72]);
    assert!(!bounds_fake.contains(&40));
    rep.bd_counterexample_cases += 1;

    // 3. Explicit Lean counterexample 3: retry_cap_exhaustion_counterexample
    for &max_retries in &[0usize, 1, 4, 8] {
        let stop_at = 2 * max_retries + 4;
        let d = StrideTwoDecoder { stop_at };
        let cands: Vec<usize> = (0..=max_retries).map(|i| 2 * i + 1).collect();
        assert_eq!(cands.len(), max_retries + 1);
        let (ep, fin, syms, used) = run_with_bounded_retry(&d, max_retries, 0, stop_at, &cands)
            .expect("retry cap exhaustion must fall back cleanly");
        assert_eq!(used, max_retries);
        assert!(fin);
        let (ep_seq, fin_seq, syms_seq) = decode_until_stop(&d, 0, stop_at).unwrap();
        assert_eq!((ep, fin, syms), (ep_seq, fin_seq, syms_seq));
        rep.bd_counterexample_cases += 1;
    }

    // 4. Soundness of probes, bounded retry with max_fp_retries = 4 and poisoned lists of len 0,1,4,5,20,
    //    exact cursor checks, and bit-level suffix independence on larger multi-block dynamic streams.
    for trial in 0..8usize {
        let target = if trial < 4 { 16 * 1024 } else { 64 * 1024 };
        let (stream, _blocks, expected_out, starts) =
            build_large_deflate_stream(rng, target, true, false);
        let dec = Rfc1951FullDecoder { data: &stream };
        let true_bounds = all_true_boundaries(&dec, 0);
        assert_eq!(true_bounds, starts);

        for &s in &true_bounds {
            let st = decode_deflate_block_step(&stream, s).unwrap();
            if !st.bfinal {
                match st.btype {
                    BlockType::Stored => {
                        assert!(probe_stored_block(&stream, s));
                        rep.bd_stored_probe_cases += 1;
                    }
                    BlockType::Dynamic => {
                        assert!(prefilter_dynamic_bits(&stream, s));
                        rep.bd_dynamic_prefilter_cases += 1;
                    }
                    BlockType::Fixed => {}
                }
            }
            // Suffix independence on genuine dynamic block starts (mutate every bit outside [s, end))
            if st.btype == BlockType::Dynamic {
                let mut mutated = stream.clone();
                let first_full_byte = s / 8;
                for byte in &mut mutated[..first_full_byte] {
                    *byte ^= 0xA5;
                }
                if s % 8 != 0 {
                    let mask = (1u8 << (s % 8)) - 1;
                    mutated[first_full_byte] ^= mask;
                }
                let end_byte = st.next_bitpos.div_ceil(8);
                if st.next_bitpos % 8 != 0 {
                    let idx = st.next_bitpos / 8;
                    let mask = !((1u8 << (st.next_bitpos % 8)) - 1);
                    mutated[idx] ^= mask;
                }
                for byte in &mut mutated[end_byte..] {
                    *byte ^= 0x5A;
                }
                assert!(bit_eq_from(&stream, &mutated, s, st.next_bitpos));
                let st_mut = decode_deflate_block_step(&mutated, s).unwrap();
                assert_eq!(st_mut, st);

                // Multi-block suffix independence via decode_until_stop
                let stop = stream.len() * 8;
                let mut mutated_tail = stream.clone();
                for byte in &mut mutated_tail[..first_full_byte] {
                    *byte ^= 0xFF;
                }
                if s % 8 != 0 {
                    mutated_tail[first_full_byte] ^= (1u8 << (s % 8)) - 1;
                }
                let r1 = decode_until_stop(&dec, s, stop).unwrap();
                let dec_mut = Rfc1951FullDecoder {
                    data: &mutated_tail,
                };
                let r2 = decode_until_stop(&dec_mut, s, stop).unwrap();
                assert_eq!(r1, r2);
                rep.bd_suffix_indep_cases += 1;
            }
        }

        // Exact next-bit cursor check on a genuine interior boundary
        if true_bounds.len() >= 3 {
            let s = true_bounds[1];
            let s2 = *true_bounds.last().unwrap();
            let (end1, fin1, syms1) = decode_until_stop(&dec, 0, s).unwrap();
            assert!(!fin1);
            assert_eq!(end1, s);
            let (end2, fin2, syms2) = decode_until_stop(&dec, s, s2).unwrap();
            let (end_dir, fin_dir, mut syms_dir) = decode_until_stop(&dec, 0, s2).unwrap();
            let mut merged = syms1;
            merged.extend_from_slice(&syms2);
            assert_eq!((end2, fin2, merged), (end_dir, fin_dir, std::mem::take(&mut syms_dir)));
            rep.bd_cursor_exact_cases += 1;
        }

        let stop = stream.len() * 8 + 64;
        let (seq_end, seq_fin, seq_syms) = decode_until_stop(&dec, 0, stop).unwrap();
        assert!(seq_fin);
        assert_eq!(resolve_lz77(&seq_syms, &[]).unwrap(), expected_out);

        // Poisoned candidate lists of exact lengths 0, 1, 4, 5, 20 with max_fp_retries = 4
        let max_fp_retries = 4usize;
        for &clen in &[0usize, 1, 4, 5, 20] {
            let mut cands = Vec::with_capacity(clen);
            for i in 0..clen {
                let c = match i % 5 {
                    0 => 1 + rng.range((stream.len() * 8).saturating_sub(2).max(1)), // interior FP
                    1 => true_bounds[rng.range(true_bounds.len())], // genuine or start
                    2 => 0,                                         // <= cur
                    3 => stop + i,                                  // >= stop
                    _ => 3 + rng.range((stream.len() * 8).saturating_sub(4).max(1)),
                };
                cands.push(c);
            }
            let (end_r, fin_r, syms_r, used) =
                run_with_bounded_retry(&dec, max_fp_retries, 0, stop, &cands).unwrap();
            assert!(used <= max_fp_retries);
            if used > rep.bd_bounded_retry_max_used {
                rep.bd_bounded_retry_max_used = used;
            }
            assert_eq!((end_r, fin_r, &syms_r), (seq_end, seq_fin, &seq_syms));

            let (end_p, fin_p, chunks_p, used_p) =
                run_with_bounded_retry_partitions(&dec, max_fp_retries, 0, stop, &cands).unwrap();
            let flat_p: Vec<LZ77Symbol> = chunks_p.into_iter().flatten().collect();
            assert_eq!((end_p, fin_p, flat_p, used_p), (end_r, fin_r, syms_r, used));
            rep.bd_bounded_retry_cases += 1;
        }

        // Malformed parity: truncated stream must return None in both run_with_bounded_retry and decode_until_stop
        let cut = (stream.len() / 2).max(1);
        let trunc_dec = Rfc1951FullDecoder {
            data: &stream[..cut],
        };
        let trunc_stop = cut * 8 + 64;
        let poisoned = vec![7, 15, 23, 31, 39, 47, 55];
        let r_none = run_with_bounded_retry(&trunc_dec, 4, 0, trunc_stop, &poisoned).is_none();
        let d_none = decode_until_stop(&trunc_dec, 0, trunc_stop).is_none();
        assert_eq!(r_none, d_none);
    }
}

// =========================================================================
// 2. Upigz.MultiMemberPlan twin
// =========================================================================

/// Mirror of `Upigz.MultiMemberPlan.MemberChunkPlan`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberChunkPlan {
    pub body_byte: usize,
    pub starts: Vec<usize>,
    pub provisional_body_end: usize,
    pub bounded_by_candidate: bool,
    pub next_header_candidate: Option<usize>,
}

/// Mirror of `Upigz.MultiMemberPlan.probeHeaderCandidate`.
pub fn probe_header_candidate(bs: &[u8], at_byte: usize) -> Option<usize> {
    let tail = bs.get(at_byte..)?;
    let hdr_end = parse_gzip_header(tail)?;
    if decode_deflate_block_step(tail, hdr_end * 8).is_some() {
        Some(at_byte + hdr_end)
    } else {
        None
    }
}

/// Mirror of `Upigz.MultiMemberPlan.findNextHeaderCandidate`.
pub fn find_next_header_candidate(bs: &[u8], from_byte: usize, end_byte: usize) -> Option<usize> {
    if from_byte >= end_byte {
        return None;
    }
    (from_byte..end_byte).find(|&cur| probe_header_candidate(bs, cur).is_some())
}

/// Mirror of `Upigz.MultiMemberPlan.buildChunkStarts`.
pub fn build_chunk_starts(start_byte: usize, end_byte: usize, chunk_bytes: usize) -> Vec<usize> {
    let step_bytes = chunk_bytes.max(1);
    let start_bit = start_byte * 8;
    let end_bit = end_byte * 8;
    let step_bit = step_bytes * 8;
    let mut cur = start_bit + step_bit;
    let mut out = Vec::new();
    while cur < end_bit {
        out.push(cur);
        cur += step_bit;
    }
    out
}

/// Mirror of `Upigz.MultiMemberPlan.buildMemberChunkPlan`.
pub fn build_member_chunk_plan(
    bs: &[u8],
    body_byte: usize,
    skip_cand_upto: usize,
    chunk_bytes: usize,
) -> MemberChunkPlan {
    let body_end = bs.len().saturating_sub(8);
    let scan_start = (body_byte + 8).max(skip_cand_upto);
    let cand = find_next_header_candidate(bs, scan_start, body_end);
    let provisional_body_end = match cand {
        Some(k) => k.min(body_end),
        None => body_end,
    };
    MemberChunkPlan {
        body_byte,
        starts: build_chunk_starts(body_byte, provisional_body_end, chunk_bytes),
        provisional_body_end,
        bounded_by_candidate: cand.is_some(),
        next_header_candidate: cand,
    }
}

/// Mirror of `Upigz.MultiMemberPlan.runChunkedPartitions`.
pub fn run_chunked_partitions<D: BlockDecoder>(
    d: &D,
    mut p: usize,
    cs: &[usize],
) -> Option<(usize, bool, Vec<Vec<LZ77Symbol>>)> {
    let mut chunks = Vec::new();
    for &s in cs {
        let (end_pos, fin, syms) = decode_until_stop(d, p, s)?;
        chunks.push(syms);
        p = end_pos;
        if fin {
            return Some((p, true, chunks));
        }
    }
    Some((p, false, chunks))
}

/// Mirror of `Upigz.MultiMemberPlan.reconcileChunkPlan`.
pub fn reconcile_chunk_plan(
    bs: &[u8],
    body_byte: usize,
    chunk_bytes: usize,
    plan: &MemberChunkPlan,
) -> Option<(usize, Vec<Vec<LZ77Symbol>>)> {
    let dec = Rfc1951FullDecoder { data: bs };
    let mut cur_bit = body_byte * 8;
    let mut cur_plan = plan.clone();
    let mut all_chunks = Vec::new();
    let mut fuel = bs.len() + 3;

    loop {
        if fuel == 0 {
            return None;
        }
        fuel -= 1;
        let (end_bit, fin, mut chunks) = run_chunked_partitions(&dec, cur_bit, &cur_plan.starts)?;
        all_chunks.append(&mut chunks);
        if fin {
            return Some((end_bit, all_chunks));
        }
        if cur_plan.bounded_by_candidate {
            let resume_byte = end_bit / 8;
            let next_skip = (cur_plan.next_header_candidate.unwrap_or(resume_byte) + 1)
                .max(resume_byte + 1);
            cur_plan = build_member_chunk_plan(bs, resume_byte, next_skip, chunk_bytes);
            cur_bit = end_bit;
        } else {
            let (final_bit, tail_syms) = decode_deflate_stream(bs, end_bit)?;
            all_chunks.push(tail_syms);
            return Some((final_bit, all_chunks));
        }
    }
}

/// Mirror of `Upigz.MultiMemberPlan.decodePlannedMember`.
pub fn decode_planned_member(bs: &[u8], chunk_bytes: usize) -> Option<(Vec<u8>, &[u8])> {
    let hdr_end = parse_gzip_header(bs)?;
    let plan = build_member_chunk_plan(bs, hdr_end, 0, chunk_bytes);
    let (end_bit, chunks) = reconcile_chunk_plan(bs, hdr_end, chunk_bytes, &plan)?;
    let trailer_pos = end_bit.div_ceil(8);
    if trailer_pos + 8 > bs.len() {
        return None;
    }
    let (want_crc, want_isize) = parse_trailer(&bs[trailer_pos..trailer_pos + 8])?;
    let flat: Vec<LZ77Symbol> = chunks.into_iter().flatten().collect();
    let payload = resolve_lz77(&flat, &[])?;
    if crc32(&payload) != want_crc || (payload.len() as u32) != want_isize {
        return None;
    }
    Some((payload, &bs[trailer_pos + 8..]))
}

/// Mirror of `Upigz.MultiMemberPlan.decodePlannedStreamFold`.
pub fn decode_planned_stream_fold(
    mut bs: &[u8],
    chunk_bytes: usize,
) -> Option<(Vec<u8>, u32, u32)> {
    let mut out = Vec::new();
    let mut folded_crc = crc32(&[]);
    let mut folded_isize = 0u32;
    while !bs.is_empty() {
        let (payload, rest) = decode_planned_member(bs, chunk_bytes)?;
        assert!(rest.len() < bs.len(), "Member progress violated");
        let p_crc = crc32(&payload);
        let p_len = payload.len();
        folded_crc = crc_combine_fast(folded_crc, p_crc, p_len as u64);
        folded_isize = folded_isize.wrapping_add(p_len as u32);
        out.extend_from_slice(&payload);
        bs = rest;
    }
    Some((out, folded_crc, folded_isize))
}

/// Mirror of `Upigz.MultiMemberPlan.decodePlannedStream`.
pub fn decode_planned_stream(bs: &[u8], chunk_bytes: usize) -> Option<Vec<u8>> {
    decode_planned_stream_fold(bs, chunk_bytes).map(|(out, _, _)| out)
}

pub fn verify_multi_member_plan(rng: &mut CompRng, rep: &mut CompositionalReport) {
    // 1. Exact Lean vector: embeddedFakeHeaderMember (48 bytes)
    let mut expected_embedded = vec![31, 139, 8, 0, 0, 0, 0, 0, 0, 255];
    expected_embedded.extend_from_slice(&encode_stored_block_vec(true, VECTOR_MEMBER_1));
    expected_embedded.extend_from_slice(&encode_trailer(
        crc32(VECTOR_MEMBER_1),
        VECTOR_MEMBER_1.len() as u32,
    ));
    assert_eq!(EMBEDDED_FAKE_HEADER_MEMBER.len(), 48);
    assert_eq!(EMBEDDED_FAKE_HEADER_MEMBER, expected_embedded.as_slice());

    assert_eq!(decode_gzip_member_one(EMBEDDED_FAKE_HEADER_MEMBER), Some((VECTOR_MEMBER_1.to_vec(), &[][..])));
    assert!(probe_header_candidate(EMBEDDED_FAKE_HEADER_MEMBER, 15).is_some());

    // Prefix invariance on probe_header_candidate
    let mut extended = EMBEDDED_FAKE_HEADER_MEMBER.to_vec();
    extended.extend_from_slice(VECTOR_MEMBER_2);
    assert_eq!(
        probe_header_candidate(EMBEDDED_FAKE_HEADER_MEMBER, 15),
        probe_header_candidate(&extended, 15)
    );
    rep.mm_prefix_inv_cases += 1;

    let mut two_members = EMBEDDED_FAKE_HEADER_MEMBER.to_vec();
    two_members.extend_from_slice(VECTOR_MEMBER_1);
    let mut want_two = VECTOR_MEMBER_1.to_vec();
    want_two.extend_from_slice(VECTOR_PAYLOAD_1);
    let (got_two, crc_two, isz_two) = decode_planned_stream_fold(&two_members, 16).unwrap();
    assert_eq!(got_two, want_two);
    assert_eq!(crc_two, crc32(&want_two));
    assert_eq!(isz_two, want_two.len() as u32);
    assert_eq!(decode_planned_stream(&two_members, 16), decode_all_members(&two_members));
    rep.mm_embedded_lean_cases += 1;

    // 2. Embedded fake valid gzip headers inside STORED payloads (up to 64 KiB)
    for &(prefix_len, suffix_len, chunk_bytes) in &[
        (0usize, 0usize, 16usize),
        (512, 512, 256),
        (16 * 1024, 16 * 1024, 4096),
        (32 * 1024, 30 * 1024, 8192), // ~62 KiB single stored payload
    ] {
        let mut payload = Vec::with_capacity(prefix_len + VECTOR_MEMBER_3.len() + suffix_len);
        for _ in 0..prefix_len {
            payload.push(rng.byte());
        }
        let fake_offset = 10 + 5 + payload.len();
        payload.extend_from_slice(VECTOR_MEMBER_3); // embedded valid FHCRC dynamic member!
        for _ in 0..suffix_len {
            payload.push(rng.byte());
        }
        let raw = encode_stored_block_vec(true, &payload);
        let member = wrap_gzip(&raw, &payload);
        assert!(probe_header_candidate(&member, fake_offset).is_some());
        assert_eq!(
            find_next_header_candidate(&member, 10, member.len() - 8),
            Some(fake_offset)
        );
        if fake_offset >= 18 {
            assert_eq!(
                find_next_header_candidate(&member, 18, member.len() - 8),
                Some(fake_offset)
            );
        } else {
            assert_eq!(
                find_next_header_candidate(&member, 18, member.len() - 8),
                None
            );
        }

        let mut concat = member.clone();
        concat.extend_from_slice(VECTOR_MEMBER_2);
        let mut want = payload.clone();
        want.extend_from_slice(VECTOR_PAYLOAD_2);

        let (got, crc, isz) = decode_planned_stream_fold(&concat, chunk_bytes).unwrap();
        assert_eq!(got, want);
        assert_eq!(crc, crc32(&want));
        assert_eq!(isz, want.len() as u32);
        assert_eq!(decode_planned_stream(&concat, chunk_bytes), decode_all_members(&concat));
        rep.mm_embedded_stored_cases += 1;
    }

    // 3. Embedded fake valid gzip headers strictly inside PURE DYNAMIC Huffman blocks (up to 64 KiB)
    for &(prefix_lits, suffix_lits, chunk_bytes) in &[
        (0usize, 0usize, 16usize),
        (64, 64, 32),
        (1024, 1024, 512),
        (16 * 1024, 16 * 1024, 4096),
        (32 * 1024, 31 * 1024, 8192), // ~63 KiB pure dynamic block with embedded fake header!
    ] {
        let (raw_dyn, raw_fake_off, payload) =
            build_dynamic_block_with_embedded_fake_header(prefix_lits, suffix_lits);
        let member = wrap_gzip(&raw_dyn, &payload);
        let abs_fake_off = 10 + raw_fake_off;
        assert!(
            probe_header_candidate(&member, abs_fake_off).is_some(),
            "embedded fake header inside pure dynamic block must trigger probe_header_candidate at {abs_fake_off}"
        );
        // Verify prefix invariance on the dynamic embedded header too
        let mut concat = member.clone();
        concat.extend_from_slice(VECTOR_MEMBER_3);
        assert_eq!(
            probe_header_candidate(&member, abs_fake_off),
            probe_header_candidate(&concat, abs_fake_off)
        );
        rep.mm_prefix_inv_cases += 1;

        let mut want = payload.clone();
        want.extend_from_slice(VECTOR_PAYLOAD_3);
        let (got, crc, isz) = decode_planned_stream_fold(&concat, chunk_bytes).unwrap();
        assert_eq!(got, want);
        assert_eq!(crc, crc32(&want));
        assert_eq!(isz, want.len() as u32);
        assert_eq!(decode_planned_stream(&concat, chunk_bytes), decode_all_members(&concat));
        rep.mm_embedded_dynamic_cases += 1;
    }

    // 4. Multi-member concatenation of mixed dynamic/stored/fixed members + Lean vectors
    for chunk_bytes in [1usize, 16, 256, 4096] {
        let mut concat = Vec::new();
        let mut want = Vec::new();
        concat.extend_from_slice(EMBEDDED_FAKE_HEADER_MEMBER);
        want.extend_from_slice(VECTOR_MEMBER_1);
        concat.extend_from_slice(VECTOR_MEMBER_1);
        want.extend_from_slice(VECTOR_PAYLOAD_1);
        concat.extend_from_slice(VECTOR_MEMBER_2);
        want.extend_from_slice(VECTOR_PAYLOAD_2);
        concat.extend_from_slice(VECTOR_MEMBER_3);
        want.extend_from_slice(VECTOR_PAYLOAD_3);

        let (raw_mix, _, plain_mix, _) = build_large_deflate_stream(rng, 16 * 1024, true, false);
        concat.extend_from_slice(&wrap_gzip(&raw_mix, &plain_mix));
        want.extend_from_slice(&plain_mix);

        let (got, crc, isz) = decode_planned_stream_fold(&concat, chunk_bytes).unwrap();
        assert_eq!(got, want);
        assert_eq!(crc, crc32(&want));
        assert_eq!(isz, want.len() as u32);
        assert_eq!(decode_planned_stream(&concat, chunk_bytes), decode_all_members(&concat));
        rep.mm_plan_stream_cases += 1;
    }

    // 5. Malformed stream rejection parity
    for &cut in &[1usize, 10, 15, 30, two_members.len() - 1] {
        assert!(decode_planned_stream(&two_members[..cut], 16).is_none());
        assert!(decode_all_members(&two_members[..cut]).is_none());
        rep.mm_malformed_reject_cases += 1;
    }
    let mut bad_crc = two_members.clone();
    let last = bad_crc.len() - 1;
    bad_crc[last] ^= 0x01;
    assert!(decode_planned_stream(&bad_crc, 16).is_none());
    assert!(decode_all_members(&bad_crc).is_none());
    rep.mm_malformed_reject_cases += 1;
}

// =========================================================================
// 3. Upigz.CheckpointEncoder twin
// =========================================================================

/// Mirror of `Upigz.CheckpointEncoder.CheckpointTable`.
#[derive(Clone, Debug)]
pub struct CheckpointTable {
    pub init_len: usize,
    pub cmds: Vec<OffsetCmd>,
    pub checkpoints: Vec<Checkpoint>,
}

fn offset_cmd_eq(a: &OffsetCmd, b: &OffsetCmd) -> bool {
    a.out_start == b.out_start
        && match (&a.kind, &b.kind) {
            (OffsetCmdKind::Lits(xs), OffsetCmdKind::Lits(ys)) => xs == ys,
            (
                OffsetCmdKind::Match { len: l1, dist: d1 },
                OffsetCmdKind::Match { len: l2, dist: d2 },
            ) => l1 == l2 && d1 == d2,
            _ => false,
        }
}

fn offset_cmds_eq(a: &[OffsetCmd], b: &[OffsetCmd]) -> bool {
    a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| offset_cmd_eq(x, y))
}

fn checkpoint_eq(a: &Checkpoint, b: &Checkpoint) -> bool {
    a.cmd_idx == b.cmd_idx && a.out_pos == b.out_pos
}

fn checkpoint_table_eq(a: &CheckpointTable, b: &CheckpointTable) -> bool {
    a.init_len == b.init_len
        && offset_cmds_eq(&a.cmds, &b.cmds)
        && a.checkpoints.len() == b.checkpoints.len()
        && a.checkpoints
            .iter()
            .zip(b.checkpoints.iter())
            .all(|(x, y)| checkpoint_eq(x, y))
}

/// Mirror of `Upigz.CheckpointEncoder.encodeCheckpoints`.
pub fn encode_checkpoints(stride: usize, init_len: usize, syms: &[LZ77Symbol]) -> CheckpointTable {
    let mut cmds = Vec::new();
    let mut cps = Vec::new();
    let mut cmd_idx = 0usize;
    let mut out_pos = init_len;
    let mut next_target = init_len;

    for &sym in syms {
        let (kind, step_len) = match sym {
            LZ77Symbol::EndOfBlock => break,
            LZ77Symbol::Literal(b) => (OffsetCmdKind::Lits(vec![b]), 1),
            LZ77Symbol::Reference { len, dist } => (OffsetCmdKind::Match { len, dist }, len),
        };
        if next_target <= out_pos {
            cps.push(Checkpoint { cmd_idx, out_pos });
            next_target = out_pos + stride;
        }
        cmds.push(OffsetCmd {
            out_start: out_pos,
            kind,
        });
        cmd_idx += 1;
        out_pos += step_len;
    }

    if cps.is_empty() {
        cps.push(Checkpoint {
            cmd_idx: 0,
            out_pos: init_len,
        });
    }

    CheckpointTable {
        init_len,
        cmds,
        checkpoints: cps,
    }
}

/// Mirror of `Upigz.CheckpointEncoder.encodeCheckpoints4K`.
pub fn encode_checkpoints_4k(init_len: usize, syms: &[LZ77Symbol]) -> CheckpointTable {
    encode_checkpoints(CHECKPOINT_STRIDE_4K, init_len, syms)
}

/// Mirror of `Upigz.BackwardPhi.offsetCmdsOfSyms`.
pub fn offset_cmds_of_syms(mut cursor: usize, syms: &[LZ77Symbol]) -> Vec<OffsetCmd> {
    let mut out = Vec::new();
    for &sym in syms {
        match sym {
            LZ77Symbol::EndOfBlock => break,
            LZ77Symbol::Literal(b) => {
                out.push(OffsetCmd {
                    out_start: cursor,
                    kind: OffsetCmdKind::Lits(vec![b]),
                });
                cursor += 1;
            }
            LZ77Symbol::Reference { len, dist } => {
                out.push(OffsetCmd {
                    out_start: cursor,
                    kind: OffsetCmdKind::Match { len, dist },
                });
                cursor += len;
            }
        }
    }
    out
}

fn out_end(cursor: usize, cmds: &[OffsetCmd]) -> usize {
    cmds.iter().fold(cursor, |acc, c| acc + c.out_len())
}

/// Mirror of `Upigz.CheckpointEncoder.traceBackCheckedWithCheckpoints`.
pub fn trace_back_checked_with_checkpoints(
    init: &[WindowSym],
    tbl: &CheckpointTable,
    pos: usize,
) -> Option<WindowSym> {
    if pos < init.len() {
        return Some(init[pos]);
    }
    let cp = select_checkpoint(init.len(), &tbl.checkpoints, pos);
    let j = find_cmd_from(&tbl.cmds, cp.cmd_idx, pos)?;
    trace_back_checked(init, &tbl.cmds[..j + 1], pos)
}

/// Mirror of `Upigz.CheckpointEncoder.extractWindowViaCheckpoints`.
pub fn extract_window_via_checkpoints(
    init: &[WindowSym],
    tbl: &CheckpointTable,
    total_len: usize,
) -> Option<WindowMap> {
    let n = init.len();
    if n > total_len {
        return None;
    }
    let mut slots = Vec::with_capacity(n);
    for j in 0..n {
        let sym = trace_back_checked_with_checkpoints(init, tbl, total_len - n + j)?;
        slots.push(sym);
    }
    Some(WindowMap { slots })
}

fn verify_checkpoint_table_invariants(tbl: &CheckpointTable, stride: usize) -> usize {
    assert!(!tbl.checkpoints.is_empty());
    // All valid checkpoints: cmd_idx <= cmds.len() && out_end(init_len, &cmds[..cmd_idx]) == out_pos
    for cp in &tbl.checkpoints {
        assert!(cp.cmd_idx <= tbl.cmds.len());
        assert_eq!(out_end(tbl.init_len, &tbl.cmds[..cp.cmd_idx]), cp.out_pos);
    }
    // Strictly monotonic in both cmd_idx and out_pos (for stride > 0)
    let mut max_gap = 0usize;
    for w in tbl.checkpoints.windows(2) {
        assert!(w[0].cmd_idx < w[1].cmd_idx);
        assert!(w[0].out_pos <= w[1].out_pos);
        if stride > 0 {
            assert!(w[0].out_pos < w[1].out_pos);
        }
        let gap = w[1].out_pos - w[0].out_pos;
        if gap > max_gap {
            max_gap = gap;
        }
        assert!(gap <= stride + DEFLATE_MAX_LEN - 1);
    }
    let total_end = out_end(tbl.init_len, &tbl.cmds);
    let last_gap = total_end - tbl.checkpoints.last().unwrap().out_pos;
    if last_gap > max_gap {
        max_gap = last_gap;
    }
    assert!(last_gap <= stride + DEFLATE_MAX_LEN - 1);
    assert!(max_gap <= stride + DEFLATE_MAX_LEN);
    max_gap
}

pub fn verify_checkpoint_encoder(rng: &mut CompRng, rep: &mut CompositionalReport) {
    // 1. Larger genuine multi-block dynamic streams (64 KiB – 128 KiB)
    for &target in &[64 * 1024usize, 96 * 1024, 128 * 1024] {
        let (raw, _blocks, expected_out, _starts) =
            build_large_deflate_stream(rng, target, true, false);
        let (_, syms) = decode_deflate_stream(&raw, 0).unwrap();
        assert!(dists_within_lz77(DEFLATE_WINDOW, &syms));

        // Use a realistic 32 KiB init window
        let n = DEFLATE_WINDOW;
        let init = init_window(n);
        let tbl = encode_checkpoints_4k(n, &syms);

        // Exact command equality with offset_cmds_of_syms (and total-length parity with coalesced build_offset_cmds)
        let expected_cmds = offset_cmds_of_syms(n, &syms);
        let (_, expected_total) = build_offset_cmds(n, &syms);
        assert!(offset_cmds_eq(&tbl.cmds, &expected_cmds));
        assert_eq!(out_end(n, &tbl.cmds), expected_total);
        assert_eq!(expected_total, n + expected_out.len());

        let max_gap = verify_checkpoint_table_invariants(&tbl, CHECKPOINT_STRIDE_4K);
        assert!(max_gap <= CHECKPOINT_4K_GAP_BOUND);
        if max_gap > rep.cp_max_gap_seen {
            rep.cp_max_gap_seen = max_gap;
        }
        rep.cp_total_checkpoints += tbl.checkpoints.len();

        // Check resolved symbolic output matches concrete bytes when applied to any 32 KiB history
        let sym_out = resolve_sym(&syms, &init).unwrap();
        assert_eq!(sym_out.len(), expected_total);

        // Sample boundary, checkpoint, near-checkpoint, and random positions
        let mut positions = vec![0usize, 1, n - 1, n, expected_total - 1];
        for cp in &tbl.checkpoints {
            positions.push(cp.out_pos);
            if cp.out_pos + 1 < expected_total {
                positions.push(cp.out_pos + 1);
            }
        }
        for _ in 0..80 {
            positions.push(rng.range(expected_total));
        }
        for pos in positions {
            assert_eq!(
                trace_back_checked_with_checkpoints(&init, &tbl, pos),
                Some(sym_out[pos])
            );
            rep.cp_lookup_checks += 1;
        }
        // Out-of-range positions cleanly return None
        for &oob in &[expected_total, expected_total + 1, expected_total + 4096] {
            assert_eq!(trace_back_checked_with_checkpoints(&init, &tbl, oob), None);
            rep.cp_lookup_checks += 1;
        }

        // Exact window extraction check against extract_window (sample the final 32 KiB window!)
        // Check direct window equality via extract_window_via_checkpoints on a smaller 64-byte window
        // AND sample 256 evenly spaced slots of the full 32 KiB window.
        let want_win = extract_window(n, &sym_out);
        for i in (0..n).step_by(128) {
            assert_eq!(
                trace_back_checked_with_checkpoints(&init, &tbl, expected_total - n + i),
                Some(want_win.slots[i])
            );
            rep.cp_window_extract_checks += 1;
        }
        rep.cp_stream_cases += 1;
    }

    // 2. Full extract_window_via_checkpoints equality on smaller window (n = 256) with 4 KiB stride & stride 64
    for &n in &[32usize, 256] {
        for &stride in &[64usize, CHECKPOINT_STRIDE_4K] {
            let mut syms = Vec::new();
            let mut acc_len = n;
            for _ in 0..600 {
                if rng.range(100) < 60 {
                    let dist = 1 + rng.range(n);
                    let len = 3 + rng.range(40);
                    syms.push(LZ77Symbol::Reference { len, dist });
                    acc_len += len;
                } else {
                    syms.push(LZ77Symbol::Literal(rng.byte()));
                    acc_len += 1;
                }
            }
            let init = init_window(n);
            let sym_out = resolve_sym(&syms, &init).unwrap();
            assert_eq!(sym_out.len(), acc_len);
            let tbl = encode_checkpoints(stride, n, &syms);
            assert!(verify_checkpoint_table_invariants(&tbl, stride) <= stride + DEFLATE_MAX_LEN);
            let got = extract_window_via_checkpoints(&init, &tbl, sym_out.len()).unwrap();
            assert_eq!(got, extract_window(n, &sym_out));
            rep.cp_window_extract_checks += 1;
        }
    }

    // 3. Exact Some(Bot) vs None separation on short-history streams
    for &(n, k) in &[(16usize, 0usize), (32, 7), (128, 32), (DEFLATE_WINDOW, 100)] {
        let init = short_init_window(n, k);
        let syms = vec![
            LZ77Symbol::Literal(0x41),
            LZ77Symbol::Literal(0x42),
            LZ77Symbol::Reference { len: 5, dist: 2 },
        ];
        let tbl = encode_checkpoints_4k(n, &syms);
        let end_pos = out_end(n, &tbl.cmds);
        // Every absent slot pos < n - k MUST return Some(WindowSym::Bot), NOT None
        for pos in [0usize, (n - k).saturating_sub(1) / 2, n - k - 1] {
            let got = trace_back_checked_with_checkpoints(&init, &tbl, pos);
            assert_eq!(got, Some(WindowSym::Bot));
            assert_ne!(got, None);
            rep.cp_short_history_bot_checks += 1;
        }
        // Valid output slot must return Some(Byte(_))
        assert_eq!(
            trace_back_checked_with_checkpoints(&init, &tbl, n),
            Some(WindowSym::Byte(0x41))
        );
        // Out-of-range position MUST return None, NOT Some(Bot)
        assert_eq!(
            trace_back_checked_with_checkpoints(&init, &tbl, end_pos),
            None
        );
        rep.cp_short_history_bot_checks += 1;
    }

    // Empty / EOB-only stream check
    let tbl_empty = encode_checkpoints_4k(DEFLATE_WINDOW, &[]);
    assert_eq!(tbl_empty.checkpoints.len(), 1);
    assert!(checkpoint_eq(
        &tbl_empty.checkpoints[0],
        &Checkpoint {
            cmd_idx: 0,
            out_pos: DEFLATE_WINDOW,
        }
    ));
    let tbl_eob = encode_checkpoints_4k(DEFLATE_WINDOW, &[LZ77Symbol::EndOfBlock]);
    assert!(checkpoint_table_eq(&tbl_eob, &tbl_empty));
}

// =========================================================================
// 4. Upigz.RingReplay twin (real rolling bounded ring — NO unbounded acc!)
// =========================================================================

fn rewind_if_full(n: usize, rewind_at: usize, r: &[u8]) -> (Vec<u8>, bool) {
    if r.len() >= rewind_at {
        (r[r.len().saturating_sub(n)..].to_vec(), true)
    } else {
        (r.to_vec(), false)
    }
}

fn push_stored_ring(n: usize, rewind_at: usize, r: &[u8], bs: &[u8]) -> (Vec<u8>, bool) {
    if bs.len() >= n {
        (bs[bs.len() - n..].to_vec(), true)
    } else if r.len() + bs.len() > rewind_at {
        let mut out = r[r.len().saturating_sub(n)..].to_vec();
        out.extend_from_slice(bs);
        (out, true)
    } else {
        let mut out = r.to_vec();
        out.extend_from_slice(bs);
        (out, false)
    }
}

/// Mirror of `Upigz.RingReplay.extractStoredBytes`.
pub fn extract_stored_bytes(syms: &[LZ77Symbol]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(syms.len());
    for &s in syms {
        match s {
            LZ77Symbol::Literal(b) => out.push(b),
            LZ77Symbol::Reference { .. } | LZ77Symbol::EndOfBlock => return None,
        }
    }
    Some(out)
}

/// Mirror of `Upigz.RingReplay.blockToRingItems`.
pub fn block_to_ring_items(bt: BlockType, syms: &[LZ77Symbol]) -> Vec<RingItem> {
    if bt == BlockType::Stored {
        if let Some(bs) = extract_stored_bytes(syms) {
            return vec![RingItem::Stored(bs)];
        }
    }
    syms.iter().copied().map(RingItem::Sym).collect()
}

/// Mirror of `Upigz.RingReplay.runRingItemsEmit`.
/// Carries ONLY the bounded `ring` (never unbounded history!), calling `push_stored_ring`
/// on `RingItem::Stored`. Returns `(final_ring, emitted, rewinds, max_ring_len)`.
pub fn run_ring_items_emit(
    n: usize,
    rewind_at: usize,
    items: &[RingItem],
    initial_ring: &[u8],
) -> Option<(Vec<u8>, Vec<u8>, usize, usize)> {
    let mut ring = initial_ring.to_vec();
    let mut emitted = Vec::new();
    let mut rewinds = 0usize;
    let mut max_len = ring.len();

    for item in items {
        match item {
            RingItem::Sym(LZ77Symbol::EndOfBlock) => {
                return Some((ring, emitted, rewinds, max_len));
            }
            RingItem::Sym(LZ77Symbol::Literal(b)) => {
                let (next_r, rew) = rewind_if_full(n, rewind_at, &ring);
                if rew {
                    rewinds += 1;
                }
                ring = next_r;
                ring.push(*b);
                emitted.push(*b);
                assert!(ring.len() <= rewind_at + DEFLATE_MAX_LEN);
            }
            RingItem::Sym(LZ77Symbol::Reference { len, dist }) => {
                let (next_r, rew) = rewind_if_full(n, rewind_at, &ring);
                if rew {
                    rewinds += 1;
                }
                ring = next_r;
                if *dist == 0 || *dist > ring.len() {
                    return None;
                }
                let start = ring.len() - *dist;
                let mut copied = Vec::with_capacity(*len);
                for i in 0..*len {
                    copied.push(ring[start + (i % *dist)]);
                }
                ring.extend_from_slice(&copied);
                emitted.extend_from_slice(&copied);
                assert!(ring.len() <= rewind_at + DEFLATE_MAX_LEN);
            }
            RingItem::Stored(bs) => {
                let (next_r, rew) = push_stored_ring(n, rewind_at, &ring, bs);
                if rew {
                    rewinds += 1;
                }
                ring = next_r;
                emitted.extend_from_slice(bs);
                assert!(ring.len() <= rewind_at + n);
            }
        }
        if ring.len() > max_len {
            max_len = ring.len();
        }
    }
    Some((ring, emitted, rewinds, max_len))
}

/// Mirror of `Upigz.RingReplay.replayTokensOnRing`.
/// Carries ONLY the bounded `ring` (no unbounded `acc`!). Returns `(final_ring, emitted, rewinds, max_ring_len)`.
pub fn replay_tokens_on_ring(
    n: usize,
    rewind_at: usize,
    lits: &[u8],
    cmds: &[TokenCmd],
    initial_ring: &[u8],
) -> Option<(Vec<u8>, Vec<u8>, usize, usize)> {
    let mut ring = initial_ring.to_vec();
    let mut emitted = Vec::new();
    let mut lp = 0usize;
    let mut rewinds = 0usize;
    let mut max_len = ring.len();

    for &cmd in cmds {
        match cmd {
            TokenCmd::LitOnly { lit_run } => {
                let k = lit_run as usize;
                if lits.len() - lp < k {
                    return None;
                }
                let chunk = &lits[lp..lp + k];
                lp += k;
                let (next_r, rew) = push_stored_ring(n, rewind_at, &ring, chunk);
                if rew {
                    rewinds += 1;
                }
                ring = next_r;
                emitted.extend_from_slice(chunk);
                if ring.len() > max_len {
                    max_len = ring.len();
                }
                assert!(ring.len() <= rewind_at + DEFLATE_MAX_LEN);
            }
            TokenCmd::Match { lit_run, len, dist } => {
                let k = lit_run as usize;
                if lits.len() - lp < k {
                    return None;
                }
                let chunk = &lits[lp..lp + k];
                lp += k;
                let (r1, rew1) = push_stored_ring(n, rewind_at, &ring, chunk);
                if rew1 {
                    rewinds += 1;
                }
                let (r2, rew2) = rewind_if_full(n, rewind_at, &r1);
                if rew2 {
                    rewinds += 1;
                }
                ring = r2;
                let d = dist as usize;
                let l = len as usize;
                if d == 0 || d > ring.len() {
                    return None;
                }
                let start = ring.len() - d;
                let mut copied = Vec::with_capacity(l);
                for i in 0..l {
                    copied.push(ring[start + (i % d)]);
                }
                ring.extend_from_slice(&copied);
                emitted.extend_from_slice(chunk);
                emitted.extend_from_slice(&copied);
                if ring.len() > max_len {
                    max_len = ring.len();
                }
                assert!(ring.len() <= rewind_at + DEFLATE_MAX_LEN);
            }
        }
    }
    Some((ring, emitted, rewinds, max_len))
}

/// Mirror of `Upigz.RingReplay.replayChunkOnBoundedRing`.
pub fn replay_chunk_on_bounded_ring(
    rewind_at: usize,
    ring: &[u8],
    crc: u32,
    sz: u32,
    bt: BlockType,
    syms: &[LZ77Symbol],
) -> Option<(Vec<u8>, Vec<u8>, u32, u32, usize, usize)> {
    let (ring_next, seg, rewinds, max_len) = match bt {
        BlockType::Stored => {
            let items = block_to_ring_items(bt, syms);
            run_ring_items_emit(DEFLATE_WINDOW, rewind_at, &items, ring)?
        }
        BlockType::Fixed | BlockType::Dynamic => {
            let (mut lits, cmds) = encode_symbols(syms);
            lits.extend_from_slice(&[0u8; 8]); // 8-byte zero padding trailer
            replay_tokens_on_ring(DEFLATE_WINDOW, rewind_at, &lits, &cmds, ring)?
        }
    };
    let next_crc = crc_combine_fast(crc, crc32(&seg), seg.len() as u64);
    let next_sz = sz.wrapping_add(seg.len() as u32);
    Some((ring_next, seg, next_crc, next_sz, rewinds, max_len))
}

/// Mirror of `Upigz.RingReplay.replayBlocksOnBoundedRing`.
pub fn replay_blocks_on_bounded_ring(
    rewind_at: usize,
    blocks: &[(BlockType, Vec<LZ77Symbol>)],
) -> Option<(Vec<u8>, u32, u32, usize, usize)> {
    let mut ring: Vec<u8> = Vec::new();
    let mut crc = crc32(&[]);
    let mut sz = 0u32;
    let mut out = Vec::new();
    let mut total_rewinds = 0usize;
    let mut global_max_len = 0usize;

    for (bt, syms) in blocks {
        let (ring_next, mut seg, next_crc, next_sz, rew, max_len) =
            replay_chunk_on_bounded_ring(rewind_at, &ring, crc, sz, *bt, syms)?;
        ring = ring_next;
        crc = next_crc;
        sz = next_sz;
        total_rewinds += rew;
        if max_len > global_max_len {
            global_max_len = max_len;
        }
        out.append(&mut seg);
    }
    Some((out, crc, sz, total_rewinds, global_max_len))
}

pub fn verify_ring_replay(rng: &mut CompRng, rep: &mut CompositionalReport) {
    // 1. Larger genuine dynamic & mixed streams: 64 KiB, 160 KiB, 256 KiB (with big stored block for W5HT multi-rewind)
    let configs = [
        (64 * 1024usize, true, false),
        (160 * 1024, true, false),
        (240 * 1024, false, true),
        (256 * 1024, true, true),
    ];
    for &(target, dyn_heavy, big_stored) in &configs {
        let (raw, _gen_blocks, expected_out, _starts) =
            build_large_deflate_stream(rng, target, dyn_heavy, big_stored);
        if expected_out.len() > rep.rr_max_stream_bytes {
            rep.rr_max_stream_bytes = expected_out.len();
        }
        // Decode real bit-level blocks from the RFC 1951 bitstream
        let mut decoded_blocks: Vec<(BlockType, Vec<LZ77Symbol>)> = Vec::new();
        let mut bp = 0usize;
        loop {
            let st = decode_deflate_block_step(&raw, bp).unwrap();
            decoded_blocks.push((st.btype, st.syms));
            bp = st.next_bitpos;
            if st.bfinal {
                break;
            }
        }
        let flat_syms: Vec<LZ77Symbol> = decoded_blocks
            .iter()
            .flat_map(|(_, syms)| syms.iter().copied())
            .collect();
        let ref_out = resolve_lz77(&flat_syms, &[]).unwrap();
        assert_eq!(ref_out, expected_out);
        let ref_crc = crc32(&ref_out);
        let ref_isize = ref_out.len() as u32;

        // Test at BOTH w3RewindAt = 97982 AND w5HTRewindAt = 196286
        let (out_w3, crc_w3, isz_w3, rew_w3, max_w3) =
            replay_blocks_on_bounded_ring(W3_REWIND_AT, &decoded_blocks).unwrap();
        assert_eq!(out_w3, ref_out);
        assert_eq!(crc_w3, ref_crc);
        assert_eq!(isz_w3, ref_isize);
        assert!(max_w3 <= W3_REWIND_AT + DEFLATE_MAX_LEN);
        rep.rr_w3_rewinds += rew_w3;

        let (out_w5, crc_w5, isz_w5, rew_w5, max_w5) =
            replay_blocks_on_bounded_ring(W5_HT_REWIND_AT, &decoded_blocks).unwrap();
        assert_eq!(out_w5, ref_out);
        assert_eq!(crc_w5, ref_crc);
        assert_eq!(isz_w5, ref_isize);
        assert!(max_w5 <= W5_HT_REWIND_AT + DEFLATE_MAX_LEN);
        rep.rr_w5ht_rewinds += rew_w5;

        rep.rr_stream_cases += 1;
    }

    assert!(rep.rr_w3_rewinds >= 2, "expected multiple W3 rewinds, got {}", rep.rr_w3_rewinds);
    assert!(rep.rr_w5ht_rewinds >= 2, "expected multiple W5HT rewinds, got {}", rep.rr_w5ht_rewinds);

    // 2. Explicit 8-byte zero-padding invariance check
    for trial in 0..8usize {
        let mut syms = vec![
            LZ77Symbol::Literal(0x11),
            LZ77Symbol::Literal(0x22),
            LZ77Symbol::Literal(0x33),
        ];
        for _ in 0..40 {
            if rng.bool() {
                syms.push(LZ77Symbol::Reference {
                    len: 3 + rng.range(16),
                    dist: 1 + rng.range(3),
                });
            } else {
                syms.push(LZ77Symbol::Literal(rng.byte()));
            }
        }
        let (lits, cmds) = encode_symbols(&syms);
        let mut padded = lits.clone();
        padded.extend_from_slice(&[0u8; 8]);
        let rew_at = if trial % 2 == 0 { W3_REWIND_AT } else { W5_HT_REWIND_AT };
        let (r1, e1, _, _) = replay_tokens_on_ring(DEFLATE_WINDOW, rew_at, &lits, &cmds, &[]).unwrap();
        let (r2, e2, _, _) = replay_tokens_on_ring(DEFLATE_WINDOW, rew_at, &padded, &cmds, &[]).unwrap();
        assert_eq!((r1, e1), (r2, e2));
        rep.rr_zero_pad_checks += 1;
    }

    // 3. Invalid distance parity (dist = 0, dist > history)
    for bad in [
        vec![LZ77Symbol::Literal(1), LZ77Symbol::Reference { len: 3, dist: 0 }],
        vec![LZ77Symbol::Literal(1), LZ77Symbol::Reference { len: 3, dist: 2 }],
        vec![LZ77Symbol::Reference { len: 3, dist: 1 }],
    ] {
        assert!(resolve_lz77(&bad, &[]).is_none());
        assert!(replay_blocks_on_bounded_ring(W3_REWIND_AT, &[(BlockType::Dynamic, bad.clone())]).is_none());
        assert!(replay_blocks_on_bounded_ring(W5_HT_REWIND_AT, &[(BlockType::Stored, bad)]).is_none());
        rep.rr_invalid_dist_checks += 1;
    }

    // 4. Stored block fallback when a "Stored" symbol list contains a reference (matches Lean blockToRingItems)
    let mixed_stored = vec![
        LZ77Symbol::Literal(b'A'),
        LZ77Symbol::Literal(b'B'),
        LZ77Symbol::Reference { len: 5, dist: 2 },
    ];
    let items = block_to_ring_items(BlockType::Stored, &mixed_stored);
    assert!(matches!(items[0], RingItem::Sym(_)));
    let (out, crc, isz, _, _) =
        replay_blocks_on_bounded_ring(W3_REWIND_AT, &[(BlockType::Stored, mixed_stored.clone())])
            .unwrap();
    let want = resolve_lz77(&mixed_stored, &[]).unwrap();
    assert_eq!(out, want);
    assert_eq!(crc, crc32(&want));
    assert_eq!(isz, want.len() as u32);
}

// =========================================================================
// 5. Upigz.ParallelSchedule twin
// =========================================================================

/// Mirror of `Upigz.ParallelSchedule.PipeConfig`.
#[derive(Clone, Debug)]
pub struct PipeConfig {
    pub cap: usize,
    pub chunks: Vec<Option<Vec<u8>>>,
}

/// Mirror of `Upigz.ParallelSchedule.PipeState`.
#[derive(Clone, Debug)]
pub struct PipeState {
    pub dispatched: usize,
    pub p1_in_flight: Vec<usize>,
    pub p1_done: Vec<(usize, Option<Vec<u8>>)>,
    pub next_commit: usize,
    pub replay_queue: Vec<(usize, Vec<u8>)>,
    pub write_map: Vec<(usize, Vec<u8>)>,
    pub next_write: usize,
    pub published: Vec<Vec<u8>>,
    pub folded_crc: u32,
    pub folded_isize: u32,
    pub failed: bool,
}

impl PipeState {
    /// Mirror of `Upigz.ParallelSchedule.initState`.
    pub fn init() -> Self {
        Self {
            dispatched: 0,
            p1_in_flight: Vec::new(),
            p1_done: Vec::new(),
            next_commit: 0,
            replay_queue: Vec::new(),
            write_map: Vec::new(),
            next_write: 0,
            published: Vec::new(),
            folded_crc: crc32(&[]),
            folded_isize: 0,
            failed: false,
        }
    }

    /// Mirror of `Upigz.ParallelSchedule.PipeState.inFlightCount`.
    pub fn in_flight_count(&self) -> usize {
        self.p1_in_flight.len()
            + self.p1_done.len()
            + self.replay_queue.len()
            + self.write_map.len()
    }

    /// Mirror of `Upigz.ParallelSchedule.isTerminal`.
    pub fn is_terminal(&self, cfg: &PipeConfig) -> bool {
        self.failed || self.next_write == cfg.chunks.len()
    }

    /// Mirror of `Upigz.ParallelSchedule.pipeRank`.
    pub fn rank(&self, cfg: &PipeConfig) -> usize {
        (cfg.chunks.len() - self.dispatched) * 5
            + self.p1_in_flight.len() * 4
            + self.p1_done.len() * 3
            + self.replay_queue.len() * 2
            + self.write_map.len()
            + usize::from(!self.failed)
    }
}

/// All 6 transitions of `Upigz.ParallelSchedule.PipeStep`.
#[derive(Clone, Debug)]
enum PipeAction {
    DispatchP1,
    CompleteP1(usize),
    CommitFrontOk,
    CommitFrontErr,
    CompleteReplay(usize),
    PublishOrdered,
}

fn lookup_key<T: Clone>(k: usize, xs: &[(usize, T)]) -> Option<T> {
    xs.iter().find(|(k2, _)| *k2 == k).map(|(_, v)| v.clone())
}

fn remove_key<T>(k: usize, xs: &mut Vec<(usize, T)>) -> Option<T> {
    let pos = xs.iter().position(|(k2, _)| *k2 == k)?;
    Some(xs.remove(pos).1)
}

fn enabled_pipe_actions(cfg: &PipeConfig, st: &PipeState) -> Vec<PipeAction> {
    if st.failed {
        return Vec::new();
    }
    let mut actions = Vec::new();
    // 1. DispatchP1 (explicit backpressure credit!)
    if st.dispatched < cfg.chunks.len() && st.dispatched - st.next_write < cfg.cap {
        actions.push(PipeAction::DispatchP1);
    }
    // 2. CompleteP1 (arbitrary out-of-order index)
    for &idx in &st.p1_in_flight {
        actions.push(PipeAction::CompleteP1(idx));
    }
    // 3 & 4. CommitFrontOk / CommitFrontErr
    if let Some(res) = lookup_key(st.next_commit, &st.p1_done) {
        if res.is_some() {
            actions.push(PipeAction::CommitFrontOk);
        } else {
            actions.push(PipeAction::CommitFrontErr);
        }
    }
    // 5. CompleteReplay (arbitrary out-of-order seq)
    for &(seq, _) in &st.replay_queue {
        actions.push(PipeAction::CompleteReplay(seq));
    }
    // 6. PublishOrdered
    if lookup_key(st.next_write, &st.write_map).is_some() {
        actions.push(PipeAction::PublishOrdered);
    }
    actions
}

fn apply_pipe_action(cfg: &PipeConfig, st: &mut PipeState, action: PipeAction) {
    match action {
        PipeAction::DispatchP1 => {
            let idx = st.dispatched;
            st.dispatched += 1;
            st.p1_in_flight.push(idx);
        }
        PipeAction::CompleteP1(idx) => {
            let pos = st.p1_in_flight.iter().position(|&x| x == idx).unwrap();
            st.p1_in_flight.remove(pos);
            st.p1_done.push((idx, cfg.chunks[idx].clone()));
        }
        PipeAction::CommitFrontOk => {
            let bs = remove_key(st.next_commit, &mut st.p1_done)
                .unwrap()
                .unwrap();
            st.replay_queue.push((st.next_commit, bs));
            st.next_commit += 1;
        }
        PipeAction::CommitFrontErr => {
            let entry = remove_key(st.next_commit, &mut st.p1_done).unwrap();
            assert!(entry.is_none());
            st.failed = true;
        }
        PipeAction::CompleteReplay(seq) => {
            let bs = remove_key(seq, &mut st.replay_queue).unwrap();
            st.write_map.push((seq, bs));
        }
        PipeAction::PublishOrdered => {
            let bs = remove_key(st.next_write, &mut st.write_map).unwrap();
            let crc_bs = crc32(&bs);
            let len_bs = bs.len();
            st.folded_crc = crc_combine_fast(st.folded_crc, crc_bs, len_bs as u64);
            st.folded_isize = st.folded_isize.wrapping_add(len_bs as u32);
            st.published.push(bs);
            st.next_write += 1;
        }
    }
}

fn check_pipe_inv(cfg: &PipeConfig, st: &PipeState) {
    assert!(st.next_write <= st.next_commit);
    assert!(st.next_commit <= st.dispatched);
    assert!(st.dispatched <= cfg.chunks.len());
    assert!(st.dispatched - st.next_write <= cfg.cap);
    assert!(st.in_flight_count() <= cfg.cap);
    assert!(st.write_map.len() <= cfg.cap);
    let pub_flat: Vec<u8> = st.published.iter().flat_map(|v| v.iter().copied()).collect();
    assert_eq!(st.published.len(), st.next_write);
    assert_eq!(st.folded_crc, crc32(&pub_flat));
    assert_eq!(st.folded_isize, pub_flat.len() as u32);
}

fn run_random_pipe(cfg: &PipeConfig, rng: &mut CompRng) -> (PipeState, usize) {
    let max_steps = 5 * cfg.chunks.len() + 1;
    let mut st = PipeState::init();
    check_pipe_inv(cfg, &st);
    let mut steps = 0usize;
    while !st.is_terminal(cfg) {
        let actions = enabled_pipe_actions(cfg, &st);
        assert!(
            !actions.is_empty(),
            "deadlock detected at step {steps}: cap={}, state={st:?}",
            cfg.cap
        );
        let rank_before = st.rank(cfg);
        let choice = actions[rng.range(actions.len())].clone();
        apply_pipe_action(cfg, &mut st, choice);
        steps += 1;
        assert!(steps <= max_steps, "exceeded termination bound {max_steps}");
        let rank_after = st.rank(cfg);
        assert!(rank_after < rank_before, "pipe_rank did not strictly decrease");
        check_pipe_inv(cfg, &st);
    }
    (st, steps)
}

/// Minimal state mirroring `Upigz.ParallelSchedule.NaivePoolState`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct NaivePoolState {
    next_write: usize,
    held: Vec<usize>,
}

fn naive_pool_enabled_steps(pool_cap: usize, num_chunks: usize, st: &NaivePoolState) -> Vec<NaivePoolState> {
    let mut out = Vec::new();
    // prefetch
    if st.held.len() < pool_cap {
        for k in st.next_write..num_chunks {
            if !st.held.contains(&k) {
                let mut held = vec![k];
                held.extend_from_slice(&st.held);
                out.push(NaivePoolState {
                    next_write: st.next_write,
                    held,
                });
            }
        }
    }
    // publish
    if st.next_write < num_chunks && st.held.contains(&st.next_write) {
        let mut held = st.held.clone();
        let pos = held.iter().position(|&x| x == st.next_write).unwrap();
        held.remove(pos);
        out.push(NaivePoolState {
            next_write: st.next_write + 1,
            held,
        });
    }
    out
}

/// Mirror of `Upigz.ParallelSchedule.Split2TResult`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Split2TResult {
    pub bytes: Vec<u8>,
    pub crc: u32,
    pub size: u32,
}

/// Mirror of `Upigz.ParallelSchedule.runSplit2TPipelined`.
pub fn run_split_2t_pipelined(p: &[u8], a: &[u8], b: &[u8]) -> Split2TResult {
    let c0 = crc32(&[]);
    let c1 = crc_combine_fast(c0, crc32(p), p.len() as u64);
    let s1 = (p.len() as u32).wrapping_add(0);
    let c2 = crc_combine_fast(c1, crc32(a), a.len() as u64);
    let s2 = s1.wrapping_add(a.len() as u32);
    let c3 = crc_combine_fast(c2, crc32(b), b.len() as u64);
    let s3 = s2.wrapping_add(b.len() as u32);
    let mut bytes = Vec::with_capacity(p.len() + a.len() + b.len());
    bytes.extend_from_slice(p);
    bytes.extend_from_slice(a);
    bytes.extend_from_slice(b);
    Split2TResult {
        bytes,
        crc: c3,
        size: s3,
    }
}

/// Mirror of `Upigz.ParallelSchedule.runSplit2TBarrier`.
pub fn run_split_2t_barrier(p: &[u8], a: &[u8], b: &[u8]) -> Split2TResult {
    let mut ab_bytes = Vec::with_capacity(a.len() + b.len());
    ab_bytes.extend_from_slice(a);
    ab_bytes.extend_from_slice(b);
    let ab_crc = crc_combine_fast(crc32(a), crc32(b), b.len() as u64);
    let ab_size = (a.len() as u32).wrapping_add(b.len() as u32);

    let p_crc = crc32(p);
    let p_size = p.len() as u32;

    let mut bytes = Vec::with_capacity(p.len() + ab_bytes.len());
    bytes.extend_from_slice(p);
    bytes.extend_from_slice(&ab_bytes);
    let crc = crc_combine_fast(p_crc, ab_crc, ab_bytes.len() as u64);
    let size = p_size.wrapping_add(ab_size);
    Split2TResult { bytes, crc, size }
}

pub fn verify_parallel_schedule(rng: &mut CompRng, rep: &mut CompositionalReport) {
    // 1. Randomized out-of-order pipeline simulation at cap = 1, 2, 4, 6
    for &cap in &[1usize, 2, 4, 6] {
        // Empty chunk list
        let empty_cfg = PipeConfig {
            cap,
            chunks: Vec::new(),
        };
        let (st, steps) = run_random_pipe(&empty_cfg, rng);
        assert!(!st.failed && st.published.is_empty() && steps == 0);
        rep.ps_valid_runs += 1;

        // Valid chunk lists
        for _ in 0..30 {
            let n = 1 + rng.range(16);
            let outs: Vec<Vec<u8>> = (0..n)
                .map(|_| {
                    let len = rng.range(128);
                    (0..len).map(|_| rng.byte()).collect()
                })
                .collect();
            let cfg = PipeConfig {
                cap,
                chunks: outs.iter().cloned().map(Some).collect(),
            };
            let (st, steps) = run_random_pipe(&cfg, rng);
            let flat: Vec<u8> = outs.iter().flat_map(|v| v.iter().copied()).collect();
            assert!(!st.failed);
            assert_eq!(st.published, outs);
            assert_eq!(st.folded_crc, crc32(&flat));
            assert_eq!(st.folded_isize, flat.len() as u32);
            rep.ps_valid_runs += 1;
            rep.ps_total_steps += steps;
        }

        // Malformed chunk lists (containing None at front, middle, back, or multiple places)
        for _ in 0..20 {
            let n = 1 + rng.range(16);
            let mut chunks: Vec<Option<Vec<u8>>> = (0..n)
                .map(|_| {
                    let len = rng.range(64);
                    Some((0..len).map(|_| rng.byte()).collect())
                })
                .collect();
            let bad_count = 1 + rng.range(3.min(n));
            for _ in 0..bad_count {
                let idx = rng.range(n);
                chunks[idx] = None;
            }
            let cfg = PipeConfig { cap, chunks };
            let (st, steps) = run_random_pipe(&cfg, rng);
            assert!(st.failed);
            rep.ps_malformed_runs += 1;
            rep.ps_total_steps += steps;
        }
    }

    // 2. Exact reproduction of naive_pool_deadlock_counterexample (pool_cap = 1, num_chunks = 2)
    let init_pool = NaivePoolState {
        next_write: 0,
        held: Vec::new(),
    };
    let stuck_pool = NaivePoolState {
        next_write: 0,
        held: vec![1],
    };
    assert!(naive_pool_enabled_steps(1, 2, &init_pool).contains(&stuck_pool));
    assert!(stuck_pool.next_write < 2); // non-terminal!
    assert!(
        naive_pool_enabled_steps(1, 2, &stuck_pool).is_empty(),
        "unreserved pool state (0, [1]) must deadlock with zero enabled transitions"
    );
    rep.ps_deadlock_counterexample_checks += 1;

    // 3. 2T SplitDirect Pipelined vs Barrier equivalence + bridge to bounded-queue pipeline
    for trial in 0..100usize {
        let (p_len, a_len, b_len) = match trial {
            0 => (0, 0, 0),
            1 => (10, 0, 20),
            2 => (0, 30, 0),
            3 => (0, 0, 40),
            _ => (rng.range(256), rng.range(256), rng.range(256)),
        };
        let p: Vec<u8> = (0..p_len).map(|_| rng.byte()).collect();
        let a: Vec<u8> = (0..a_len).map(|_| rng.byte()).collect();
        let b: Vec<u8> = (0..b_len).map(|_| rng.byte()).collect();

        let pipe_res = run_split_2t_pipelined(&p, &a, &b);
        let barr_res = run_split_2t_barrier(&p, &a, &b);
        assert_eq!(pipe_res, barr_res);

        let mut flat = Vec::with_capacity(p.len() + a.len() + b.len());
        flat.extend_from_slice(&p);
        flat.extend_from_slice(&a);
        flat.extend_from_slice(&b);
        assert_eq!(pipe_res.bytes, flat);
        assert_eq!(pipe_res.crc, crc32(&flat));
        assert_eq!(pipe_res.size, flat.len() as u32);

        if trial < 20 {
            let cap = 1 + (trial % 4);
            let cfg = PipeConfig {
                cap,
                chunks: vec![Some(p), Some(a), Some(b)],
            };
            let (st, _) = run_random_pipe(&cfg, rng);
            let st_flat: Vec<u8> = st.published.iter().flat_map(|v| v.iter().copied()).collect();
            assert!(!st.failed);
            assert_eq!(st_flat, pipe_res.bytes);
            assert_eq!(st.folded_crc, pipe_res.crc);
            assert_eq!(st.folded_isize, pipe_res.size);
        }
        rep.ps_split_2t_cases += 1;
    }
}

fn direct_suffix_decode(tail_syms: &[LZ77Symbol], mid_win: &[u8]) -> Option<Vec<u8>> {
    let full = resolve_lz77(tail_syms, mid_win)?;
    Some(full[mid_win.len()..].to_vec())
}

fn is_all_bytes(phi: &WindowMap) -> bool {
    phi.slots.iter().all(|s| matches!(s, WindowSym::Byte(_)))
}

fn member_pipe_chunks_split2t(
    bs: &[u8],
    chunk_bytes: usize,
) -> (Vec<Option<Vec<u8>>>, Option<(usize, u32, u32)>) {
    let Some(hdr_end) = parse_gzip_header(bs) else {
        return (vec![None], None);
    };
    let dec = Rfc1951FullDecoder { data: bs };
    let mut blocks: Vec<(BlockType, Vec<LZ77Symbol>)> = Vec::new();
    let mut bit_pos = hdr_end * 8;
    let end_bit = loop {
        let Some(step) = dec.step(bit_pos) else {
            return (vec![None], None);
        };
        blocks.push((step.btype, step.syms));
        bit_pos = step.next_bitpos;
        if step.bfinal {
            break bit_pos;
        }
    };
    let tp = (end_bit + 7) / 8;
    if tp + 8 > bs.len() {
        return (vec![None], None);
    }
    let Some((want_crc, want_size)) = parse_trailer(&bs[tp..tp + 8]) else {
        return (vec![None], None);
    };
    let _ = chunk_bytes;
    let segs: Option<Vec<Vec<u8>>> = match blocks.as_slice() {
        [] => Some(Vec::new()),
        [(bt, syms)] => {
            replay_chunk_on_bounded_ring(W5_HT_REWIND_AT, &[], 0, 0, *bt, syms)
                .map(|(_, seg, _, _, _, _)| vec![seg])
        }
        [(bt_p, c_p), (bt_a, c_a), rest @ ..] => {
            replay_chunk_on_bounded_ring(W5_HT_REWIND_AT, &[], 0, 0, *bt_p, c_p).and_then(
                |(ring_p, p_out, crc_p, sz_p, _, _)| {
                    let tbl_p = encode_checkpoints_4k(DEFLATE_WINDOW, c_p);
                    let len_p = out_end(DEFLATE_WINDOW, &tbl_p.cmds);
                    let phi_p = extract_window_via_checkpoints(&init_window(DEFLATE_WINDOW), &tbl_p, len_p);
                    let step_a = if ring_p.len() >= DEFLATE_WINDOW
                        && dists_within_lz77(DEFLATE_WINDOW, c_a)
                        && phi_p.as_ref().is_some_and(is_all_bytes)
                    {
                        let win_p = &ring_p[ring_p.len() - DEFLATE_WINDOW..];
                        direct_suffix_decode(c_a, win_p).map(|a_out| {
                            let mut comb = win_p.to_vec();
                            comb.extend_from_slice(&a_out);
                            let ring_a = comb[comb.len() - DEFLATE_WINDOW..].to_vec();
                            let crc_a = crc_combine_fast(crc_p, crc32(&a_out), a_out.len() as u64);
                            let sz_a = sz_p.wrapping_add(a_out.len() as u32);
                            (ring_a, a_out, crc_a, sz_a)
                        })
                    } else {
                        replay_chunk_on_bounded_ring(W5_HT_REWIND_AT, &ring_p, crc_p, sz_p, *bt_a, c_a)
                            .map(|(ra, a, ca, sa, _, _)| (ra, a, ca, sa))
                    };
                    step_a.and_then(|(ring_a, a_out, _crc_a, _sz_a)| {
                        let tail_syms: Vec<LZ77Symbol> =
                            rest.iter().flat_map(|(_, s)| s.iter().copied()).collect();
                        let tbl_a = encode_checkpoints_4k(DEFLATE_WINDOW, c_a);
                        let len_a = out_end(DEFLATE_WINDOW, &tbl_a.cmds);
                        let phi_a =
                            extract_window_via_checkpoints(&init_window(DEFLATE_WINDOW), &tbl_a, len_a);
                        let b_out = if ring_a.len() >= DEFLATE_WINDOW
                            && dists_within_lz77(DEFLATE_WINDOW, &tail_syms)
                            && phi_a.as_ref().is_some_and(is_all_bytes)
                        {
                            let win_a = &ring_a[ring_a.len() - DEFLATE_WINDOW..];
                            direct_suffix_decode(&tail_syms, win_a)
                        } else {
                            let mut r = ring_a;
                            let mut c = _crc_a;
                            let mut s = _sz_a;
                            let mut buf = Vec::new();
                            let mut ok = true;
                            for (bt, syms) in rest {
                                match replay_chunk_on_bounded_ring(W5_HT_REWIND_AT, &r, c, s, *bt, syms) {
                                    Some((rn, seg, cn, sn, _, _)) => {
                                        r = rn;
                                        c = cn;
                                        s = sn;
                                        buf.extend_from_slice(&seg);
                                    }
                                    None => {
                                        ok = false;
                                        break;
                                    }
                                }
                            }
                            if ok { Some(buf) } else { None }
                        };
                        b_out.map(|b| vec![p_out, a_out, b])
                    })
                },
            )
        }
    };
    match segs {
        Some(vs) => (vs.into_iter().map(Some).collect(), Some((tp + 8, want_crc, want_size))),
        None => (vec![None], Some((tp + 8, want_crc, want_size))),
    }
}

fn finalize_scheduled_member<'a>(
    bs: &'a [u8],
    trailer: Option<(usize, u32, u32)>,
    st: &PipeState,
) -> Option<(Vec<u8>, &'a [u8])> {
    if st.failed {
        return None;
    }
    let (consumed, want_crc, want_size) = trailer?;
    if st.folded_crc == want_crc && st.folded_isize == want_size {
        let out: Vec<u8> = st.published.iter().flat_map(|s| s.iter().copied()).collect();
        Some((out, &bs[consumed..]))
    } else {
        None
    }
}

pub fn verify_gap_closure(rng: &mut CompRng, rep: &mut CompositionalReport) {
    // 1. >32 KiB 3-block dynamic RLE extinction stream (Split-Direct 2T + 6A + 4 KiB checkpoints)
    let mut bw = BitWriter::default();
    let mut c_p = Vec::new();
    for &b in b"BLK0-0123456789!A" {
        c_p.push(LZ77Symbol::Literal(b));
    }
    for _ in 0..128 {
        c_p.push(LZ77Symbol::Reference { len: 258, dist: 1 });
    }
    write_dynamic_block(&mut bw, false, &c_p);

    let mut c_a = Vec::new();
    for &b in b"BLK1-abcdefghij!B" {
        c_a.push(LZ77Symbol::Literal(b));
    }
    for _ in 0..128 {
        c_a.push(LZ77Symbol::Reference { len: 258, dist: 1 });
    }
    write_dynamic_block(&mut bw, false, &c_a);

    let mut c_b = Vec::new();
    for &b in b"BLK2-END" {
        c_b.push(LZ77Symbol::Literal(b));
    }
    for _ in 0..4 {
        c_b.push(LZ77Symbol::Reference { len: 258, dist: 10 });
    }
    for &b in b"DONE" {
        c_b.push(LZ77Symbol::Literal(b));
    }
    write_dynamic_block(&mut bw, true, &c_b);

    let p0 = resolve_lz77(&c_p, &[]).unwrap();
    let p01 = resolve_lz77(&c_a, &p0).unwrap();
    let full = resolve_lz77(&c_b, &p01).unwrap();
    let p1 = &p01[p0.len()..];
    let p2 = &full[p01.len()..];
    assert!(p0.len() > DEFLATE_WINDOW && p1.len() > DEFLATE_WINDOW && full.len() > 65536);
    assert_eq!(full.len(), 67126);

    let gz67 = wrap_gzip(&bw.finish(), &full);
    let tbl_p = encode_checkpoints_4k(DEFLATE_WINDOW, &c_p);
    let tbl_a = encode_checkpoints_4k(DEFLATE_WINDOW, &c_a);
    let tbl_all = encode_checkpoints_4k(DEFLATE_WINDOW, &[c_p.clone(), c_a.clone(), c_b.clone()].concat());
    assert!(tbl_all.checkpoints.len() >= 15);
    assert!(verify_checkpoint_table_invariants(&tbl_all, CHECKPOINT_STRIDE_4K) <= CHECKPOINT_4K_GAP_BOUND);

    let phi_p = extract_window_via_checkpoints(&init_window(DEFLATE_WINDOW), &tbl_p, out_end(DEFLATE_WINDOW, &tbl_p.cmds)).unwrap();
    let phi_a = extract_window_via_checkpoints(&init_window(DEFLATE_WINDOW), &tbl_a, out_end(DEFLATE_WINDOW, &tbl_a.cmds)).unwrap();
    assert!(is_all_bytes(&phi_p));
    assert!(is_all_bytes(&phi_a));
    assert_eq!(direct_suffix_decode(&c_a, &p0[p0.len() - DEFLATE_WINDOW..]).unwrap(), p1);
    assert_eq!(direct_suffix_decode(&c_b, &p1[p1.len() - DEFLATE_WINDOW..]).unwrap(), p2);

    let r_pipe = run_split_2t_pipelined(&p0, p1, p2);
    let r_barr = run_split_2t_barrier(&p0, p1, p2);
    assert_eq!(r_pipe, r_barr);
    assert_eq!(r_pipe.bytes, full);
    assert_eq!(r_pipe.crc, crc32(&full));
    assert_eq!(r_pipe.size, full.len() as u32);

    let (r_out, r_crc, r_sz, _, _) = replay_blocks_on_bounded_ring(
        W5_HT_REWIND_AT,
        &[
            (BlockType::Dynamic, c_p),
            (BlockType::Dynamic, c_a),
            (BlockType::Dynamic, c_b),
        ],
    )
    .unwrap();
    assert_eq!(r_out, full);
    assert_eq!(r_crc, crc32(&full));
    assert_eq!(r_sz, full.len() as u32);
    rep.gc_extinction_67k_cases += 1;

    // 2. In-window fake gzip header at local byte offset 23 >= scanStart = 18
    let mut inwin_payload = vec![b'A'; 8];
    inwin_payload.extend_from_slice(VECTOR_MEMBER_1);
    let inwin_raw = encode_stored_block_vec(true, &inwin_payload);
    let inwin_member = wrap_gzip(&inwin_raw, &inwin_payload);
    let mut stream = inwin_member.clone();
    stream.extend_from_slice(VECTOR_MEMBER_1);
    assert_eq!(find_next_header_candidate(&stream, 18, stream.len() - 8), Some(23));
    assert!(probe_header_candidate(&stream, 23).is_some());
    let mut want_inwin = inwin_payload.clone();
    want_inwin.extend_from_slice(VECTOR_PAYLOAD_1);
    assert_eq!(decode_planned_stream(&stream, 16), Some(want_inwin.clone()));
    assert_eq!(decode_all_members(&stream), Some(want_inwin.clone()));
    rep.gc_in_window_fake_hdr_cases += 1;

    // 3. Concrete non-oracle scheduled pipeline execution (cap in {1, 2, 4})
    let valid_members: Vec<(&str, &[u8], Vec<u8>)> = vec![
        ("gz67", &gz67, full.clone()),
        ("inwin_m", &inwin_member, inwin_payload.clone()),
        ("vec1", VECTOR_MEMBER_1, VECTOR_PAYLOAD_1.to_vec()),
        ("vec2", VECTOR_MEMBER_2, VECTOR_PAYLOAD_2.to_vec()),
        ("vec3", VECTOR_MEMBER_3, VECTOR_PAYLOAD_3.to_vec()),
    ];
    for &cap in &[1usize, 2, 4] {
        for (_name, mbytes, want_pay) in &valid_members {
            let (chunks, trailer) = member_pipe_chunks_split2t(mbytes, 16);
            let cfg = PipeConfig { cap, chunks };
            let (st, _) = run_random_pipe(&cfg, rng);
            assert!(st.in_flight_count() <= cap);
            let res = finalize_scheduled_member(mbytes, trailer, &st);
            assert_eq!(res, Some((want_pay.clone(), &[][..])));
            assert_eq!(res, decode_gzip_member_one(mbytes));
            rep.gc_scheduled_member_cases += 1;
        }
        // Multi-member scheduled drain on inwin_member ++ VECTOR_MEMBER_1
        let mut rem: &[u8] = &stream;
        let mut acc = Vec::new();
        while !rem.is_empty() {
            let (chunks, trailer) = member_pipe_chunks_split2t(rem, 16);
            let cfg = PipeConfig { cap, chunks };
            let (st, _) = run_random_pipe(&cfg, rng);
            let (pay, next_rem) = finalize_scheduled_member(rem, trailer, &st).unwrap();
            acc.extend_from_slice(&pay);
            rem = next_rem;
        }
        assert_eq!(acc, want_inwin);
        rep.gc_scheduled_member_cases += 1;

        // Malformed inputs fail cleanly
        let mut bad_crc = VECTOR_MEMBER_1.to_vec();
        bad_crc[17] ^= 0xFF;
        let mut bad_fhcrc = VECTOR_MEMBER_3.to_vec();
        bad_fhcrc[10] ^= 0x01;
        let mut trailing = VECTOR_MEMBER_1.to_vec();
        trailing.push(0x00);
        for bad in [&bad_crc[..], &bad_fhcrc[..], &VECTOR_MEMBER_1[..VECTOR_MEMBER_1.len() - 2]] {
            let (chunks, trailer) = member_pipe_chunks_split2t(bad, 16);
            let cfg = PipeConfig { cap, chunks };
            let (st, _) = run_random_pipe(&cfg, rng);
            assert!(finalize_scheduled_member(bad, trailer, &st).is_none());
            assert!(decode_gzip_member_one(bad).is_none());
            rep.gc_scheduled_malformed_cases += 1;
        }
        // Trailing byte stream rejects at member 2
        let (chunks1, tr1) = member_pipe_chunks_split2t(&trailing, 16);
        let (st1, _) = run_random_pipe(&PipeConfig { cap, chunks: chunks1 }, rng);
        let (_p1, rem1) = finalize_scheduled_member(&trailing, tr1, &st1).unwrap();
        let (chunks2, tr2) = member_pipe_chunks_split2t(rem1, 16);
        let (st2, _) = run_random_pipe(&PipeConfig { cap, chunks: chunks2 }, rng);
        assert!(finalize_scheduled_member(rem1, tr2, &st2).is_none());
        rep.gc_scheduled_malformed_cases += 1;
    }
}

pub fn verify_all() -> CompositionalReport {
    let mut rng = CompRng(0xC0DE_5EED_2026_0007);
    let mut rep = CompositionalReport::default();
    verify_boundary_discovery(&mut rng, &mut rep);
    verify_multi_member_plan(&mut rng, &mut rep);
    verify_checkpoint_encoder(&mut rng, &mut rep);
    verify_ring_replay(&mut rng, &mut rep);
    verify_parallel_schedule(&mut rng, &mut rep);
    verify_gap_closure(&mut rng, &mut rep);
    rep
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compositional_boundary_discovery() {
        let mut rng = CompRng(0xC100_0001_0002_0003);
        let mut rep = CompositionalReport::default();
        verify_boundary_discovery(&mut rng, &mut rep);
        assert!(rep.bd_dynamic_prefilter_cases > 0);
        assert!(rep.bd_bounded_retry_cases >= 40);
        assert!(rep.bd_bounded_retry_max_used > 0 && rep.bd_bounded_retry_max_used <= 4);
        assert_eq!(rep.bd_counterexample_cases, 6);
        assert!(rep.bd_suffix_indep_cases > 0);
        assert!(rep.bd_cursor_exact_cases >= 8);
    }

    #[test]
    fn test_compositional_multi_member_plan() {
        let mut rng = CompRng(0xC200_0001_0002_0003);
        let mut rep = CompositionalReport::default();
        verify_multi_member_plan(&mut rng, &mut rep);
        assert_eq!(rep.mm_embedded_lean_cases, 1);
        assert_eq!(rep.mm_embedded_stored_cases, 4);
        assert_eq!(rep.mm_embedded_dynamic_cases, 5);
        assert_eq!(rep.mm_plan_stream_cases, 4);
        assert!(rep.mm_prefix_inv_cases >= 6);
        assert_eq!(rep.mm_malformed_reject_cases, 6);
    }

    #[test]
    fn test_compositional_checkpoint_encoder() {
        let mut rng = CompRng(0xC300_0001_0002_0003);
        let mut rep = CompositionalReport::default();
        verify_checkpoint_encoder(&mut rng, &mut rep);
        assert_eq!(rep.cp_stream_cases, 3);
        assert!(rep.cp_total_checkpoints >= 40);
        assert!(rep.cp_max_gap_seen <= CHECKPOINT_4K_GAP_BOUND);
        assert!(rep.cp_lookup_checks >= 300);
        assert_eq!(rep.cp_short_history_bot_checks, 16);
        assert!(rep.cp_window_extract_checks >= 700);
    }

    #[test]
    fn test_compositional_ring_replay() {
        let mut rng = CompRng(0xC400_0001_0002_0003);
        let mut rep = CompositionalReport::default();
        verify_ring_replay(&mut rng, &mut rep);
        assert_eq!(rep.rr_stream_cases, 4);
        assert!(rep.rr_max_stream_bytes >= 256 * 1024);
        assert!(rep.rr_w3_rewinds >= 2);
        assert!(rep.rr_w5ht_rewinds >= 2);
        assert_eq!(rep.rr_zero_pad_checks, 8);
        assert_eq!(rep.rr_invalid_dist_checks, 3);
    }

    #[test]
    fn test_compositional_parallel_schedule() {
        let mut rng = CompRng(0xC500_0001_0002_0003);
        let mut rep = CompositionalReport::default();
        verify_parallel_schedule(&mut rng, &mut rep);
        assert_eq!(rep.ps_valid_runs, 124);
        assert_eq!(rep.ps_malformed_runs, 80);
        assert!(rep.ps_total_steps > 1000);
        assert_eq!(rep.ps_deadlock_counterexample_checks, 1);
        assert_eq!(rep.ps_split_2t_cases, 100);
    }

    #[test]
    fn test_gap_closure_extinction_and_scheduled() {
        let mut rng = CompRng(0xC600_0001_0002_0003);
        let mut rep = CompositionalReport::default();
        verify_gap_closure(&mut rng, &mut rep);
        assert_eq!(rep.gc_extinction_67k_cases, 1);
        assert_eq!(rep.gc_in_window_fake_hdr_cases, 1);
        assert_eq!(rep.gc_scheduled_member_cases, 18);
        assert_eq!(rep.gc_scheduled_malformed_cases, 12);
    }
}
