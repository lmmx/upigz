//! What a decode did, beside its output: how many chunks it looked for, kept and went back on.

use super::*;
use miniz_oxide::deflate::compress_to_vec;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.next() as u8).collect()
    }

    fn text(&mut self, n: usize) -> Vec<u8> {
        let mut v = Vec::new();
        while v.len() < n {
            let words = ["entity", "label", "\"value\":", "Q", ", ", "{\n"];
            v.extend_from_slice(words[self.next() as usize % words.len()].as_bytes());
            v.extend_from_slice((self.next() % 5000).to_string().as_bytes());
        }
        v.truncate(n);
        v
    }
}

fn wrap(deflate: &[u8], raw: &[u8]) -> Vec<u8> {
    let mut gz = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3];
    gz.extend(deflate);
    gz.extend(crc32fast::hash(raw).to_le_bytes());
    gz.extend((raw.len() as u32).to_le_bytes());
    gz
}

fn member(raw: &[u8], level: u8) -> Vec<u8> {
    wrap(&compress_to_vec(raw, level), raw)
}

fn decoded(gz: &[u8], raw: &[u8], threads: usize, chunk: usize) -> Stats {
    let padded = pad(gz);
    let mut out = Vec::new();
    let scratch = &mut Scratch::default();
    let cap = threads + 2;
    let stats = decode_stream(
        &padded,
        gz.len(),
        threads,
        chunk,
        cap,
        &mut out,
        scratch,
        false,
    )
    .unwrap();
    assert!(out == raw);
    stats
}

#[test]
fn an_ordinary_file_is_cut_in_every_interval() {
    let raw = Rng(3).text(3_000_000);
    let gz = member(&raw, 6);
    for threads in [1, 2, 4, 10] {
        for chunk in [65_536, 262_144] {
            let st = decoded(&gz, &raw, threads, chunk);
            assert_eq!((st.members, st.stretches, st.fp_recoveries), (1, 1, 0));
            assert_eq!(st.chunks_kept, st.chunks_found);
            // (the last interval may hold no start)
            let intervals = (gz.len() - 18).div_ceil(chunk);
            assert!(st.chunks_kept > 1 && st.chunks_kept + 1 >= intervals);
        }
    }
}

/// The work on a file of many members is in proportion to it. These have two blocks each, so that each has
/// a start to find.
#[test]
fn many_members_are_searched_once() {
    let mut r = Rng(23);
    let (mut gz, mut raw) = (Vec::new(), Vec::new());
    for i in 0..300 {
        let one = r.text(60_000);
        let mut m = member(&one, 6);
        if i % 2 == 0 {
            // an empty stored block that isn't the last, then the member's one block
            m.splice(10..10, [0, 0, 0, 0xff, 0xff]);
        }
        gz.extend(m);
        raw.extend(one);
    }
    let st = decoded(&gz, &raw, 4, 65_536);
    assert_eq!((st.members, st.stretches, st.chunks_found), (300, 300, 300));
}

/// Members much longer than those before them, and gzip files stored inside a member, whose headers are taken
/// for the next member's: the search is cut short, and goes on.
#[test]
fn a_member_longer_than_it_seemed_is_exact() {
    let mut r = Rng(29);
    let mut inner = r.bytes(3000);
    for _ in 0..40 {
        inner.extend(member(&r.text(40_000), 6));
    }
    inner.extend(r.bytes(2_000_000));
    let sizes = [10, 3_000_000, 100, 700_000, 6_000_000, 1].map(|n| r.text(n));
    let sized = sizes.iter().flat_map(|raw| member(raw, 6)).collect();
    for (gz, raw) in [(member(&inner, 0), inner), (sized, sizes.concat())] {
        for chunk in [16_384, 65_536, 262_144] {
            let st = decoded(&gz, &raw, 4, chunk);
            assert!(st.stretches > st.members, "{chunk}: {st:?}");
        }
    }
}

/// A false start whose data comes to a false end of the member: pass 1 stops there, and must take up the
/// chunks after it again.
#[test]
fn a_false_end_of_the_member_is_passed() {
    let mut r = Rng(31);
    // Noise, stored, with a whole DEFLATE stream (two dynamic blocks, the second its last) now and then
    let mut inner = Vec::new();
    for _ in 0..12 {
        inner.extend(r.bytes(70_000));
        let one = compress_to_vec(&r.text(150_000), 6);
        assert_eq!(one[0] & 7, 0b100, "a dynamic block, not the last");
        inner.extend(one);
    }
    let gz = member(&inner, 0);
    for chunk in [16_384, 65_536, 100_000] {
        let st = decoded(&gz, &inner, 4, chunk);
        assert!(st.fp_recoveries > 0, "{st:?}");
    }
}

/// 256 KiB chunks are for a file of one member. Another one anywhere in it is seen before anything is
/// written, whatever kind of block it starts with.
#[test]
fn a_second_member_is_seen_before_anything_is_written() {
    let mut r = Rng(37);
    let (long, words) = (r.text(2_000_000), r.text(90_000));
    let long = member(&long, 6);
    let run = |gz: &[u8], threads| {
        let mut out = Vec::new();
        let scratch = &mut Scratch::default();
        let got = decode_stream(
            &pad(gz),
            gz.len(),
            threads,
            65_536,
            threads + 2,
            &mut out,
            scratch,
            true,
        );
        assert!(got.is_ok() || out.is_empty());
        got
    };
    for (what, second) in [
        ("empty", member(b"", 6)),
        ("short, fixed codes", member(b"[\n", 6)),
        // (only its start matters: the rest isn't valid)
        ("fixed codes, flushed", {
            let mut m = member(b"[\n", 6);
            assert_eq!(m[10] & 7, 3);
            m[10] &= !1;
            m
        }),
        ("stored", member(&words, 0)),
        ("one dynamic block", member(&words[..20_000], 6)),
        ("dynamic blocks", member(&words, 9)),
        ("with a name", {
            let mut m = member(&words, 6);
            m[3] = 8;
            m.splice(10..10, *b"name\0");
            m
        }),
    ] {
        for threads in [1, 4, 10] {
            assert!(run(&long, threads).is_ok());
            for gz in [[&long[..], &second].concat(), [&second[..], &long].concat()] {
                assert_eq!(run(&gz, threads), Err(SEVERAL_MEMBERS), "{what}");
            }
        }
    }
    // at every offset in the 64 bytes looked at together, and across an interval's edge
    for shift in 0..70 {
        let mut gz = member(&vec![b'x'; 65_536 - 80 + shift], 0);
        gz.extend(member(b"", 6));
        assert_eq!(run(&gz, 2), Err(SEVERAL_MEMBERS), "{shift}");
    }
    // a gzip header alone, in stored data, is none (in the first 128 KiB it would cut the search short)
    let mut raw = vec![0xee; 300_000];
    raw[200_000..200_010].copy_from_slice(&[0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3]);
    assert!(run(&member(&raw, 0), 4).is_ok());
}

/// An empty stored block after `< 32 KiB` of output must preserve valid history for subsequent
/// back-references in the direct single-worker streaming path, while still rejecting cross-member
/// matches in a following member.
#[test]
fn direct_empty_stored_block_preserves_member_history() {
    // Craft: block 1 (non-final fixed Huffman: "abcd"), block 2 (non-final empty stored),
    // block 3 (final fixed Huffman: match len=3, dist=4 -> "abc"). Expected output: "abcdabc".
    let mut bits = Vec::new();
    let push = |bits: &mut Vec<u8>, v: u32, n: u32| {
        for i in 0..n {
            bits.push(((v >> i) & 1) as u8);
        }
    };
    let push_rev = |bits: &mut Vec<u8>, v: u32, n: u32| {
        for i in (0..n).rev() {
            bits.push(((v >> i) & 1) as u8);
        }
    };
    // Block 1: BFINAL=0, BTYPE=1 (fixed)
    push(&mut bits, 0, 1);
    push(&mut bits, 1, 2);
    for &b in b"abcd" {
        // Fixed Huffman: literals 0..=143 are 8-bit codes 00110000 + b (MSB first)
        push_rev(&mut bits, 0x30 + b as u32, 8);
    }
    push_rev(&mut bits, 0, 7); // EOB (256)
                               // Block 2: BFINAL=0, BTYPE=0 (empty stored)
    push(&mut bits, 0, 1);
    push(&mut bits, 0, 2);
    while bits.len() % 8 != 0 {
        bits.push(0);
    }
    let mut deflate = Vec::new();
    for ch in bits.chunks(8) {
        let mut byte = 0u8;
        for (i, &bit) in ch.iter().enumerate() {
            byte |= bit << i;
        }
        deflate.push(byte);
    }
    deflate.extend_from_slice(&[0x00, 0x00, 0xff, 0xff]); // LEN=0, NLEN=0xffff
                                                          // Block 3: BFINAL=1, BTYPE=1 (fixed): match len=3 (sym 257 -> 7-bit 0000001), dist=4 (code 3 -> 5-bit 00011), EOB
    let mut bits3 = Vec::new();
    push(&mut bits3, 1, 1);
    push(&mut bits3, 1, 2);
    push_rev(&mut bits3, 1, 7); // sym 257 (len=3)
    push_rev(&mut bits3, 3, 5); // dist code 3 (dist=4)
    push_rev(&mut bits3, 0, 7); // EOB
    while bits3.len() % 8 != 0 {
        bits3.push(0);
    }
    for ch in bits3.chunks(8) {
        let mut byte = 0u8;
        for (i, &bit) in ch.iter().enumerate() {
            byte |= bit << i;
        }
        deflate.push(byte);
    }
    let expected = b"abcdabc";
    let gz = wrap(&deflate, expected);
    // Prepend a large first member (> 64 KiB) so DirectScratch::buf has prior-member bytes in buf[0..WINDOW]
    let m1_raw = Rng(41).text(80_000);
    let m1 = member(&m1_raw, 6);
    let combined = [&m1[..], &gz[..]].concat();
    let combined_raw = [&m1_raw[..], &expected[..]].concat();

    let mut direct = None;
    let mut streamed = Vec::new();
    let n = decode_direct_to(&pad(&combined), combined.len(), &mut streamed, &mut direct).unwrap();
    assert_eq!(n as usize, combined_raw.len());
    assert_eq!(streamed, combined_raw);

    let vec_out = decode_direct_vec(&pad(&combined), combined.len(), &mut direct).unwrap();
    assert_eq!(vec_out, combined_raw);
}

/// `decode_direct_vec` must not trigger an end-of-file doubling reallocation on exact-ISIZE inputs
/// or inflate tiny inputs to a 64 KiB allocation.
#[test]
fn direct_vec_respects_isize_hint_without_doubling() {
    let mut direct = None;
    let margin = replay::LIN_OUT_MARGIN + 1;
    let cases: Vec<(&str, Vec<u8>, u8)> = vec![
        ("empty", Vec::new(), 6),
        ("hello", b"hello".to_vec(), 6),
        ("exact_64k_huff", Rng(51).text(65_536), 6),
        ("non_multiple_260k_huff", Rng(52).text(260_123), 6),
        ("stored_200k", Rng(53).bytes(200_000), 0),
    ];
    for (name, raw, level) in cases {
        let gz = member(&raw, level);
        let out = decode_direct_vec(&pad(&gz), gz.len(), &mut direct).unwrap();
        assert_eq!(out, raw, "{name}: output mismatch");
        assert!(
            out.capacity() <= raw.len() + margin + 64,
            "{name}: capacity {} exceeded exact hint {} + margin",
            out.capacity(),
            raw.len() + margin
        );
    }
}

/// C1 invariant: `replay()` writes every byte in `0..out_len` before reading or hashing it, so
/// pre-existing stale bytes in a recycled output buffer cannot affect output bytes or CRC-32.
#[test]
fn replay_is_independent_of_stale_output_bytes() {
    let raw = Rng(61).text(250_000);
    let gz = member(&raw, 6);
    let padded = pad(&gz);
    let body = gzip::parse_header(&gz, 0).unwrap();
    let mut dec = tokens::TokenDecoder::new();
    let mut ring = tokens::RingLinear::new();
    let mut tok = replay::TokenStream::default();
    let mut phi = Box::new([0u16; WINDOW]);
    dec.start(
        &padded,
        body as u64 * 8,
        (gz.len() - 8) as u64 * 8,
        &mut tok,
        &mut ring,
        &mut phi,
    )
    .unwrap();
    tok.finalize_cmds().unwrap();
    let win = [0u8; WINDOW];
    let mut clean = vec![0u8; tok.out_len];
    let crc_clean = replay::replay(&tok, &win, 0, &mut clean).unwrap();
    for poison in [0xA5u8, 0xFF, 0x5A] {
        let mut dirty = vec![poison; tok.out_len + 1024];
        let crc_dirty = replay::replay(&tok, &win, 0, &mut dirty[..tok.out_len]).unwrap();
        assert_eq!(crc_dirty, crc_clean, "poison {poison:#x}: CRC diverged");
        assert_eq!(
            &dirty[..tok.out_len],
            &raw[..],
            "poison {poison:#x}: bytes diverged"
        );
        assert!(
            dirty[tok.out_len..].iter().all(|&b| b == poison),
            "poison {poison:#x}: replay wrote past out_len"
        );
    }
}

/// C3 invariant: recycling poisoned `Box<[u8; WINDOW]>` across short and long chunks leaves only
/// the valid suffix `[WINDOW - hist..WINDOW]` observable.
#[test]
fn carry_pass_recycles_poisoned_windows_soundly() {
    let raw = Rng(73).text(200_000);
    let gz = member(&raw, 6);
    let padded = pad(&gz);
    let body = gzip::parse_header(&gz, 0).unwrap();
    let mut carry = Carry::new(body);
    let mut dec = tokens::TokenDecoder::new();
    let mut ring = tokens::RingLinear::new();
    let mut tok = replay::TokenStream::default();
    let mut phi = Box::new([0u16; WINDOW]);
    // Decode a short first chunk (< WINDOW output bytes), then the rest.
    dec.start(
        &padded,
        body as u64 * 8,
        (body + 2_000) as u64 * 8,
        &mut tok,
        &mut ring,
        &mut phi,
    )
    .unwrap();
    tok.finalize_cmds().unwrap();
    let poisoned_spare: Box<[u8; WINDOW]> = vec![0xA5u8; WINDOW].try_into().unwrap();
    let (w0, h0) = carry.pass(&phi, &tok, Some(poisoned_spare));
    assert_eq!(h0, 0);
    let mut out = vec![0x5Au8; tok.out_len];
    let crc0 = replay::replay(&tok, &w0, h0, &mut out).unwrap();
    carry.checksum(crc0, tok.out_len);
    let mut all = out;

    let end0 = tok.end_bitpos;
    if !tok.finished {
        dec.start(
            &padded,
            end0,
            (gz.len() - 8) as u64 * 8,
            &mut tok,
            &mut ring,
            &mut phi,
        )
        .unwrap();
        tok.finalize_cmds().unwrap();
        let poisoned_spare2: Box<[u8; WINDOW]> = vec![0x3Cu8; WINDOW].try_into().unwrap();
        let (w1, h1) = carry.pass(&phi, &tok, Some(poisoned_spare2));
        let mut out1 = vec![0xC3u8; tok.out_len];
        let crc1 = replay::replay(&tok, &w1, h1, &mut out1).unwrap();
        carry.checksum(crc1, tok.out_len);
        all.extend_from_slice(&out1);
    }
    assert_eq!(all, raw);
    assert_eq!(carry.crc.finalize(), crc32fast::hash(&raw));
}

#[derive(Default)]
struct TestBitWriter {
    out: Vec<u8>,
    buf: u64,
    bits: u32,
}

impl TestBitWriter {
    fn put(&mut self, val: u64, n: u32) {
        self.buf |= (val & ((1u64 << n) - 1)) << self.bits;
        self.bits += n;
        while self.bits >= 8 {
            self.out.push(self.buf as u8);
            self.buf >>= 8;
            self.bits -= 8;
        }
    }

    fn align(&mut self) {
        if self.bits > 0 {
            self.out.push(self.buf as u8);
            self.buf = 0;
            self.bits = 0;
        }
    }

    fn stored(&mut self, data: &[u8], bfinal: bool) {
        self.put(u64::from(bfinal), 3);
        self.align();
        let n = data.len() as u16;
        self.out.extend_from_slice(&n.to_le_bytes());
        self.out.extend_from_slice(&(!n).to_le_bytes());
        self.out.extend_from_slice(data);
    }

    fn finish(mut self) -> Vec<u8> {
        self.align();
        self.out
    }
}

/// Coalesced `decode_direct_to` must bound sink writes across sync flushes (empty stored blocks),
/// non-empty stored blocks (small and 65,535 B), and concatenated small members without growing
/// `DirectScratch::buf` past `WINDOW + DIRECT_STRIPE + LIN_OUT_MARGIN`.
#[test]
fn direct_coalesces_sync_flushes_stored_blocks_and_concatenated_members() {
    struct CountingSink {
        out: Vec<u8>,
        writes: Vec<usize>,
    }
    impl std::io::Write for CountingSink {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.writes.push(buf.len());
            self.out.extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let mut direct = None;
    let stripe = 128 << 10;

    // 1. 4,000 fixed-Huffman blocks each followed by an empty stored block (Z_SYNC_FLUSH pattern)
    let mut bw = TestBitWriter::default();
    let mut sync_raw = Vec::new();
    for i in 0..4_000usize {
        // BFINAL=0, BTYPE=1 (fixed Huffman) emitting ~40 ASCII literals then EOB
        bw.put(1 << 1, 3);
        let line = format!("line={i:06} status=ok payload=abcd1234\n");
        for &ch in line.as_bytes() {
            // Fixed Huffman: 0..=143 -> 8-bit codes 00110000..10111111, MSB-first
            let code = (ch as u64 + 0x30).reverse_bits() >> 56;
            bw.put(code, 8);
        }
        bw.put(0, 7); // EOB (256)
        bw.stored(b"", false); // Z_SYNC_FLUSH empty stored block
        sync_raw.extend_from_slice(line.as_bytes());
    }
    bw.stored(b"", true);
    let sync_gz = wrap(&bw.finish(), &sync_raw);

    let mut sink = CountingSink {
        out: Vec::new(),
        writes: Vec::new(),
    };
    let n = decode_direct_to(&pad(&sync_gz), sync_gz.len(), &mut sink, &mut direct).unwrap();
    assert_eq!(n as usize, sync_raw.len());
    assert_eq!(sink.out, sync_raw);
    assert!(
        sink.writes.len() <= sync_raw.len() / stripe + 2,
        "sync-flushed writes not coalesced: {}",
        sink.writes.len()
    );
    assert!(
        sink.writes[..sink.writes.len() - 1]
            .iter()
            .all(|&w| w >= stripe),
        "non-final write smaller than stripe: {:?}",
        sink.writes
    );

    // 2. 2,000 small non-empty stored blocks (128 B each) + 6 max-size stored blocks (65,535 B each)
    let mut bw2 = TestBitWriter::default();
    let mut stored_raw = Vec::new();
    let mut rng = Rng(81);
    for _ in 0..2_000 {
        let blk = rng.bytes(128);
        bw2.stored(&blk, false);
        stored_raw.extend_from_slice(&blk);
    }
    for i in 0..6 {
        let blk = rng.bytes(65_535);
        bw2.stored(&blk, i == 5);
        stored_raw.extend_from_slice(&blk);
    }
    let stored_gz = wrap(&bw2.finish(), &stored_raw);
    let mut sink2 = CountingSink {
        out: Vec::new(),
        writes: Vec::new(),
    };
    decode_direct_to(&pad(&stored_gz), stored_gz.len(), &mut sink2, &mut direct).unwrap();
    assert_eq!(sink2.out, stored_raw);
    assert!(
        sink2.writes.len() <= stored_raw.len() / stripe + 2,
        "stored-block writes not coalesced: {}",
        sink2.writes.len()
    );
    assert!(
        sink2.writes[..sink2.writes.len() - 1]
            .iter()
            .all(|&w| w >= stripe),
        "non-final stored write smaller than stripe: {:?}",
        sink2.writes
    );

    // 3. 1,000 concatenated tiny gzip members (256 B each)
    let mut concat_gz = Vec::new();
    let mut concat_raw = Vec::new();
    for i in 0..1_000usize {
        let p = format!("member={i:04} {}", "x".repeat(244));
        let bytes = p.as_bytes();
        concat_raw.extend_from_slice(bytes);
        concat_gz.extend_from_slice(&member(bytes, 6));
    }
    let mut sink3 = CountingSink {
        out: Vec::new(),
        writes: Vec::new(),
    };
    decode_direct_to(&pad(&concat_gz), concat_gz.len(), &mut sink3, &mut direct).unwrap();
    assert_eq!(sink3.out, concat_raw);
    assert!(
        sink3.writes.len() <= concat_raw.len() / stripe + 2,
        "concatenated member writes not coalesced: {}",
        sink3.writes.len()
    );
    assert!(
        sink3.writes[..sink3.writes.len() - 1]
            .iter()
            .all(|&w| w >= stripe),
        "non-final concat write smaller than stripe: {:?}",
        sink3.writes
    );
}

/// Cross-member coalescing FAULT-1 boundary: Member 0 ends 50 bytes shy of `safe_limit` (no flush),
/// Member 1 emits 60 literals crossing `safe_limit` (triggering mid-member rewind with
/// `member_out = 60 < WINDOW`). After rewind, `dist = 60` must read Member 1's first byte, while
/// `dist = 61` must be rejected rather than reading Member 0's bytes.
#[test]
fn direct_coalesced_cross_member_rewind_enforces_member_local_history() {
    let m0_raw = vec![b'M'; (128 << 10) - 50];
    let m0_gz = member(&m0_raw, 6);

    // Helper: build a member emitting 60 distinct literals followed by a fixed-Huffman match of
    // length 3 at `dist` (where `dist` uses fixed 5-bit distance code + extra bits).
    let build_m1 = |dist: usize| -> (Vec<u8>, Vec<u8>) {
        let mut bw = TestBitWriter::default();
        bw.put(1 | (1 << 1), 3); // BFINAL=1, BTYPE=1 (fixed Huffman)
        let mut raw = Vec::new();
        for k in 0..60u8 {
            let ch = b'a' + (k % 26);
            let code = (ch as u64 + 0x30).reverse_bits() >> 56;
            bw.put(code, 8);
            raw.push(ch);
        }
        // Length 3 is fixed symbol 257 -> 7-bit code 0000001 (MSB-first -> reversed = 1<<6 = 0x40)
        bw.put(1u64.reverse_bits() >> 57, 7);
        // Distance symbol 11 = base 49, 4 extra bits -> dist 49..=64
        assert!((49..=64).contains(&dist));
        let dsym = 11u64;
        bw.put(dsym.reverse_bits() >> 59, 5);
        bw.put((dist - 49) as u64, 4);
        bw.put(0, 7); // EOB
        if dist <= raw.len() {
            for _ in 0..3 {
                let b = raw[raw.len() - dist];
                raw.push(b);
            }
        } else {
            // Fabricate expected bytes as if it had leaked 'M' so CRC/ISIZE would even match!
            raw.extend_from_slice(&[b'M', raw[0], raw[1]]);
        }
        (wrap(&bw.finish(), &raw), raw)
    };

    let mut direct = None;
    // Valid dist = 60 across the mid-member rewind must succeed
    let (m1_ok_gz, m1_ok_raw) = build_m1(60);
    let ok_combined = [&m0_gz[..], &m1_ok_gz[..]].concat();
    let ok_expected = [&m0_raw[..], &m1_ok_raw[..]].concat();
    let mut out = Vec::new();
    decode_direct_to(&pad(&ok_combined), ok_combined.len(), &mut out, &mut direct).unwrap();
    assert_eq!(out, ok_expected);

    // Hostile dist = 61 (reaching 1 byte into Member 0) must be rejected!
    let (m1_bad_gz, _) = build_m1(61);
    let bad_combined = [&m0_gz[..], &m1_bad_gz[..]].concat();
    let mut bad_out = Vec::new();
    let err = decode_direct_to(
        &pad(&bad_combined),
        bad_combined.len(),
        &mut bad_out,
        &mut direct,
    )
    .unwrap_err();
    assert_eq!(err, "distance too far back");
}

/// Trailer verification must run before flushing the final tail so small damaged files and small
/// valid+damaged concatenated inputs do not leak corrupt tail bytes to `sink`.
#[test]
fn direct_verifies_trailer_before_flushing_small_damaged_output() {
    let raw = vec![b'Z'; 1024];
    let mut bad = member(&raw, 6);
    let n = bad.len();
    bad[n - 6] ^= 0xff; // corrupt CRC

    let mut direct = None;
    let mut leaked = Vec::new();
    assert!(decode_direct_to(&pad(&bad), bad.len(), &mut leaked, &mut direct).is_err());
    assert!(
        leaked.is_empty(),
        "small damaged member leaked {} bytes",
        leaked.len()
    );

    // Concatenated: 256 B valid member + 256 B bad-CRC member (< 128 KiB total) -> 0 bytes leaked
    let m0 = member(&vec![b'A'; 256], 6);
    let mut m1 = member(&vec![b'B'; 256], 6);
    let m1n = m1.len();
    m1[m1n - 5] ^= 0xff;
    let combined = [&m0[..], &m1[..]].concat();
    let mut leaked2 = Vec::new();
    assert!(decode_direct_to(&pad(&combined), combined.len(), &mut leaked2, &mut direct).is_err());
    assert!(
        leaked2.is_empty(),
        "small concat with bad tail member leaked {} bytes",
        leaked2.len()
    );

    // Reusing `DirectScratch` after error produces exact output with zero stale bytes
    let good = member(b"clean recovery after error", 6);
    let mut out = Vec::new();
    decode_direct_to(&pad(&good), good.len(), &mut out, &mut direct).unwrap();
    assert_eq!(out, b"clean recovery after error");
}

/// Check both fast copies against the LZ recurrence for every legal match,
/// including reads into earlier groups of the same match and the final 258.
#[test]
fn every_match_geometry_in_the_fixed_span() {
    fn check<T: Copy + Eq, const W: usize>(history: Vec<T>, poison: T) {
        let mut buf = history.clone();
        let o = buf.len();
        buf.resize(o + 288, poison);
        let mut expected = [poison; 258];
        for dist in 1..=WINDOW {
            for (i, v) in expected.iter_mut().enumerate() {
                *v = history[o - dist + i % dist];
            }
            for len in 3..=258 {
                buf[o..].fill(poison);
                replay::copy_groups::<T, W>(&mut buf, o, len, dist);
                assert!(buf[o..o + len] == expected[..len], "W={W} d={dist} n={len}");
            }
            assert!(buf[..o] == history);
        }
    }
    check::<u8, 32>(Rng(451).bytes(WINDOW + 7), 0xa5);
    let symbols = (0..WINDOW).map(|i| 256 + i as u16).collect();
    check::<u16, 16>(symbols, u16::MAX);
}

/// Cover every concrete symbol, both ends of the marker range and a short
/// history in which the dead prefix must remain untouched.
#[test]
fn window_select_is_exact_at_both_boundaries() {
    let prev = std::array::from_fn(|i| ((i ^ (i >> 8)) as u8).wrapping_mul(71));
    let mut phi = std::array::from_fn(|i| 256 + i as u16);
    let mut next = [0; WINDOW];
    assert_eq!(
        replay::resolve_phi_valid(&phi, &prev, WINDOW, 0, &mut next),
        WINDOW
    );
    assert_eq!(prev, next);
    for (i, v) in phi[..256].iter_mut().enumerate() {
        *v = i as u16;
    }
    replay::resolve_phi_valid(&phi, &prev, WINDOW, WINDOW, &mut next);
    for i in 0..WINDOW {
        assert_eq!(next[i], if i < 256 { i as u8 } else { prev[i] });
    }
    next.fill(0xa5);
    phi[..WINDOW - 2].fill(u16::MAX);
    phi[WINDOW - 2] = 256 + (WINDOW - 1) as u16;
    phi[WINDOW - 1] = 0;
    assert_eq!(replay::resolve_phi_valid(&phi, &prev, 1, 1, &mut next), 2);
    assert!(next[..WINDOW - 2].iter().all(|&v| v == 0xa5));
    assert_eq!(next[WINDOW - 2..], [prev[WINDOW - 1], 0]);
}

#[test]
fn hybrid_multi_wave_stream_and_fresh_exact() {
    let raw1 = Rng(901).text(1_200_000);
    let raw2 = Rng(902).text(500_000);
    let mut multi_gz = member(&raw1, 6);
    multi_gz.extend_from_slice(&member(&raw2, 6));
    let mut multi_raw = raw1.clone();
    multi_raw.extend_from_slice(&raw2);
    let padded_single = pad(&member(&raw1, 6));
    let single_len = padded_single.len() - PAD;
    let padded_multi = pad(&multi_gz);

    let mut scratch = Scratch::default();
    for chunk in [32_768usize, 65_536] {
        // Streaming hybrid (`threads == 2`).
        let mut out = Vec::new();
        decode_stream(
            &padded_single,
            single_len,
            2,
            chunk,
            4,
            &mut out,
            &mut scratch,
            false,
        )
        .unwrap();
        assert_eq!(out, raw1);
        out.clear();
        decode_stream(
            &padded_multi,
            multi_gz.len(),
            2,
            chunk,
            4,
            &mut out,
            &mut scratch,
            false,
        )
        .unwrap();
        assert_eq!(out, multi_raw);

        // Fresh hybrid (`threads in 2..=3`).
        for threads in [2usize, 3] {
            let got = fresh::decode_fresh(
                &padded_single,
                single_len,
                threads,
                chunk,
                threads + 2,
                &mut scratch,
                false,
            )
            .unwrap();
            assert_eq!(got, raw1, "fresh single t={threads} chunk={chunk}");
            let got_m = fresh::decode_fresh(
                &padded_multi,
                multi_gz.len(),
                threads,
                chunk,
                threads + 2,
                &mut scratch,
                false,
            )
            .unwrap();
            assert_eq!(got_m, multi_raw, "fresh multi t={threads} chunk={chunk}");
        }
    }
}

#[test]
fn hybrid_fp_recovery_across_direct_and_spec_boundary() {
    // High-entropy random payload with embedded fake dynamic headers triggers false-positive
    // splits inside both Direct-Front and speculative waves.
    let mut raw = Rng(911).bytes(450_000);
    // Insert repeated structured regions so deflate mixes stored and dynamic blocks.
    for off in (0..raw.len()).step_by(90_000) {
        let end = (off + 20_000).min(raw.len());
        raw[off..end].fill((off / 90_000) as u8);
    }
    let gz = member(&raw, 6);
    let padded = pad(&gz);
    let mut scratch = Scratch::default();
    let chunk = 32_768;

    let mut out = Vec::new();
    decode_stream(
        &padded,
        gz.len(),
        2,
        chunk,
        4,
        &mut out,
        &mut scratch,
        false,
    )
    .unwrap();
    assert_eq!(out, raw);

    for threads in [2usize, 3] {
        let got = fresh::decode_fresh(
            &padded,
            gz.len(),
            threads,
            chunk,
            threads + 2,
            &mut scratch,
            false,
        )
        .unwrap();
        assert_eq!(got, raw, "fresh fp t={threads}");
    }
}

#[test]
fn hybrid_fresh_isize_underestimate_spills_exact() {
    // A tiny first member sets an initial output buffer hint far smaller than the following
    // multi-wave members, forcing `pipeline_fresh_hybrid` to spill and stitch in order.
    let mut m1 = Rng(921).text(400_000);
    let m2 = Rng(922).text(900_000);
    let tiny = b"head".to_vec();
    let mut gz = member(&tiny, 6);
    gz.extend_from_slice(&member(&m1, 6));
    gz.extend_from_slice(&member(&m2, 6));
    let mut expected = tiny;
    expected.append(&mut m1);
    expected.extend_from_slice(&m2);

    let padded = pad(&gz);
    let mut scratch = Scratch::default();
    for threads in [2usize, 3] {
        for chunk in [32_768usize, 65_536] {
            let got = fresh::decode_fresh(
                &padded,
                gz.len(),
                threads,
                chunk,
                threads + 2,
                &mut scratch,
                false,
            )
            .unwrap();
            assert_eq!(got, expected, "fresh spill t={threads} chunk={chunk}");
        }
    }
}
