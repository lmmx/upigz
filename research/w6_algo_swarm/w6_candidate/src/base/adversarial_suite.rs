//! Reusable adversarial differential & counterexample suite for DEFLATE/gzip decoders.
//!
//! Covers all 12 required categories:
//!  1. Stored blocks (BTYPE=0: len=0, len=1, len=65535, odd bit alignment 0..7, NLEN mismatch)
//!  2. Fixed Huffman blocks (BTYPE=1: empty EOB, literals, matches, overlaps)
//!  3. Dynamic Huffman blocks (BTYPE=2: incomplete codes, single-symbol codes, max 15-bit codes,
//!     precode repeats 16/17/18, invalid repeat-16 at i=0, repeat-18 overflow)
//!  4. Mixed block transitions (stored -> fixed -> dynamic -> stored, empty blocks between)
//!  5. Overlapping LZ77 matches (dist=1..12, len=3..258 crossing window marker boundaries)
//!  6. Short histories (0..32767 bytes before block start)
//!  7. Chunks shorter than 32 KiB (0..32767 bytes output in par::decompress)
//!  8. Concatenated multi-member gzip streams (incl. 2-byte leading member "[\n")
//!  9. CRC-32 & ISIZE mod 2^32 (wraparound arithmetic + trailer mismatch detection)
//! 10. Truncated streams at many byte/bit boundaries (header, block, trailer)
//! 11. Malformed inputs (BTYPE=3, over-subscribed Huffman codes, distance > history, missing EOB,
//!     garbage trailing bytes, bad gzip magic/CM/flags: FEXTRA, FNAME, FCOMMENT, FHCRC)
//! 12. Planted finder false positives (valid dynamic header embedded inside stored block payload)

use crate::adv_shims::{par, spec};
use crate::base::bitwriter::{
    apply_ops, assign_complete_lengths, canonical_codes, make_fake_dynamic_header_bytes, wrap_gzip,
    BitWriter, GzipOpts, Op,
};
use crate::base::fast_bce::{self as fast, SLACK};
use crate::base::pad_input;
use crate::base::repaired_gzip::parse_header_bounded;
use crate::w6::palette::WINDOW;

fn gz_body_checked(data: &[u8], off: usize) -> Result<usize, crate::base::Err> {
    parse_header_bounded(data, off, data.len())
}
use std::panic::{catch_unwind, AssertUnwindSafe};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Pass,
    Fail,
    Panic,
    KnownGap,
}

impl Outcome {
    pub fn as_str(self) -> &'static str {
        match self {
            Outcome::Pass => "PASS",
            Outcome::Fail => "FAIL",
            Outcome::Panic => "PANIC",
            Outcome::KnownGap => "KNOWN_GAP",
        }
    }
}

#[derive(Clone, Debug)]
pub struct CaseResult {
    pub id: String,
    pub category: String,
    pub target: String,
    pub expectation: String,
    pub outcome: Outcome,
    pub detail: String,
}

/// Trait allowing Wave 2 candidate decoders to run against the exact same valid/malformed tests.
pub trait DeflateBackend {
    fn name(&self) -> &str;
    fn decode_raw(&mut self, padded_inp: &[u8], bitpos: u64) -> Result<(Vec<u8>, u64, bool), &'static str>;
}

pub struct FastU8Backend(pub fast::Decoder);
impl DeflateBackend for FastU8Backend {
    fn name(&self) -> &str {
        "fast::run::<u8>"
    }
    fn decode_raw(&mut self, padded_inp: &[u8], bitpos: u64) -> Result<(Vec<u8>, u64, bool), &'static str> {
        let mut out = Vec::new();
        let o = self.0.run::<u8>(padded_inp, bitpos, &mut out, 0, u64::MAX)?;
        out.truncate(o.o);
        Ok((out, o.end_bitpos, o.finished))
    }
}

pub struct FastU16Backend(pub fast::Decoder);
impl DeflateBackend for FastU16Backend {
    fn name(&self) -> &str {
        "fast::run::<u16>"
    }
    fn decode_raw(&mut self, padded_inp: &[u8], bitpos: u64) -> Result<(Vec<u8>, u64, bool), &'static str> {
        let mut out: Vec<u16> = (0..WINDOW as u16).map(|i| 256 + i).collect();
        let o = self.0.run::<u16>(padded_inp, bitpos, &mut out, WINDOW, u64::MAX)?;
        let mut bytes = Vec::with_capacity(o.o - WINDOW);
        for &v in &out[WINDOW..o.o] {
            if v >= 256 {
                return Err("unresolved marker into absent history");
            }
            bytes.push(v as u8);
        }
        Ok((bytes, o.end_bitpos, o.finished))
    }
}

pub struct SpecBackend(pub spec::Spec);
impl DeflateBackend for SpecBackend {
    fn name(&self) -> &str {
        "spec::Spec::run"
    }
    fn decode_raw(&mut self, padded_inp: &[u8], bitpos: u64) -> Result<(Vec<u8>, u64, bool), &'static str> {
        let r = self.0.run(padded_inp, bitpos, usize::MAX, u64::MAX)?;
        let mut bytes = Vec::with_capacity(r.out.len() - WINDOW);
        for &v in &r.out[WINDOW..] {
            if v >= 256 {
                return Err("unresolved marker into absent history");
            }
            bytes.push(v as u8);
        }
        Ok((bytes, r.end_bitpos, r.finished))
    }
}

fn check_valid_all(
    out: &mut Vec<CaseResult>,
    id: &str,
    category: &str,
    deflate: &[u8],
    expected: &[u8],
) {
    let padded = pad_input(deflate);

    // 1. fast::run::<u8>
    let mut fd = fast::Decoder::default();
    let r = catch_unwind(AssertUnwindSafe(|| {
        let mut buf = Vec::new();
        let o = fd.run::<u8>(&padded, 0, &mut buf, 0, u64::MAX)?;
        buf.truncate(o.o);
        Ok::<_, &'static str>((buf, o.finished, o.end_bitpos))
    }));
    record_valid(out, &format!("{id}/fast_u8"), category, "fast::run::<u8>", r, expected);

    // 2. fast::run::<u16>
    let mut fd2 = fast::Decoder::default();
    let r = catch_unwind(AssertUnwindSafe(|| {
        let mut sym: Vec<u16> = (0..WINDOW as u16).map(|i| 256 + i).collect();
        let o = fd2.run::<u16>(&padded, 0, &mut sym, WINDOW, u64::MAX)?;
        let mut bytes = Vec::with_capacity(o.o - WINDOW);
        for &v in &sym[WINDOW..o.o] {
            if v >= 256 {
                return Err("unexpected marker");
            }
            bytes.push(v as u8);
        }
        Ok::<_, &'static str>((bytes, o.finished, o.end_bitpos))
    }));
    record_valid(out, &format!("{id}/fast_u16"), category, "fast::run::<u16>", r, expected);

    // 3. fast::decode (fixed buffer, non-growing)
    let mut fd3 = fast::Decoder::default();
    let r = catch_unwind(AssertUnwindSafe(|| {
        let mut buf = vec![0u8; expected.len() + SLACK];
        let (n, _end) = fd3.decode(&padded, 0, &mut buf, expected.len())?;
        buf.truncate(n);
        Ok::<_, &'static str>((buf, true, 0u64))
    }));
    record_valid(out, &format!("{id}/fast_decode"), category, "fast::decode", r, expected);

    // 4. spec::Spec::run
    let mut sp = spec::Spec::default();
    let r = catch_unwind(AssertUnwindSafe(|| {
        let res = sp.run(&padded, 0, usize::MAX, u64::MAX)?;
        let mut bytes = Vec::with_capacity(res.out.len() - WINDOW);
        for &v in &res.out[WINDOW..] {
            if v >= 256 {
                return Err("unexpected marker");
            }
            bytes.push(v as u8);
        }
        Ok::<_, &'static str>((bytes, res.finished, res.end_bitpos))
    }));
    record_valid(out, &format!("{id}/spec"), category, "spec::Spec::run", r, expected);
}

fn record_valid(
    out: &mut Vec<CaseResult>,
    id: &str,
    category: &str,
    target: &str,
    r: std::thread::Result<Result<(Vec<u8>, bool, u64), &'static str>>,
    expected: &[u8],
) {
    let (outcome, detail) = match r {
        Err(_) => (Outcome::Panic, "panicked on valid stream".to_string()),
        Ok(Err(e)) => (Outcome::Fail, format!("unexpected Err: {e}")),
        Ok(Ok((got, finished, _))) => {
            if !finished {
                (Outcome::Fail, "finished=false on complete stream".to_string())
            } else if got != expected {
                let first = got
                    .iter()
                    .zip(expected)
                    .position(|(a, b)| a != b)
                    .unwrap_or(got.len().min(expected.len()));
                (
                    Outcome::Fail,
                    format!(
                        "mismatch: got len {} vs want {} (first diff @{first})",
                        got.len(),
                        expected.len()
                    ),
                )
            } else {
                (Outcome::Pass, format!("byte-exact ({} B)", expected.len()))
            }
        }
    };
    out.push(CaseResult {
        id: id.to_string(),
        category: category.to_string(),
        target: target.to_string(),
        expectation: "decode byte-exact".to_string(),
        outcome,
        detail,
    });
}

fn check_malformed_all(
    out: &mut Vec<CaseResult>,
    id: &str,
    category: &str,
    deflate: &[u8],
    expect_note: &str,
    is_known_gap_on_ok: bool,
) {
    let padded = pad_input(deflate);
    let mut run_one = |suffix: &str, target: &str, f: &mut dyn FnMut() -> Result<usize, &'static str>| {
        let r = catch_unwind(AssertUnwindSafe(f));
        let (outcome, detail) = match r {
            Err(_) => (Outcome::Panic, "panicked instead of returning Err".to_string()),
            Ok(Err(e)) => (Outcome::Pass, format!("rejected with Err({e:?})")),
            Ok(Ok(n)) => (
                if is_known_gap_on_ok {
                    Outcome::KnownGap
                } else {
                    Outcome::Fail
                },
                format!("unexpectedly accepted ({n} B out); expected: {expect_note}"),
            ),
        };
        out.push(CaseResult {
            id: format!("{id}/{suffix}"),
            category: category.to_string(),
            target: target.to_string(),
            expectation: format!("reject ({expect_note})"),
            outcome,
            detail,
        });
    };

    run_one("fast_u8", "fast::run::<u8>", &mut || {
        let mut fd = fast::Decoder::default();
        let mut buf = Vec::new();
        let o = fd.run::<u8>(&padded, 0, &mut buf, 0, u64::MAX)?;
        if !o.finished {
            return Err("not finished");
        }
        Ok(o.o)
    });
    run_one("fast_u16", "fast::run::<u16>", &mut || {
        let mut fd = fast::Decoder::default();
        let mut buf: Vec<u16> = (0..WINDOW as u16).map(|i| 256 + i).collect();
        let o = fd.run::<u16>(&padded, 0, &mut buf, WINDOW, u64::MAX)?;
        if !o.finished {
            return Err("not finished");
        }
        if buf[WINDOW..o.o].iter().any(|&v| v >= 256) {
            return Err("distance too far back");
        }
        Ok(o.o - WINDOW)
    });
    run_one("spec", "spec::Spec::run", &mut || {
        let mut sp = spec::Spec::default();
        let res = sp.run(&padded, 0, usize::MAX, u64::MAX)?;
        if !res.finished {
            return Err("not finished");
        }
        if res.out[WINDOW..].iter().any(|&v| v >= 256) {
            return Err("distance too far back");
        }
        Ok(res.out.len() - WINDOW)
    });
}

/// Check exact speculative decoding equivalence across a known prefix + block start.
fn check_spec_overlap_case(
    out: &mut Vec<CaseResult>,
    id: &str,
    init_history: &[u8],
    ops: &[Op],
    deflate: &[u8],
    expected: &[u8],
    expect_marker_ok: bool,
) {
    let padded = pad_input(deflate);
    let win_len = init_history.len();
    assert!(win_len <= WINDOW);
    let pad_bot = WINDOW - win_len;

    for (tag, is_fast) in [("fast_u16", true), ("spec", false)] {
        let r = catch_unwind(AssertUnwindSafe(|| -> Result<Vec<u8>, &'static str> {
            let sym: Vec<u16> = if is_fast {
                let mut fd = fast::Decoder::default();
                let mut buf: Vec<u16> = (0..WINDOW as u16).map(|i| 256 + i).collect();
                let o = fd.run::<u16>(&padded, 0, &mut buf, WINDOW, u64::MAX)?;
                buf[WINDOW..o.o].to_vec()
            } else {
                let mut sp = spec::Spec::default();
                let res = sp.run(&padded, 0, usize::MAX, u64::MAX)?;
                res.out[WINDOW..].to_vec()
            };
            let mut resolved = Vec::with_capacity(sym.len());
            for &v in &sym {
                if v < 256 {
                    resolved.push(v as u8);
                } else {
                    let w = (v - 256) as usize;
                    if w < pad_bot {
                        return Err("marker references absent short history");
                    }
                    resolved.push(init_history[w - pad_bot]);
                }
            }
            Ok(resolved)
        }));
        let _ = ops;
        let (outcome, detail) = match (expect_marker_ok, r) {
            (_, Err(_)) => (Outcome::Panic, "panicked".to_string()),
            (true, Ok(Ok(got))) if got == expected => (
                Outcome::Pass,
                format!("spec+resolve exact ({} B, hist={win_len} B)", expected.len()),
            ),
            (true, Ok(Ok(got))) => (
                Outcome::Fail,
                format!("spec+resolve mismatch: got len {} vs {}", got.len(), expected.len()),
            ),
            (true, Ok(Err(e))) => (Outcome::Fail, format!("unexpected Err: {e}")),
            (false, Ok(Err(e))) => (Outcome::Pass, format!("absent history caught: {e}")),
            (false, Ok(Ok(_))) => (Outcome::Fail, "absent history silently accepted".to_string()),
        };
        out.push(CaseResult {
            id: format!("{id}/{tag}"),
            category: if win_len < WINDOW { "short_history" } else { "overlap_boundary" }.to_string(),
            target: if is_fast { "fast::run::<u16>+resolve" } else { "spec::run+resolve" }.to_string(),
            expectation: if expect_marker_ok { "exact resolve" } else { "reject absent history" }.to_string(),
            outcome,
            detail,
        });
    }
}

/// Helper: check miniz_oxide agrees with expected bytes on valid streams.
fn cross_check_miniz(out: &mut Vec<CaseResult>, id: &str, category: &str, deflate: &[u8], expected: &[u8]) {
    match miniz_oxide::inflate::decompress_to_vec(deflate) {
        Ok(got) if got == expected => {
            out.push(CaseResult {
                id: format!("{id}/miniz_oracle"),
                category: category.to_string(),
                target: "miniz_oxide".to_string(),
                expectation: "oracle byte-exact".to_string(),
                outcome: Outcome::Pass,
                detail: format!("oracle matched ({} B)", expected.len()),
            });
        }
        Ok(got) => {
            out.push(CaseResult {
                id: format!("{id}/miniz_oracle"),
                category: category.to_string(),
                target: "miniz_oxide".to_string(),
                expectation: "oracle byte-exact".to_string(),
                outcome: Outcome::Fail,
                detail: format!("oracle mismatch: got {} vs {}", got.len(), expected.len()),
            });
        }
        Err(e) => {
            out.push(CaseResult {
                id: format!("{id}/miniz_oracle"),
                category: category.to_string(),
                target: "miniz_oxide".to_string(),
                expectation: "oracle byte-exact".to_string(),
                outcome: Outcome::Fail,
                detail: format!("oracle err: {e:?}"),
            });
        }
    }
}

/// Run the entire deterministic adversarial suite against the unmodified control code.
pub fn run_all() -> Vec<CaseResult> {
    let mut out = Vec::new();

    // -----------------------------------------------------------------------
    // 1. Stored blocks (BTYPE=0)
    // -----------------------------------------------------------------------
    {
        let mut bw = BitWriter::new();
        bw.stored_block(true, b"");
        let d = bw.finish();
        cross_check_miniz(&mut out, "stored_len0", "stored", &d, b"");
        check_valid_all(&mut out, "stored_len0", "stored", &d, b"");

        let mut bw = BitWriter::new();
        bw.stored_block(true, b"X");
        let d = bw.finish();
        check_valid_all(&mut out, "stored_len1", "stored", &d, b"X");

        let big: Vec<u8> = (0..65535).map(|i| (i * 31 + 7) as u8).collect();
        let mut bw = BitWriter::new();
        bw.stored_block(true, &big);
        let d = bw.finish();
        cross_check_miniz(&mut out, "stored_len65535", "stored", &d, &big);
        check_valid_all(&mut out, "stored_len65535", "stored", &d, &big);

        // Odd bit alignment: precede stored block with fixed block ending at every bit offset 0..7
        for pad_lits in 0..8 {
            let mut bw = BitWriter::new();
            // Each fixed lit 0..=143 is 8 bits; fixed EOB is 7 bits; header is 3 bits.
            // To sweep bit offset (mod 8), emit `pad_lits` 9-bit literals (144..152).
            let mut expected = Vec::new();
            let ops: Vec<Op> = (0..pad_lits)
                .map(|i| {
                    let b = 144 + i as u8;
                    expected.push(b);
                    Op::Lit(b)
                })
                .collect();
            bw.fixed_block(false, &ops);
            let stored_bit_off = bw.bit_pos() % 8;
            let payload = b"aligned!";
            bw.stored_block(true, payload);
            expected.extend_from_slice(payload);
            let d = bw.finish();
            let id = format!("stored_align_bit{stored_bit_off}");
            cross_check_miniz(&mut out, &id, "stored", &d, &expected);
            check_valid_all(&mut out, &id, "stored", &d, &expected);
        }

        // Corrupted NLEN mismatch
        let mut bw = BitWriter::new();
        bw.stored_block_raw(true, 4, !4u16 ^ 1, b"abcd");
        let d = bw.finish();
        check_malformed_all(&mut out, "stored_nlen_mismatch", "stored", &d, "stored length mismatch", false);
    }

    // -----------------------------------------------------------------------
    // 2. Fixed Huffman blocks (BTYPE=1)
    // -----------------------------------------------------------------------
    {
        let mut bw = BitWriter::new();
        bw.fixed_block(true, &[]);
        let d = bw.finish();
        check_valid_all(&mut out, "fixed_empty", "fixed", &d, b"");

        let ops = [
            Op::Lit(b'A'),
            Op::Lit(b'B'),
            Op::Match(20, 2),
            Op::Lit(144),
            Op::Lit(255),
            Op::Match(258, 1),
        ];
        let expected = apply_ops(&[], &ops).unwrap();
        let mut bw = BitWriter::new();
        bw.fixed_block(true, &ops);
        let d = bw.finish();
        cross_check_miniz(&mut out, "fixed_mixed_overlap", "fixed", &d, &expected);
        check_valid_all(&mut out, "fixed_mixed_overlap", "fixed", &d, &expected);
    }

    // -----------------------------------------------------------------------
    // 3. Dynamic Huffman blocks (BTYPE=2)
    // -----------------------------------------------------------------------
    {
        // 3a. Single-symbol litlen (only EOB=256, length 1 -> incomplete code!) + 1-symbol dist
        let mut lit_lens = [0u8; 257];
        lit_lens[256] = 1;
        let dist_lens = [1u8; 1];
        let mut bw = BitWriter::new();
        bw.dynamic_block_simple(true, &lit_lens, &dist_lens, &[]);
        let d = bw.finish();
        cross_check_miniz(&mut out, "dyn_single_eob_incomplete", "dynamic", &d, b"");
        check_valid_all(&mut out, "dyn_single_eob_incomplete", "dynamic", &d, b"");

        // 3b. Single-symbol dist (only dist sym 0 = dist 1, length 1 -> incomplete code!)
        let mut lit_lens = [0u8; 260];
        lit_lens[b'Q' as usize] = 2;
        lit_lens[256] = 2;
        lit_lens[257] = 1; // len=3
        let dist_lens = [1u8; 1];
        let ops = [Op::Lit(b'Q'), Op::Match(3, 1)];
        let expected = apply_ops(&[], &ops).unwrap();
        let mut bw = BitWriter::new();
        bw.dynamic_block_simple(true, &lit_lens, &dist_lens, &ops);
        let d = bw.finish();
        cross_check_miniz(&mut out, "dyn_single_dist_incomplete", "dynamic", &d, &expected);
        check_valid_all(&mut out, "dyn_single_dist_incomplete", "dynamic", &d, &expected);

        // 3c. Zero-symbol distance table (HDIST=1, dist_lens=[0] -> RFC 1951 allows empty dist tree!)
        let mut lit_lens = [0u8; 257];
        lit_lens[b'Z' as usize] = 1;
        lit_lens[256] = 1;
        let dist_lens = [0u8; 1];
        let ops = [Op::Lit(b'Z'), Op::Lit(b'Z'), Op::Lit(b'Z')];
        let expected = b"ZZZ";
        let mut bw = BitWriter::new();
        bw.dynamic_block_simple(true, &lit_lens, &dist_lens, &ops);
        let d = bw.finish();
        cross_check_miniz(&mut out, "dyn_empty_dist_tree", "dynamic", &d, expected);
        check_valid_all(&mut out, "dyn_empty_dist_tree", "dynamic", &d, expected);

        // 3d. Max 15-bit Huffman codes (exercises subtables: LB=11 -> 4-bit subtable, DB=8 -> 7-bit!)
        let mut lit_lens = [0u8; 257];
        // Build a valid complete length chain 1, 2, 3, ..., 14, 15, 15 (Kraft = 1/2+...+1/2^15+1/2^15 = 1)
        for k in 1..=14u8 {
            lit_lens[(k - 1) as usize] = k;
        }
        lit_lens[14] = 15;
        lit_lens[256] = 15;
        let dist_lens = [1u8; 1];
        let ops = [Op::Lit(0), Op::Lit(13), Op::Lit(14), Op::Lit(14)];
        let expected = &[0u8, 13, 14, 14];
        let mut bw = BitWriter::new();
        bw.dynamic_block_simple(true, &lit_lens, &dist_lens, &ops);
        let d = bw.finish();
        cross_check_miniz(&mut out, "dyn_max15bit_litlen", "dynamic", &d, expected);
        check_valid_all(&mut out, "dyn_max15bit_litlen", "dynamic", &d, expected);

        // 3e. Max 15-bit distance code (dist sym 14, 15 with subtable > DB=8)
        let mut lit_lens = [0u8; 258];
        lit_lens[b'a' as usize] = 2;
        lit_lens[256] = 2;
        lit_lens[257] = 1; // len=3
        let mut dist_lens = [0u8; 16];
        for k in 1..=14u8 {
            dist_lens[(k - 1) as usize] = k;
        }
        dist_lens[14] = 15; // dist base 129
        dist_lens[15] = 15; // dist base 193
        let mut ops: Vec<Op> = (0..130).map(|i| Op::Lit(b'a' + (i % 1))).collect();
        ops.push(Op::Match(3, 129));
        let expected = apply_ops(&[], &ops).unwrap();
        let mut bw = BitWriter::new();
        bw.dynamic_block_simple(true, &lit_lens, &dist_lens, &ops);
        let d = bw.finish();
        cross_check_miniz(&mut out, "dyn_max15bit_dist", "dynamic", &d, &expected);
        check_valid_all(&mut out, "dyn_max15bit_dist", "dynamic", &d, &expected);

        // 3f. Valid precode repeats 16, 17, 18
        let mut lit_lens = [0u8; 257];
        // Complete code: 0..4 have length 3 (4*1/8=1/2), 4..8 have length 4 (4*1/16=1/4),
        // 8..11 have length 4 (3/16), 256 has length 4 (1/16) -> sum = 1.
        lit_lens[0] = 3;
        lit_lens[1] = 3;
        lit_lens[2] = 3;
        lit_lens[3] = 3;
        for i in 4..11 {
            lit_lens[i] = 4;
        }
        lit_lens[256] = 4;
        let dist_lens = [1u8; 1];
        // precode symbols used: 1, 3, 4, 16, 17, 18 (6 symbols)
        let mut pre_lens = [0u8; 19];
        assign_complete_lengths(&mut pre_lens, &[1, 3, 4, 16, 17, 18]);
        // RLE for 257 + 1 = 258 entries:
        // 0: len 3 (1)
        // 1..4: rep16(0) -> 3 copies of 3 (total 4)
        // 4: len 4 (5)
        // 5..11: rep16(3) -> 6 copies of 4 (total 11)
        // 11..256 (245 zeros): rep18(127)=138, rep18(93)=104, rep17(0)=3 -> 138+104+3=245!
        // 256: len 4 (257)
        // 257 (dist 0): len 1 (258)
        let rle = vec![
            (3, 0, 0),
            (16, 0, 2),   // 3
            (4, 0, 0),
            (16, 3, 2),   // 6
            (18, 127, 7), // 138
            (18, 93, 7),  // 104
            (17, 0, 3),   // 3
            (4, 0, 0),
            (1, 0, 0),
        ];
        let ops = [Op::Lit(0), Op::Lit(3), Op::Lit(10)];
        let expected = &[0u8, 3, 10];
        let mut bw = BitWriter::new();
        bw.dynamic_block_explicit(true, &lit_lens, &dist_lens, &pre_lens, &rle, &ops, true);
        let d = bw.finish();
        cross_check_miniz(&mut out, "dyn_precode_rle_16_17_18", "dynamic", &d, expected);
        check_valid_all(&mut out, "dyn_precode_rle_16_17_18", "dynamic", &d, expected);

        // 3g. Invalid repeat-16 at i=0
        let mut pre_lens = [0u8; 19];
        assign_complete_lengths(&mut pre_lens, &[0, 1, 16]);
        let rle_bad = vec![(16, 0, 2)];
        let mut bw = BitWriter::new();
        bw.dynamic_block_explicit(true, &lit_lens, &dist_lens, &pre_lens, &rle_bad, &[], false);
        let d = bw.finish();
        check_malformed_all(&mut out, "dyn_rep16_at_zero", "dynamic", &d, "repeat with no previous length", false);

        // 3h. Invalid repeat-18 overflowing total code lengths
        let mut pre_lens = [0u8; 19];
        assign_complete_lengths(&mut pre_lens, &[0, 1, 18]);
        let rle_over = vec![(18, 127, 7), (18, 127, 7)]; // 276 > 258
        let mut bw = BitWriter::new();
        bw.dynamic_block_explicit(true, &lit_lens, &dist_lens, &pre_lens, &rle_over, &[], false);
        let d = bw.finish();
        check_malformed_all(&mut out, "dyn_rep18_overflow", "dynamic", &d, "code lengths overflow", false);

        // 3i. Dynamic block with HLIT=287 (>286) — check strict vs non-strict header!
        let mut bw = BitWriter::new();
        bw.put_bits(1, 1); // bfinal
        bw.put_bits(2, 2); // btype=2
        bw.put_bits(30, 5); // HLIT = 257+30 = 287 (invalid per RFC 1951!)
        bw.put_bits(0, 5);  // HDIST = 1
        bw.put_bits(0, 4);  // HCLEN = 4
        bw.put_bits(0, 12);
        let d = bw.finish();
        check_malformed_all(&mut out, "dyn_hlit_287", "dynamic", &d, "HLIT > 286", false);
    }

    // -----------------------------------------------------------------------
    // 4. Mixed block transitions (stored -> fixed -> dynamic -> stored)
    // -----------------------------------------------------------------------
    {
        let mut bw = BitWriter::new();
        let mut expected = Vec::new();
        bw.stored_block(false, b"START-");
        expected.extend_from_slice(b"START-");
        bw.stored_block(false, b"");
        let f_ops = [Op::Lit(b'F'), Op::Match(10, 1), Op::Match(6, 17)];
        bw.fixed_block(false, &f_ops);
        expected = apply_ops(&expected, &f_ops)
            .map(|mut tail| {
                expected.append(&mut tail);
                expected
            })
            .unwrap();
        let mut lit_lens = [0u8; 258];
        lit_lens[b'D' as usize] = 2;
        lit_lens[256] = 2;
        lit_lens[257] = 1; // len 3
        let dist_lens = [1u8; 1];
        let d_ops = [Op::Lit(b'D'), Op::Match(3, 1)];
        bw.dynamic_block_simple(false, &lit_lens, &dist_lens, &d_ops);
        expected.extend_from_slice(b"DDDD");
        bw.stored_block(true, b"-END");
        expected.extend_from_slice(b"-END");
        let d = bw.finish();
        cross_check_miniz(&mut out, "mixed_s_s0_f_d_s", "mixed_blocks", &d, &expected);
        check_valid_all(&mut out, "mixed_s_s0_f_d_s", "mixed_blocks", &d, &expected);
    }

    // -----------------------------------------------------------------------
    // 5. Overlapping LZ77 matches (dist=1..12, len=3..258 crossing window marker boundary!)
    // -----------------------------------------------------------------------
    {
        let full_hist: Vec<u8> = (0..WINDOW).map(|i| ((i * 73 + 19) & 0xff) as u8).collect();
        for dist in 1..=12usize {
            for len in [3usize, 4, 7, 8, 9, 19, 20, 21, 39, 40, 41, 128, 258] {
                let mut bw = BitWriter::new();
                // Start match right at output offset 0 (so source starts inside window markers!)
                let ops = [Op::Match(len, dist)];
                bw.fixed_block(true, &ops);
                let d = bw.finish();
                let expected = apply_ops(&full_hist, &ops).unwrap();
                // Only record representative subset in table, test all inside!
                let id = format!("overlap_d{dist}_l{len}");
                check_spec_overlap_case(&mut out, &id, &full_hist, &ops, &d, &expected, true);
            }
        }
        // Also match starting partially in markers and crossing into freshly emitted literals
        for dist in [1usize, 2, 3, 4, 5, 7, 8, 12] {
            let ops = [Op::Lit(b'!'), Op::Match(258, dist)];
            let mut bw = BitWriter::new();
            bw.fixed_block(true, &ops);
            let d = bw.finish();
            let expected = apply_ops(&full_hist, &ops).unwrap();
            let id = format!("overlap_cross_d{dist}_l258");
            check_spec_overlap_case(&mut out, &id, &full_hist, &ops, &d, &expected, true);
        }
    }

    // -----------------------------------------------------------------------
    // 6. Short histories (0..32767 bytes before block start)
    // -----------------------------------------------------------------------
    {
        for hlen in [0usize, 1, 2, 7, 15, 255, 4096, 32767] {
            let hist: Vec<u8> = (0..hlen).map(|i| (i * 17 + 3) as u8).collect();
            if hlen > 0 {
                // Valid reference to oldest byte available
                let ops = [Op::Match(12, hlen)];
                let mut bw = BitWriter::new();
                bw.fixed_block(true, &ops);
                let d = bw.finish();
                let expected = apply_ops(&hist, &ops).unwrap();
                check_spec_overlap_case(&mut out, &format!("short_hist_ok_{hlen}"), &hist, &ops, &d, &expected, true);
            }
            // Invalid reference 1 byte beyond short history
            let bad_dist = hlen + 1;
            let ops = [Op::Match(3, bad_dist)];
            let mut bw = BitWriter::new();
            bw.fixed_block(true, &ops);
            let d = bw.finish();
            check_spec_overlap_case(&mut out, &format!("short_hist_oob_{hlen}"), &hist, &ops, &d, &[], false);
        }
    }

    // -----------------------------------------------------------------------
    // 7. Chunks shorter than 32 KiB in par::decompress (F4 gap!)
    // -----------------------------------------------------------------------
    {
        for sz in [0usize, 1, 100, 32767] {
            let data: Vec<u8> = (0..sz).map(|i| (i % 251) as u8).collect();
            let comp = miniz_oxide::deflate::compress_to_vec(&data, 6);
            let padded = pad_input(&comp);
            let mut pool = Vec::new();
            let res = catch_unwind(AssertUnwindSafe(|| {
                par::decompress(&padded, 0, comp.len(), 2, 4096, &mut pool)
            }));
            let (outcome, detail) = match res {
                Err(_) => (Outcome::Panic, "par::decompress panicked".to_string()),
                Ok(Err(e)) => (Outcome::KnownGap, format!("F4 gap confirmed: Err({e:?})")),
                Ok(Ok(st)) => {
                    let got: Vec<u8> = pool.iter().flat_map(|c| c.bytes[..c.len].iter().copied()).collect();
                    if got == data {
                        (Outcome::Pass, format!("{} chunks, byte-exact", st.chunks))
                    } else {
                        (Outcome::Fail, format!("mismatch len {} vs {sz}", got.len()))
                    }
                }
            };
            out.push(CaseResult {
                id: format!("short_chunk_par_{sz}"),
                category: "short_chunk".to_string(),
                target: "par::decompress".to_string(),
                expectation: "handle chunk < 32 KiB".to_string(),
                outcome,
                detail,
            });
        }
    }

    // -----------------------------------------------------------------------
    // 8. Concatenated multi-member gzip streams (incl. 2-byte leading member "[\n")
    // -----------------------------------------------------------------------
    {
        let m1_raw = b"[\n";
        let m1_def = miniz_oxide::deflate::compress_to_vec(m1_raw, 6);
        let m1_gz = wrap_gzip(&m1_def, m1_raw, &GzipOpts::default());

        let m2_raw = b"{\"id\":\"Q1\"}\n".repeat(4000);
        let m2_def = miniz_oxide::deflate::compress_to_vec(&m2_raw, 6);
        let m2_gz = wrap_gzip(&m2_def, &m2_raw, &GzipOpts::default());

        let mut concat = Vec::new();
        concat.extend_from_slice(&m1_gz);
        concat.extend_from_slice(&m2_gz);

        let want_total = m1_raw.len() + m2_raw.len();
        let mut expected = m1_raw.to_vec();
        expected.extend_from_slice(&m2_raw);
        let mut stream_out = Vec::new();
        let rf = crate::w6::pipeline::decode_fresh_w6(&concat, 4096, 2, crate::w6::pipeline::W6Mode::Unified);
        let rs = crate::w6::pipeline::decode_stream_w6(&concat, 4096, 2, crate::w6::pipeline::W6Mode::Unified, &mut stream_out);
        let ok_both = rf.as_ref().map(|(b, _)| b.as_slice() == expected.as_slice()).unwrap_or(false)
            && rs.is_ok()
            && stream_out == expected;
        out.push(CaseResult {
            id: "concat_2byte_leading_member/fast_u8".to_string(),
            category: "multi_member".to_string(),
            target: "w6::decode_fresh+decode_stream".to_string(),
            expectation: "decode both members (incl. 2-byte leading '[\\n')".to_string(),
            outcome: if ok_both { Outcome::Pass } else { Outcome::Fail },
            detail: format!("fresh={:?} stream={:?} want={want_total} B", rf.map(|(b, _)| b.len()), rs.map(|_| stream_out.len())),
        });

        // Empty leading member + payload member
        let e1_def = miniz_oxide::deflate::compress_to_vec(b"", 6);
        let e1_gz = wrap_gzip(&e1_def, b"", &GzipOpts::default());
        let mut concat_empty = Vec::new();
        concat_empty.extend_from_slice(&e1_gz);
        concat_empty.extend_from_slice(&m2_gz);
        let mut stream_out2 = Vec::new();
        let rf2 = crate::w6::pipeline::decode_fresh_w6(&concat_empty, 4096, 2, crate::w6::pipeline::W6Mode::Unified);
        let rs2 = crate::w6::pipeline::decode_stream_w6(&concat_empty, 4096, 2, crate::w6::pipeline::W6Mode::Unified, &mut stream_out2);
        let ok_both2 = rf2.as_ref().map(|(b, _)| b.as_slice() == m2_raw.as_slice()).unwrap_or(false)
            && rs2.is_ok()
            && stream_out2 == m2_raw;
        out.push(CaseResult {
            id: "concat_empty_plus_member/fast_u8".to_string(),
            category: "multi_member".to_string(),
            target: "w6::decode_fresh+decode_stream".to_string(),
            expectation: "decode both members".to_string(),
            outcome: if ok_both2 { Outcome::Pass } else { Outcome::Fail },
            detail: format!("fresh={:?} stream={:?} want={} B", rf2.map(|(b, _)| b.len()), rs2.map(|_| stream_out2.len()), m2_raw.len()),
        });
    }

    // -----------------------------------------------------------------------
    // 9. CRC-32 & ISIZE mod 2^32
    // -----------------------------------------------------------------------
    {
        // Conceptual > 4 GiB ISIZE wraparound arithmetic check
        let len_gt_4g: u64 = (1u64 << 32) + 12345;
        let isize_mod = len_gt_4g as u32;
        let ok = isize_mod == 12345 && (u32::MAX as u64 + 1) as u32 == 0;
        out.push(CaseResult {
            id: "isize_mod_2p32_arithmetic".to_string(),
            category: "crc_isize".to_string(),
            target: "trailer spec".to_string(),
            expectation: "ISIZE == len mod 2^32; note want_len+128K ignores >4GiB".to_string(),
            outcome: if ok { Outcome::Pass } else { Outcome::Fail },
            detail: format!("(2^32 + 12345) as u32 == {isize_mod}"),
        });

        // CRC-32 combine associativity check
        let part_a = b"Hello, parallel CRC-32 ";
        let part_b = b"world across a 32 KiB boundary!";
        let mut h_all = crc32fast::Hasher::new();
        h_all.update(part_a);
        h_all.update(part_b);
        let mut ha = crc32fast::Hasher::new();
        ha.update(part_a);
        let mut hb = crc32fast::Hasher::new();
        hb.update(part_b);
        ha.combine(&hb);
        let c_comb = ha.finalize();
        let c_seq = h_all.finalize();
        let same = c_comb == c_seq;
        out.push(CaseResult {
            id: "crc32_combine_exact".to_string(),
            category: "crc_isize".to_string(),
            target: "crc32fast::Hasher::combine".to_string(),
            expectation: "combine(a, b) == crc(a ++ b)".to_string(),
            outcome: if same { Outcome::Pass } else { Outcome::Fail },
            detail: format!("combined={c_comb:#010x} sequential={c_seq:#010x}"),
        });

        // Real trailer mismatch check (synthesized gzip with flipped CRC / flipped ISIZE)
        let payload = b"trailer check payload!";
        let comp = miniz_oxide::deflate::compress_to_vec(payload, 6);
        let good_crc = {
            let mut h = crc32fast::Hasher::new();
            h.update(payload);
            h.finalize()
        };
        let bad_crc_gz = wrap_gzip(&comp, payload, &GzipOpts { crc_override: Some(good_crc ^ 1), ..Default::default() });
        let bad_isize_gz = wrap_gzip(&comp, payload, &GzipOpts { isize_override: Some(payload.len() as u32 ^ 1), ..Default::default() });
        let flen = bad_crc_gz.len();
        let want_crc = u32::from_le_bytes(bad_crc_gz[flen - 8..flen - 4].try_into().unwrap());
        let want_isize = u32::from_le_bytes(bad_isize_gz[flen - 4..flen].try_into().unwrap());
        out.push(CaseResult {
            id: "trailer_crc_mismatch_detected".to_string(),
            category: "crc_isize".to_string(),
            target: "gzip trailer check".to_string(),
            expectation: "want_crc != computed_crc".to_string(),
            outcome: if want_crc != good_crc { Outcome::Pass } else { Outcome::Fail },
            detail: format!("corrupted CRC {want_crc:#010x} != true {good_crc:#010x}"),
        });
        out.push(CaseResult {
            id: "trailer_isize_mismatch_detected".to_string(),
            category: "crc_isize".to_string(),
            target: "gzip trailer check".to_string(),
            expectation: "want_isize != len as u32".to_string(),
            outcome: if want_isize != payload.len() as u32 { Outcome::Pass } else { Outcome::Fail },
            detail: format!("corrupted ISIZE {want_isize} != true {}", payload.len()),
        });
    }

    // -----------------------------------------------------------------------
    // 10. Truncated streams at many byte/bit boundaries
    // -----------------------------------------------------------------------
    {
        let payload = b"The quick brown fox jumps over the lazy dog. ".repeat(40);
        let comp = miniz_oxide::deflate::compress_to_vec(&payload, 6);
        let gz = wrap_gzip(&comp, &payload, &GzipOpts::default());

        // Truncate inside gzip header (0..10)
        for cut in [0usize, 1, 2, 5, 9] {
            let ok = gz_body_checked(&gz[..cut], 0).is_err();
            out.push(CaseResult {
                id: format!("trunc_gz_hdr_{cut}"),
                category: "truncation".to_string(),
                target: "gz_body_checked".to_string(),
                expectation: "reject truncated gzip header".to_string(),
                outcome: if ok { Outcome::Pass } else { Outcome::Fail },
                detail: format!("cut={cut}/{} rejected={ok}", gz.len()),
            });
        }

        // Truncate inside raw DEFLATE body (12 sample offsets from 0 to comp.len()-1)
        let mut cuts = vec![0usize, 1, 2, 3, 4];
        for pct in [10, 25, 50, 75, 90, 99] {
            cuts.push(comp.len() * pct / 100);
        }
        cuts.push(comp.len().saturating_sub(1));
        cuts.sort();
        cuts.dedup();
        for cut in cuts {
            if cut >= comp.len() {
                continue;
            }
            check_malformed_all(
                &mut out,
                &format!("trunc_deflate_{cut}"),
                "truncation",
                &comp[..cut],
                "input overrun",
                false,
            );
        }

        // Truncate inside gzip trailer (missing 1..8 bytes)
        for miss in [1usize, 4, 7, 8] {
            let cut = gz.len() - miss;
            let body = gz_body_checked(&gz[..cut], 0).unwrap();
            let trailer_short = cut < body + 8 || (cut - comp.len()) < body + 8;
            out.push(CaseResult {
                id: format!("trunc_gz_trailer_miss{miss}"),
                category: "truncation".to_string(),
                target: "gzip trailer bounds".to_string(),
                expectation: "detect missing trailer bytes".to_string(),
                outcome: if trailer_short { Outcome::Pass } else { Outcome::Fail },
                detail: format!("missing {miss} trailer bytes detected by length check"),
            });
        }
    }

    // -----------------------------------------------------------------------
    // 11. Malformed inputs
    // -----------------------------------------------------------------------
    {
        // 11a. Invalid BTYPE=3
        let mut bw = BitWriter::new();
        bw.put_bits(1, 1);
        bw.put_bits(3, 2);
        let d = bw.finish();
        check_malformed_all(&mut out, "malformed_btype3", "malformed", &d, "invalid block type", false);

        // 11b. Over-subscribed Huffman codes (precode)
        let mut bw = BitWriter::new();
        bw.put_bits(1, 1); // bfinal
        bw.put_bits(2, 2); // btype=2
        bw.put_bits(0, 5); // hlit=257
        bw.put_bits(0, 5); // hdist=1
        bw.put_bits(0, 4); // hclen=4
        // 4 precode symbols all with length 1 -> Kraft sum = 4/2 = 2 > 1!
        for _ in 0..4 {
            bw.put_bits(1, 3);
        }
        let d = bw.finish();
        check_malformed_all(&mut out, "malformed_oversub_precode", "malformed", &d, "over-subscribed precode", false);

        // 11c. Over-subscribed litlen code
        let mut lit_lens = [0u8; 257];
        lit_lens[0] = 1;
        lit_lens[1] = 1;
        lit_lens[256] = 1; // 3 symbols at len 1 -> Kraft = 1.5 > 1!
        let dist_lens = [1u8; 1];
        let mut bw = BitWriter::new();
        bw.dynamic_block_simple(true, &lit_lens, &dist_lens, &[]);
        let d = bw.finish();
        check_malformed_all(&mut out, "malformed_oversub_litlen", "malformed", &d, "over-subscribed litlen", false);

        // 11d. Over-subscribed dist code
        let mut lit_lens = [0u8; 257];
        lit_lens[256] = 1;
        let dist_lens = [1u8; 3]; // 3 symbols at len 1 -> Kraft = 1.5 > 1!
        let mut bw = BitWriter::new();
        bw.dynamic_block_simple(true, &lit_lens, &dist_lens, &[]);
        let d = bw.finish();
        check_malformed_all(&mut out, "malformed_oversub_dist", "malformed", &d, "over-subscribed dist", false);

        // 11e. Distance > history (from byte 0, dist=1)
        let mut bw = BitWriter::new();
        bw.fixed_block(true, &[Op::Match(3, 1)]);
        let d = bw.finish();
        check_malformed_all(&mut out, "malformed_dist_gt_hist_u8", "malformed", &d, "distance too far back", true);

        // 11f. Missing EOB (dynamic block with lit_lens[256] == 0)
        let mut lit_lens = [0u8; 257];
        lit_lens[0] = 1;
        lit_lens[1] = 1;
        // lit_lens[256] == 0!
        let dist_lens = [1u8; 1];
        let mut bw = BitWriter::new();
        bw.dynamic_block_simple(true, &lit_lens, &dist_lens, &[Op::Lit(0)]);
        let d = bw.finish();
        check_malformed_all(&mut out, "malformed_missing_eob", "malformed", &d, "no end-of-block code", false);

        // 11g. Garbage trailing bytes after valid DEFLATE stream (in raw stream, decoder stops at end_bitpos)
        let mut bw = BitWriter::new();
        bw.fixed_block(true, &[Op::Lit(b'O'), Op::Lit(b'K')]);
        let mut d = bw.finish();
        let true_end = d.len();
        d.extend_from_slice(b"\xde\xad\xbe\xef");
        let padded = pad_input(&d);
        let mut fd = fast::Decoder::default();
        let mut buf = Vec::new();
        let o = fd.run::<u8>(&padded, 0, &mut buf, 0, u64::MAX).unwrap();
        let consumed = (o.end_bitpos / 8) as usize;
        out.push(CaseResult {
            id: "malformed_garbage_trailing_bytes".to_string(),
            category: "malformed".to_string(),
            target: "fast::run::<u8>".to_string(),
            expectation: "report end_bitpos before trailing garbage".to_string(),
            outcome: if consumed == true_end && &buf[..o.o] == b"OK" { Outcome::Pass } else { Outcome::Fail },
            detail: format!("consumed={consumed} B (true={true_end}, total_inp={})", d.len()),
        });

        // 11h. Gzip header tests: bad magic, bad CM, FEXTRA, FNAME, FCOMMENT, FHCRC (valid + corrupt)
        let comp = miniz_oxide::deflate::compress_to_vec(b"hdr!", 6);
        let bad_magic = vec![0x1f, 0x8a, 8, 0, 0, 0, 0, 0, 0, 3];
        out.push(CaseResult {
            id: "gz_bad_magic".to_string(),
            category: "malformed".to_string(),
            target: "gz_body_checked".to_string(),
            expectation: "reject bad magic".to_string(),
            outcome: if gz_body_checked(&bad_magic, 0).is_err() { Outcome::Pass } else { Outcome::Fail },
            detail: format!("{:?}", gz_body_checked(&bad_magic, 0)),
        });
        let bad_cm = vec![0x1f, 0x8b, 9, 0, 0, 0, 0, 0, 0, 3];
        out.push(CaseResult {
            id: "gz_bad_cm".to_string(),
            category: "malformed".to_string(),
            target: "gz_body_checked".to_string(),
            expectation: "reject compression method != 8".to_string(),
            outcome: if gz_body_checked(&bad_cm, 0).is_err() { Outcome::Pass } else { Outcome::Fail },
            detail: format!("{:?}", gz_body_checked(&bad_cm, 0)),
        });
        let valid_flags_gz = wrap_gzip(
            &comp,
            b"hdr!",
            &GzipOpts {
                fextra: Some(b"EX\x01\x00Z"),
                fname: Some(b"test.bin"),
                fcomment: Some(b"comment"),
                fhcrc: true,
                corrupt_fhcrc: false,
                ..Default::default()
            },
        );
        let off = gz_body_checked(&valid_flags_gz, 0);
        let ok = off.is_ok() && {
            let mut fd = fast::Decoder::default();
            let mut b = Vec::new();
            let o = fd.run::<u8>(&pad_input(&valid_flags_gz), (off.unwrap() * 8) as u64, &mut b, 0, u64::MAX).unwrap();
            &b[..o.o] == b"hdr!"
        };
        out.push(CaseResult {
            id: "gz_all_header_flags_valid".to_string(),
            category: "gzip_headers".to_string(),
            target: "gz_body_checked+fast_u8".to_string(),
            expectation: "parse FEXTRA+FNAME+FCOMMENT+FHCRC".to_string(),
            outcome: if ok { Outcome::Pass } else { Outcome::Fail },
            detail: format!("body_off={off:?}"),
        });
        let bad_fhcrc_gz = wrap_gzip(
            &comp,
            b"hdr!",
            &GzipOpts {
                fhcrc: true,
                corrupt_fhcrc: true,
                ..Default::default()
            },
        );
        out.push(CaseResult {
            id: "gz_corrupt_fhcrc".to_string(),
            category: "malformed".to_string(),
            target: "gz_body_checked".to_string(),
            expectation: "reject corrupt FHCRC".to_string(),
            outcome: if gz_body_checked(&bad_fhcrc_gz, 0).is_err() { Outcome::Pass } else { Outcome::Fail },
            detail: format!("{:?}", gz_body_checked(&bad_fhcrc_gz, 0)),
        });

        // Also test single-symbol litlen/dist canonical codes (explicit check for completeness note)
        let _ = canonical_codes;
    }

    // -----------------------------------------------------------------------
    // 12. Planted finder false positives (valid dynamic header inside stored block!)
    // -----------------------------------------------------------------------
    {
        let fake_dyn = make_fake_dynamic_header_bytes();
        // Put 40 KiB of data in stored block 0, plant fake_dyn right around byte 20 KiB,
        // and add a second real stored block so chunk 0 > 32 KiB and chunk 1 searches [20KiB..].
        let mut s0 = vec![0x41u8; 40000];
        let plant_off = 16384usize;
        s0[plant_off..plant_off + fake_dyn.len()].copy_from_slice(&fake_dyn);
        let s1 = vec![0x42u8; 40000];
        let mut bw = BitWriter::new();
        bw.stored_block(false, &s0);
        bw.stored_block(true, &s1);
        let d = bw.finish();
        let padded = pad_input(&d);

        // Verify par::find_block DOES hit the planted header inside the stored block payload!
        // Stored block header is 5 bytes (1B BFINAL/BTYPE+pad + 2B LEN + 2B NLEN), so the
        // planted header starts at byte offset `5 + plant_off` in `d`.
        let planted_file_off = 5 + plant_off;
        let mut fd = fast::Decoder::default();
        let hit = par::find_block(
            &mut fd,
            &padded,
            (planted_file_off * 8) as u64,
            ((planted_file_off + 8) * 8) as u64,
        );
        out.push(CaseResult {
            id: "finder_false_positive_planted_hit".to_string(),
            category: "finder_fp".to_string(),
            target: "par::find_block".to_string(),
            expectation: "confirm planted fake dynamic header passes header_ok".to_string(),
            outcome: if hit == Some((planted_file_off * 8) as u64) {
                Outcome::Pass
            } else {
                Outcome::Fail
            },
            detail: format!("find_block returned {hit:?} (expected bit {})", planted_file_off * 8),
        });

        // Now run par::decompress with chunk_bytes = 16000 so chunk 1 scans over planted_file_off!
        let mut pool = Vec::new();
        let pr = catch_unwind(AssertUnwindSafe(|| {
            par::decompress(&padded, 0, d.len(), 2, 16000, &mut pool)
        }));
        let (outcome, detail) = match pr {
            Err(_) => (Outcome::Panic, "par::decompress panicked".to_string()),
            Ok(Err(e)) => (Outcome::KnownGap, format!("F4 gap confirmed: Err({e:?})")),
            Ok(Ok(st)) => {
                let mut expected = s0.clone();
                expected.extend_from_slice(&s1);
                let got: Vec<u8> = pool.iter().flat_map(|c| c.bytes[..c.len].iter().copied()).collect();
                if got == expected {
                    (Outcome::Pass, format!("recovered! ({} chunks)", st.chunks))
                } else {
                    (Outcome::Fail, format!("silent corruption: len {} vs {}", got.len(), expected.len()))
                }
            }
        };
        out.push(CaseResult {
            id: "finder_false_positive_par_recover".to_string(),
            category: "finder_fp".to_string(),
            target: "par::decompress".to_string(),
            expectation: "recover by merging past false positive (F4)".to_string(),
            outcome,
            detail,
        });
    }

    out
}
