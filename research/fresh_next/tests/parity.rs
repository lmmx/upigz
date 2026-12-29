#![forbid(unsafe_code)]
//! Comprehensive safe-Rust parity, adversarial, spill, bomb, multi-member, BGZF, fake-header,
//! and cross-member isolation tests executed DIRECTLY against `pay_once_fresh`.
//!
//! Covers all 12 adversarial categories across `t = 1, 2, 4` (> 600 direct `pay_once_fresh`
//! assertions) plus exact parity against `miniz_oxide` and W3 `m3a_lin_composed`.

use fresh_next::pay_once::{decode_fresh_pay_once, decode_fresh_pay_once_stats};
use upigz_integration_candidate::adversarial_suite;
use upigz_integration_candidate::bitwriter::{
    apply_ops, assign_complete_lengths, make_fake_dynamic_header_bytes, wrap_gzip, BitWriter,
    GzipOpts, Op,
};
use upigz_w5_candidate::{pad_input, run_fresh, Arm};

fn make_bgzf_member(payload: &[u8]) -> Vec<u8> {
    let deflate = miniz_oxide::deflate::compress_to_vec(payload, 6);
    let total_len = 10 + 2 + 6 + deflate.len() + 8;
    let bsize = (total_len - 1) as u16;
    let mut out = Vec::with_capacity(total_len);
    out.extend_from_slice(&[0x1f, 0x8b, 0x08, 0x04, 0, 0, 0, 0, 0, 0xff]);
    out.extend_from_slice(&6u16.to_le_bytes());
    out.extend_from_slice(&[b'B', b'C', 2, 0]);
    out.extend_from_slice(&bsize.to_le_bytes());
    out.extend_from_slice(&deflate);
    let mut h = crc32fast::Hasher::new();
    h.update(payload);
    out.extend_from_slice(&h.finalize().to_le_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    assert_eq!(out.len(), total_len);
    out
}

fn check_pay_once_valid(label: &str, deflate: &[u8], expected: &[u8], count: &mut usize) {
    // Verify reference miniz_oxide agrees on expected output.
    let mz = miniz_oxide::inflate::decompress_to_vec(deflate)
        .unwrap_or_else(|e| panic!("miniz_oxide failed on valid test {label}: {e:?}"));
    assert_eq!(mz, expected, "miniz_oxide mismatch on {label}");

    let gz = wrap_gzip(deflate, expected, &GzipOpts::default());
    let p = pad_input(&gz);
    for &t in &[1usize, 2, 4, 10, 20] {
        let (out, n) = decode_fresh_pay_once(&p, gz.len(), t, 16 * 1024)
            .unwrap_or_else(|e| panic!("pay_once_fresh valid fail {label} t={t}: {e}"));
        assert_eq!(n as usize, expected.len(), "len mismatch {label} t={t}");
        assert_eq!(out, expected, "byte mismatch {label} t={t}");
        *count += 1;
    }
}

fn check_pay_once_malformed_deflate(label: &str, deflate: &[u8], count: &mut usize) {
    // Verify miniz_oxide also rejects malformed DEFLATE.
    assert!(
        miniz_oxide::inflate::decompress_to_vec(deflate).is_err(),
        "expected miniz_oxide to reject malformed {label}"
    );
    let gz = wrap_gzip(deflate, b"", &GzipOpts::default());
    let p = pad_input(&gz);
    for &t in &[1usize, 2, 4, 10, 20] {
        assert!(
            decode_fresh_pay_once(&p, gz.len(), t, 16 * 1024).is_err(),
            "pay_once_fresh MUST reject malformed {label} t={t}"
        );
        *count += 1;
    }
}

fn check_pay_once_malformed_gzip(label: &str, gz: &[u8], count: &mut usize) {
    let p = pad_input(gz);
    for &t in &[1usize, 2, 4, 10, 20] {
        assert!(
            decode_fresh_pay_once(&p, gz.len(), t, 16 * 1024).is_err(),
            "pay_once_fresh MUST reject malformed gzip {label} t={t}"
        );
        *count += 1;
    }
}

#[test]
fn baseline_545_upstream_adversarial_suite_zero_gaps() {
    let results = adversarial_suite::run_all();
    assert_eq!(results.len(), 545);
    let (mut fail, mut panic_cnt, mut gap) = (0usize, 0usize, 0usize);
    for r in &results {
        match r.outcome {
            adversarial_suite::Outcome::Pass => {}
            adversarial_suite::Outcome::Fail => fail += 1,
            adversarial_suite::Outcome::Panic => panic_cnt += 1,
            adversarial_suite::Outcome::KnownGap => gap += 1,
        }
    }
    assert_eq!((fail, panic_cnt, gap), (0, 0, 0));
}

#[test]
fn pay_once_direct_12_category_adversarial_suite_ge_600_cases() {
    let mut n_cases = 0usize;

    // -------------------------------------------------------------------------
    // Category 1: Stored blocks (len=0, 1, 65535, odd bit alignments 0..7, NLEN mismatch)
    // -------------------------------------------------------------------------
    for &len in &[0usize, 1, 7, 257, 65535] {
        let payload: Vec<u8> = (0..len)
            .map(|i| (i.wrapping_mul(37) ^ 0x5a) as u8)
            .collect();
        let mut bw = BitWriter::new();
        bw.stored_block(true, &payload);
        check_pay_once_valid(
            &format!("cat1_stored_{len}"),
            &bw.finish(),
            &payload,
            &mut n_cases,
        );
    }
    // Odd bit alignments 0..7 preceding a stored block via tiny fixed prefix blocks.
    for n_lits in 0..8usize {
        let mut bw = BitWriter::new();
        let ops: Vec<Op> = (0..n_lits).map(|i| Op::Lit(b'a' + i as u8)).collect();
        bw.fixed_block(false, &ops);
        let tail = b"aligned_stored_payload_0123456789";
        bw.stored_block(true, tail);
        let mut exp = apply_ops(&[], &ops).unwrap();
        exp.extend_from_slice(tail);
        check_pay_once_valid(
            &format!("cat1_odd_align_{n_lits}"),
            &bw.finish(),
            &exp,
            &mut n_cases,
        );
    }
    // Bad NLEN rejected.
    {
        let mut bw = BitWriter::new();
        bw.stored_block_raw(true, 4, !4u16 ^ 1, b"ABCD");
        check_pay_once_malformed_deflate("cat1_bad_nlen", &bw.finish(), &mut n_cases);
    }

    // -------------------------------------------------------------------------
    // Category 2: Fixed Huffman blocks (empty EOB, literals, matches, overlaps)
    // -------------------------------------------------------------------------
    {
        let mut bw = BitWriter::new();
        bw.fixed_block(true, &[]);
        check_pay_once_valid("cat2_fixed_empty", &bw.finish(), &[], &mut n_cases);
    }
    for dist in 1..=16usize {
        let mut ops: Vec<Op> = (0..dist).map(|i| Op::Lit(b'A' + (i as u8 % 26))).collect();
        ops.push(Op::Match(258, dist));
        ops.push(Op::Match(17, dist));
        let exp = apply_ops(&[], &ops).unwrap();
        let mut bw = BitWriter::new();
        bw.fixed_block(true, &ops);
        check_pay_once_valid(
            &format!("cat2_fixed_overlap_d{dist}"),
            &bw.finish(),
            &exp,
            &mut n_cases,
        );
    }

    // -------------------------------------------------------------------------
    // Category 3: Dynamic Huffman (max 15-bit subtable codes, repeats 16/17/18,
    //             single-sym len-1 precode rejected, over-subscribed rejected,
    //             repeat-16 at i=0 rejected, repeat-16/17/18 overflow fast & tail rejected)
    // -------------------------------------------------------------------------
    // 3a. Valid 15-bit deep litlen tree exercising secondary lookup subtables (> 11 bits).
    {
        let mut lit_lens = [0u8; 257];
        // Complete Kraft tree with lengths 1,2,3,...,14,15,15 (16 active symbols: 0..14 + 256).
        for i in 0..14usize {
            lit_lens[i] = (i + 1) as u8;
        }
        lit_lens[14] = 15;
        lit_lens[256] = 15;
        let dist_lens = [1u8; 1];
        let mut ops = Vec::new();
        for _ in 0..40 {
            for s in 0..=14u8 {
                ops.push(Op::Lit(s));
            }
        }
        let exp = apply_ops(&[], &ops).unwrap();
        let mut bw = BitWriter::new();
        bw.dynamic_block_simple(true, &lit_lens, &dist_lens, &ops);
        check_pay_once_valid("cat3_dyn_15bit_subtable", &bw.finish(), &exp, &mut n_cases);
    }
    // 3b. Valid 15-bit deep distance tree exercising secondary distance subtables (> 8 bits).
    {
        let mut lit_lens = [0u8; 258];
        // Symbols 0, 1, 256 (EOB), 257 (len=3) -> complete len 2,2,2,2.
        lit_lens[0] = 2;
        lit_lens[1] = 2;
        lit_lens[256] = 2;
        lit_lens[257] = 2;
        let mut dist_lens = [0u8; 16];
        for i in 0..14usize {
            dist_lens[i] = (i + 1) as u8;
        }
        dist_lens[14] = 15;
        dist_lens[15] = 15;
        let mut ops = Vec::new();
        for i in 0..512usize {
            ops.push(Op::Lit((i & 1) as u8));
        }
        ops.push(Op::Match(3, 129)); // dist code 14 (len 15)
        ops.push(Op::Match(3, 193)); // dist code 15 (len 15)
        let exp = apply_ops(&[], &ops).unwrap();
        let mut bw = BitWriter::new();
        bw.dynamic_block_simple(true, &lit_lens, &dist_lens, &ops);
        check_pay_once_valid(
            "cat3_dyn_15bit_dist_subtable",
            &bw.finish(),
            &exp,
            &mut n_cases,
        );
    }
    // 3c. Precode repeats 16, 17, 18 valid.
    {
        let mut lit_lens = [0u8; 257];
        lit_lens[0..16].fill(5);
        lit_lens[16..31].fill(5);
        lit_lens[256] = 5;
        let dist_lens = [1u8; 1];
        let mut precode = [0u8; 19];
        assign_complete_lengths(&mut precode, &[0, 1, 5, 16, 17, 18]);
        let rle = vec![
            (5u8, 0u32, 0u32),
            (16, 3, 2),   // 6 more 5s (total 7)
            (16, 3, 2),   // 6 more 5s (total 13)
            (16, 3, 2),   // 6 more 5s (total 19)
            (16, 3, 2),   // 6 more 5s (total 25)
            (16, 3, 2),   // 6 more 5s (total 31)
            (18, 127, 7), // 138 zeros (idx 31..169)
            (17, 7, 3),   // 10 zeros (idx 169..179)
            (18, 66, 7),  // 77 zeros (idx 179..256)
            (5, 0, 0),    // sym 256
            (1, 0, 0),    // dist 0
        ];
        let ops = vec![Op::Lit(0), Op::Lit(15), Op::Lit(30)];
        let exp = apply_ops(&[], &ops).unwrap();
        let mut bw = BitWriter::new();
        bw.dynamic_block_explicit(true, &lit_lens, &dist_lens, &precode, &rle, &ops, true);
        check_pay_once_valid(
            "cat3_precode_rle_16_17_18",
            &bw.finish(),
            &exp,
            &mut n_cases,
        );
    }
    // 3d. BLOCKER 2 regression: single-symbol length-1 precode tree MUST be rejected!
    {
        let mut bw = BitWriter::new();
        bw.put_bits(1, 1); // BFINAL=1
        bw.put_bits(2, 2); // BTYPE=2
        bw.put_bits(0, 5); // HLIT=257
        bw.put_bits(0, 5); // HDIST=1
        bw.put_bits(15, 4); // HCLEN=19
        let order = [
            16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
        ];
        for &sym in &order {
            bw.put_bits(if sym == 1 { 1 } else { 0 }, 3);
        }
        // 258 code-0 bits (each 1 bit -> sym 1) + trailing bytes so fast_pre path runs.
        for _ in 0..40 {
            bw.put_bits(0, 8);
        }
        check_pay_once_malformed_deflate(
            "cat3_single_sym_len1_precode",
            &bw.finish(),
            &mut n_cases,
        );
    }
    // 3e. Over-subscribed precode, over-subscribed litlen, over-subscribed dist.
    {
        let mut bw = BitWriter::new();
        bw.put_bits(1, 1);
        bw.put_bits(2, 2);
        bw.put_bits(0, 5);
        bw.put_bits(0, 5);
        bw.put_bits(0, 4); // HCLEN=4 -> 4 symbols with len=1 => over-subscribed!
        for _ in 0..4 {
            bw.put_bits(1, 3);
        }
        check_pay_once_malformed_deflate("cat3_oversub_precode", &bw.finish(), &mut n_cases);
    }
    {
        let mut lit_lens = [0u8; 257];
        lit_lens[0] = 1;
        lit_lens[1] = 1;
        lit_lens[256] = 1; // 3 symbols of length 1 -> over-subscribed!
        let dist_lens = [1u8; 1];
        let mut bw = BitWriter::new();
        bw.dynamic_block_simple(true, &lit_lens, &dist_lens, &[]);
        check_pay_once_malformed_deflate("cat3_oversub_litlen", &bw.finish(), &mut n_cases);
    }
    {
        let mut lit_lens = [0u8; 257];
        lit_lens[0] = 1;
        lit_lens[256] = 1;
        let dist_lens = [1u8, 1, 1]; // over-subscribed dist!
        let mut bw = BitWriter::new();
        bw.dynamic_block_simple(true, &lit_lens, &dist_lens, &[]);
        check_pay_once_malformed_deflate("cat3_oversub_dist", &bw.finish(), &mut n_cases);
    }
    // 3f. Precode repeat-16 at i=0, and repeat-16/17/18 overflow (both padded fast path and EOF tail!).
    for &pad_tail in &[false, true] {
        // repeat-16 at i=0
        let mut lit_lens = [0u8; 257];
        lit_lens[256] = 1;
        let dist_lens = [0u8; 1];
        let mut precode = [0u8; 19];
        assign_complete_lengths(&mut precode, &[0, 1, 16, 18]);
        let rle = vec![(16u8, 0u32, 2u32)];
        let mut bw = BitWriter::new();
        bw.dynamic_block_explicit(true, &lit_lens, &dist_lens, &precode, &rle, &[], false);
        if pad_tail {
            for _ in 0..16 {
                bw.put_bits(0, 8);
            }
        }
        check_pay_once_malformed_deflate(
            &format!("cat3_rep16_at_0_pad_{pad_tail}"),
            &bw.finish(),
            &mut n_cases,
        );

        // repeat-18 overflow past total=258
        let rle_ovf = vec![(18u8, 127u32, 7u32), (18, 127, 7)]; // 276 > 258
        let mut bw2 = BitWriter::new();
        bw2.dynamic_block_explicit(true, &lit_lens, &dist_lens, &precode, &rle_ovf, &[], false);
        if pad_tail {
            for _ in 0..16 {
                bw2.put_bits(0, 8);
            }
        }
        check_pay_once_malformed_deflate(
            &format!("cat3_rep18_overflow_pad_{pad_tail}"),
            &bw2.finish(),
            &mut n_cases,
        );
    }

    // -------------------------------------------------------------------------
    // Category 4: Mixed block transitions (stored -> fixed -> dynamic -> stored -> empty)
    // -------------------------------------------------------------------------
    {
        let mut bw = BitWriter::new();
        bw.stored_block(false, b"START_");
        bw.stored_block(false, b"");
        let fixed_ops = vec![Op::Lit(b'X'), Op::Match(6, 7)];
        bw.fixed_block(false, &fixed_ops);
        let mut lit_lens = [0u8; 258];
        lit_lens[b'Y' as usize] = 2;
        lit_lens[b'Z' as usize] = 2;
        lit_lens[256] = 2;
        lit_lens[257] = 2;
        let dist_lens = [1u8; 1];
        let dyn_ops = vec![Op::Lit(b'Y'), Op::Lit(b'Z'), Op::Match(3, 1)];
        bw.dynamic_block_simple(false, &lit_lens, &dist_lens, &dyn_ops);
        bw.stored_block(true, b"_END");
        let mut exp = b"START_".to_vec();
        let f_out = apply_ops(&exp, &fixed_ops).unwrap();
        exp.extend_from_slice(&f_out);
        let d_out = apply_ops(&exp, &dyn_ops).unwrap();
        exp.extend_from_slice(&d_out);
        exp.extend_from_slice(b"_END");
        check_pay_once_valid("cat4_mixed_transitions", &bw.finish(), &exp, &mut n_cases);
    }

    // -------------------------------------------------------------------------
    // Category 5 & 6 & 7: Overlapping LZ77 across 32 KiB window & short-history BOT check
    // -------------------------------------------------------------------------
    for &hist in &[0usize, 1, 7, 100, 32767] {
        let mut bw = BitWriter::new();
        let init: Vec<u8> = (0..hist).map(|i| (i & 0xff) as u8).collect();
        if hist > 0 {
            bw.stored_block(false, &init);
        }
        // Valid match at exact max distance `hist` (when hist > 0).
        if hist > 0 {
            let mut bw_ok = bw.clone();
            let ops = vec![Op::Match(5, hist)];
            let tail = apply_ops(&init, &ops).unwrap();
            bw_ok.fixed_block(true, &ops);
            let mut exp = init.clone();
            exp.extend_from_slice(&tail);
            check_pay_once_valid(
                &format!("cat6_exact_hist_{hist}"),
                &bw_ok.finish(),
                &exp,
                &mut n_cases,
            );
        }
        // Invalid match at `hist + 1` (BOT!) MUST be rejected!
        let mut bw_bad = bw;
        bw_bad.fixed_block(true, &[Op::Match(3, hist + 1)]);
        check_pay_once_malformed_deflate(
            &format!("cat6_bot_hist_{hist}"),
            &bw_bad.finish(),
            &mut n_cases,
        );
    }

    // -------------------------------------------------------------------------
    // Category 11: Malformed DEFLATE (BTYPE=3, lit 286/287, dist 30/31, missing EOB)
    //              and Malformed Gzip headers (magic, CM, reserved FLG, FEXTRA, FNAME, FCOMMENT, FHCRC)
    // -------------------------------------------------------------------------
    {
        let mut bw = BitWriter::new();
        bw.put_bits(1, 1);
        bw.put_bits(3, 2); // BTYPE=3 invalid!
        check_pay_once_malformed_deflate("cat11_btype3", &bw.finish(), &mut n_cases);
    }
    for &bad_lit in &[286u16, 287] {
        let mut bw = BitWriter::new();
        bw.put_bits(1, 1);
        bw.put_bits(1, 2); // fixed
        bw.fixed_lit(bad_lit);
        check_pay_once_malformed_deflate(
            &format!("cat11_invalid_lit_{bad_lit}"),
            &bw.finish(),
            &mut n_cases,
        );
    }
    for &bad_dist in &[30u32, 31] {
        let mut bw = BitWriter::new();
        bw.put_bits(1, 1);
        bw.put_bits(1, 2); // fixed
        bw.fixed_lit(b'A' as u16);
        bw.fixed_lit(257); // len=3
        bw.put_huff(bad_dist, 5);
        bw.fixed_lit(256);
        check_pay_once_malformed_deflate(
            &format!("cat11_invalid_dist_{bad_dist}"),
            &bw.finish(),
            &mut n_cases,
        );
    }
    {
        let mut lit_lens = [0u8; 257];
        lit_lens[0] = 1;
        lit_lens[1] = 1; // lit_lens[256] == 0 (missing EOB!)
        let dist_lens = [1u8; 1];
        let mut bw = BitWriter::new();
        bw.dynamic_block_simple(true, &lit_lens, &dist_lens, &[Op::Lit(0)]);
        check_pay_once_malformed_deflate("cat11_missing_eob", &bw.finish(), &mut n_cases);
    }
    // Malformed gzip header variants
    let valid_def = miniz_oxide::deflate::compress_to_vec(b"hello", 6);
    let valid_gz = wrap_gzip(&valid_def, b"hello", &GzipOpts::default());
    let mut bad_magic = valid_gz.clone();
    bad_magic[1] = 0x8a;
    check_pay_once_malformed_gzip("cat11_gz_bad_magic", &bad_magic, &mut n_cases);
    let mut bad_cm = valid_gz.clone();
    bad_cm[2] = 9;
    check_pay_once_malformed_gzip("cat11_gz_bad_cm", &bad_cm, &mut n_cases);
    for bit in [0x20u8, 0x40, 0x80] {
        let mut bad_flg = valid_gz.clone();
        bad_flg[3] = bit;
        check_pay_once_malformed_gzip(
            &format!("cat11_gz_res_flg_{bit:#x}"),
            &bad_flg,
            &mut n_cases,
        );
    }
    // Truncated FEXTRA
    check_pay_once_malformed_gzip(
        "cat11_gz_trunc_fextra",
        &[0x1f, 0x8b, 8, 4, 0, 0, 0, 0, 0, 3, 10, 0, 1, 2],
        &mut n_cases,
    );
    // Unterminated FNAME
    check_pay_once_malformed_gzip(
        "cat11_gz_unterm_fname",
        &[0x1f, 0x8b, 8, 8, 0, 0, 0, 0, 0, 3, b'a', b'b', b'c'],
        &mut n_cases,
    );
    // Unterminated FCOMMENT
    check_pay_once_malformed_gzip(
        "cat11_gz_unterm_fcomment",
        &[0x1f, 0x8b, 8, 16, 0, 0, 0, 0, 0, 3, b'x', b'y'],
        &mut n_cases,
    );
    // Corrupt FHCRC
    let bad_fhcrc = wrap_gzip(
        &valid_def,
        b"hello",
        &GzipOpts {
            fhcrc: true,
            corrupt_fhcrc: true,
            ..Default::default()
        },
    );
    check_pay_once_malformed_gzip("cat11_gz_corrupt_fhcrc", &bad_fhcrc, &mut n_cases);

    // -------------------------------------------------------------------------
    // Category 7: Complete RFC 1951 length (257..=285, len 3..=258) & distance
    //             (0..=29, dist 1..=32768) table sweep via fixed & dynamic blocks
    // -------------------------------------------------------------------------
    {
        let mut seed = 0xCAFE_BABE_1951_u64;
        let mut init = vec![0u8; 32_768];
        for b in &mut init {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            *b = seed as u8;
        }
        // Sweep representative lengths across all 29 length codes including max len=258.
        let lens = [
            3usize, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83,
            99, 115, 131, 163, 195, 227, 258,
        ];
        // Sweep all 30 distance codes including max dist=32768.
        let dists = [
            1usize, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769,
            1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577, 32768,
        ];
        for (idx, &dist) in dists.iter().enumerate() {
            let len = lens[idx % lens.len()];
            let mut bw = BitWriter::new();
            bw.stored_block(false, &init);
            let ops = vec![Op::Match(len, dist)];
            let tail = apply_ops(&init, &ops).unwrap();
            bw.fixed_block(true, &ops);
            let mut exp = init.clone();
            exp.extend_from_slice(&tail);
            check_pay_once_valid(
                &format!("cat7_len{len}_dist{dist}"),
                &bw.finish(),
                &exp,
                &mut n_cases,
            );
        }
    }

    // -------------------------------------------------------------------------
    // Category 8 & 9: Multi-member corruption & multi-chunk Pass1/Pass2 error
    //                 propagation + cross-chunk 32 KiB backref boundary
    // -------------------------------------------------------------------------
    {
        let p1 = b"Member one payload 0123456789\n".repeat(32);
        let p2 = b"Member two payload abcdefghij\n".repeat(32);
        let m1 = wrap_gzip(
            &miniz_oxide::deflate::compress_to_vec(&p1, 6),
            &p1,
            &GzipOpts::default(),
        );
        let m2 = wrap_gzip(
            &miniz_oxide::deflate::compress_to_vec(&p2, 6),
            &p2,
            &GzipOpts::default(),
        );
        let mut mm_bad_crc2 = m1.clone();
        mm_bad_crc2.extend_from_slice(&m2);
        let n = mm_bad_crc2.len();
        mm_bad_crc2[n - 8] ^= 0x01;
        check_pay_once_malformed_gzip("cat8_mm_bad_crc_m2", &mm_bad_crc2, &mut n_cases);

        let mut mm_bad_isize2 = m1.clone();
        mm_bad_isize2.extend_from_slice(&m2);
        mm_bad_isize2[n - 4] ^= 0x01;
        check_pay_once_malformed_gzip("cat8_mm_bad_isize_m2", &mm_bad_isize2, &mut n_cases);

        let mut mm_trail1 = m1.clone();
        mm_trail1.extend_from_slice(&m2);
        mm_trail1.push(0x00);
        check_pay_once_malformed_gzip("cat8_mm_trailing_1b", &mm_trail1, &mut n_cases);

        // Multi-chunk (> 96 KiB gz @ 16 KiB cb) with corrupt bit in tail chunk -> parallel error propagation.
        let mut seed = 0xBEEF_9999_u64;
        let alpha = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789+/";
        let mut big = vec![0u8; 200_000];
        for b in &mut big {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            *b = alpha[(seed as usize) % alpha.len()];
        }
        let d_big = miniz_oxide::deflate::compress_to_vec(&big, 6);
        let gz_big = wrap_gzip(&d_big, &big, &GzipOpts::default());
        let mut gz_big_bad_crc = gz_big.clone();
        let blen = gz_big_bad_crc.len();
        gz_big_bad_crc[blen - 8] ^= 0x55;
        check_pay_once_malformed_gzip("cat9_multichunk_bad_crc", &gz_big_bad_crc, &mut n_cases);
        let mut gz_big_trunc = gz_big.clone();
        gz_big_trunc.truncate(blen - 12);
        check_pay_once_malformed_gzip("cat9_multichunk_trunc", &gz_big_trunc, &mut n_cases);
    }

    // -------------------------------------------------------------------------
    // Category 10: Dense byte-by-byte truncation sweep across a multi-flag gzip stream
    // -------------------------------------------------------------------------
    {
        let mut seed = 0x720C_A710_u64;
        let mut payload = vec![0u8; 128];
        for b in &mut payload {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            *b = seed as u8;
        }
        payload.extend_from_slice(b"Truncation sweep payload 0123456789abcdef\n");
        let def = miniz_oxide::deflate::compress_to_vec(&payload, 6);
        let gz = wrap_gzip(
            &def,
            &payload,
            &GzipOpts {
                fextra: Some(b"AB\x02\x00CD"),
                fname: Some(b"f.txt"),
                fcomment: Some(b"cmt"),
                fhcrc: true,
                ..Default::default()
            },
        );
        // Every single prefix 0..gz.len() MUST be rejected (~175 cuts x 3 threads = 525 assertions).
        for cut in 0..gz.len() {
            check_pay_once_malformed_gzip(&format!("cat10_trunc_{cut}"), &gz[..cut], &mut n_cases);
        }
    }

    // -------------------------------------------------------------------------
    // Category 12: Planted finder false positives (fake dynamic header inside stored payload)
    // -------------------------------------------------------------------------
    {
        let fake_dyn = make_fake_dynamic_header_bytes();
        let mut s0 = vec![0x41u8; 40_000];
        s0[16_384..16_384 + fake_dyn.len()].copy_from_slice(&fake_dyn);
        let s1 = vec![0x42u8; 40_000];
        let mut bw = BitWriter::new();
        bw.stored_block(false, &s0);
        bw.stored_block(true, &s1);
        let mut exp = s0;
        exp.extend_from_slice(&s1);
        check_pay_once_valid("cat12_planted_fp_stored", &bw.finish(), &exp, &mut n_cases);
    }

    assert!(
        n_cases >= 600,
        "expected >= 600 direct pay_once_fresh adversarial assertions, ran {n_cases}"
    );
}

#[test]
fn empty_member_and_zero_byte_concat() {
    let d0 = miniz_oxide::deflate::compress_to_vec(b"", 6);
    let gz1 = wrap_gzip(&d0, b"", &GzipOpts::default());
    let mut gz3 = Vec::new();
    gz3.extend_from_slice(&gz1);
    gz3.extend_from_slice(&gz1);
    gz3.extend_from_slice(&gz1);

    for (label, gz, want_m) in [("single_0b", &gz1, 1usize), ("triple_0b", &gz3, 3usize)] {
        let p = pad_input(gz);
        for &t in &[1usize, 2, 4, 10] {
            let (out, st) = decode_fresh_pay_once_stats(&p, gz.len(), t, 64 * 1024)
                .unwrap_or_else(|e| panic!("{label} t={t}: {e}"));
            assert!(out.is_empty(), "{label} t={t}");
            assert_eq!(st.members, want_m, "{label} t={t}");
        }
    }
}

#[test]
fn strict_rfc1952_headers_truncation_and_trailing_garbage() {
    let payload =
        b"Pay-once RFC 1952 strict boundary verification payload 0123456789.\n".repeat(120);
    let deflate = miniz_oxide::deflate::compress_to_vec(&payload, 6);
    let opts = GzipOpts {
        fextra: Some(b"PO\x02\x00OK"),
        fname: Some(b"pay_once.bin"),
        fcomment: Some(b"strict test"),
        fhcrc: true,
        ..GzipOpts::default()
    };
    let gz = wrap_gzip(&deflate, &payload, &opts);
    let padded = pad_input(&gz);

    for &t in &[1usize, 2, 4, 10] {
        let (out, n) = decode_fresh_pay_once(&padded, gz.len(), t, 64 * 1024).unwrap();
        assert_eq!(n as usize, payload.len());
        assert_eq!(out, payload);

        let mut g = gz.clone();
        g.extend_from_slice(b"junk");
        let gp = pad_input(&g);
        assert!(decode_fresh_pay_once(&gp, g.len(), t, 16 * 1024).is_err());

        let mut bad_crc = gz.clone();
        let len = bad_crc.len();
        bad_crc[len - 8] ^= 0xff;
        let cp = pad_input(&bad_crc);
        assert!(decode_fresh_pay_once(&cp, bad_crc.len(), t, 16 * 1024).is_err());

        let mut small_isize = gz.clone();
        small_isize[len - 4..len].copy_from_slice(&17u32.to_le_bytes());
        let sp = pad_input(&small_isize);
        assert!(decode_fresh_pay_once(&sp, small_isize.len(), t, 16 * 1024).is_err());

        let mut bomb_isize = gz.clone();
        bomb_isize[len - 4..len].copy_from_slice(&0xffff_ffffu32.to_le_bytes());
        let bp = pad_input(&bomb_isize);
        assert!(decode_fresh_pay_once(&bp, bomb_isize.len(), t, 16 * 1024).is_err());
    }
}

#[test]
fn valid_high_ratio_overflow_and_spill_stitch_exact() {
    // 1. 4 MiB repeated pattern (~340:1 ratio) triggers `decode_front_direct` extra_segs overflow.
    let mut raw = Vec::with_capacity(4 * 1024 * 1024);
    for i in 0..(4 * 1024 * 1024 / 16) {
        let tag = ((i >> 14) as u8) ^ 0x5a;
        raw.extend_from_slice(&[tag; 16]);
    }
    let d = miniz_oxide::deflate::compress_to_vec(&raw, 6);
    assert!(d.len() * 32 < raw.len(), "ratio must exceed 32x bomb cap");
    let gz = wrap_gzip(&d, &raw, &GzipOpts::default());
    let p = pad_input(&gz);

    for &t in &[1usize, 2, 4, 10] {
        let (out, n) = decode_fresh_pay_once(&p, gz.len(), t, 16 * 1024)
            .unwrap_or_else(|e| panic!("high-ratio valid spill failed t={t}: {e}"));
        assert_eq!(n as usize, raw.len());
        assert_eq!(out, raw);
    }

    // 2. Multi-chunk single-scope `ReplayDest::Spill` test:
    //    Create a > 128 KiB compressed stream with multiple dynamic chunks AND > 32:1 total
    //    expansion so `bomb_safe_prealloc_cap` is strictly smaller than total output AND Pass-2
    //    chunks explicitly trigger `ReplayDest::Spill`!
    let mut raw_big = Vec::with_capacity(14 * 1024 * 1024);
    let mut seed = 0x5111_5111_u64;
    for _ in 0..8 {
        // 16 KiB high-entropy ASCII + 1.5 MiB repeated bytes per segment -> ~12.1 MiB raw in ~130 KiB gz!
        for _ in 0..16_384 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            raw_big.push(b"0123456789ABCDEF"[(seed as usize) & 15]);
        }
        let fill = ((seed >> 8) as u8) | 0x40;
        raw_big.extend(std::iter::repeat_n(fill, 1_500_000));
    }
    let d_big = miniz_oxide::deflate::compress_to_vec(&raw_big, 6);
    assert!(
        d_big.len() >= 80 * 1024 && d_big.len() * 32 < raw_big.len(),
        "gz={} raw={}",
        d_big.len(),
        raw_big.len()
    );
    let gz_big = wrap_gzip(&d_big, &raw_big, &GzipOpts::default());
    let p_big = pad_input(&gz_big);
    for &t in &[1usize, 2, 4, 10, 20] {
        let (out, st) = decode_fresh_pay_once_stats(&p_big, gz_big.len(), t, 16 * 1024)
            .unwrap_or_else(|e| panic!("multi-chunk valid spill failed t={t}: {e}"));
        assert_eq!(out.len(), raw_big.len());
        assert_eq!(out, raw_big);
        if t == 4 {
            assert_eq!(
                st.path, "single_scope_pay_once",
                "must exercise single-scope path"
            );
            assert!(
                st.spills > 0,
                "must exercise ReplayDest::Spill / extra_segs (spills={})",
                st.spills
            );
        }
    }
}

#[test]
fn multi_member_bomb_global_budget_rejected_without_oom() {
    // Blocker 3 regression: 40-member BGZF bomb where each member expands to 2 MiB zeros (~80 MiB total)
    // in ~80 KiB compressed (~1000:1), with Member 0 CRC corrupted -> MUST trip global Option (b) cap
    // and return Err("CRC-32 mismatch") cleanly without allocating 40 x 64 MiB!
    let zeros = vec![0u8; 2 * 1024 * 1024];
    let good_m = make_bgzf_member(&zeros);
    let mut bad_m0 = good_m.clone();
    let mlen = bad_m0.len();
    bad_m0[mlen - 8] ^= 0xff; // corrupt Member 0 CRC!

    let mut bomb = bad_m0;
    for _ in 1..40 {
        bomb.extend_from_slice(&good_m);
    }
    let p = pad_input(&bomb);
    for &t in &[1usize, 2, 4, 10, 20] {
        let err = decode_fresh_pay_once(&p, bomb.len(), t, 64 * 1024)
            .expect_err("multi-member bomb with bad CRC MUST fail");
        assert_eq!(err, "CRC-32 mismatch", "t={t} got {err}");
    }
}

#[test]
fn cross_member_corrupt_backref_distance_rejected() {
    let m1_raw = vec![b'A'; 100];
    let m1_gz = wrap_gzip(
        &miniz_oxide::deflate::compress_to_vec(&m1_raw, 6),
        &m1_raw,
        &GzipOpts::default(),
    );
    let mut bw = BitWriter::new();
    bw.fixed_block(true, &[Op::Match(5, 10)]);
    let m2_deflate = bw.finish();
    let m2_gz = wrap_gzip(&m2_deflate, b"AAAAA", &GzipOpts::default());

    let mut combined = m1_gz;
    combined.extend_from_slice(&m2_gz);
    let p = pad_input(&combined);

    for &t in &[1usize, 2, 4, 10] {
        let err = decode_fresh_pay_once(&p, combined.len(), t, 16 * 1024)
            .expect_err("MUST reject cross-member distance leak!");
        assert_eq!(
            err, "distance too far back",
            "unexpected error at t={t}: {err}"
        );
    }
}

#[test]
fn pure_stored_and_mixed_stored_dynamic_exact() {
    let mut seed = 0x5704_ED00_1234_5678u64;
    let mut raw = vec![0u8; 512 * 1024 + 123];
    for b in &mut raw {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        *b = seed as u8;
    }
    let d_stored = miniz_oxide::deflate::compress_to_vec(&raw, 0);
    let gz_stored = wrap_gzip(&d_stored, &raw, &GzipOpts::default());
    let p_stored = pad_input(&gz_stored);

    for &t in &[1usize, 2, 4, 10] {
        let (out, st) =
            decode_fresh_pay_once_stats(&p_stored, gz_stored.len(), t, 64 * 1024).unwrap();
        assert_eq!(st.path, "pure_stored");
        assert_eq!(out, raw);
    }

    let mut bad_nlen = gz_stored;
    bad_nlen[13] ^= 0x01;
    let p_bad = pad_input(&bad_nlen);
    for &t in &[1usize, 2, 4, 10, 20] {
        assert!(decode_fresh_pay_once(&p_bad, bad_nlen.len(), t, 64 * 1024).is_err());
    }
}

#[test]
fn bgzf_valid_and_corrupt_bc_handling() {
    let alpha = b"ACGTNacgtn0123456789\t:@#_-;=\n";
    let mut seed = 0xB62F_0001_2026_1227u64;
    let mut bgzf = Vec::new();
    let mut expected = Vec::new();
    for _ in 0..24usize {
        let mut chunk = vec![0u8; 48 * 1024];
        for b in &mut chunk {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            *b = alpha[(seed as usize) % alpha.len()];
        }
        expected.extend_from_slice(&chunk);
        bgzf.extend_from_slice(&make_bgzf_member(&chunk));
    }
    let p = pad_input(&bgzf);
    for &t in &[1usize, 2, 4, 10] {
        let (out, st) = decode_fresh_pay_once_stats(&p, bgzf.len(), t, 64 * 1024).unwrap();
        assert_eq!(out, expected);
        assert_eq!(st.members, 24);
        if t >= 2 {
            assert_eq!(st.path, "shape2_parallel_calloc");
        }
    }

    let mut bgzf_hi = Vec::new();
    let mut expected_hi = Vec::new();
    for i in 0..24usize {
        let chunk =
            format!("BGZF record #{i:04}: payload-alpha-beta-gamma-0123456789\n").repeat(800);
        expected_hi.extend_from_slice(chunk.as_bytes());
        bgzf_hi.extend_from_slice(&make_bgzf_member(chunk.as_bytes()));
    }
    let p_hi = pad_input(&bgzf_hi);
    let (out_hi, st_hi) = decode_fresh_pay_once_stats(&p_hi, bgzf_hi.len(), 4, 64 * 1024).unwrap();
    assert_eq!(out_hi, expected_hi);
    assert_eq!(st_hi.path, "shape2_option_b");

    let mut bogus_bc = bgzf;
    bogus_bc[16] = 0x34;
    bogus_bc[17] = 0x12;
    let pb = pad_input(&bogus_bc);
    for &t in &[1usize, 2, 4, 10, 20] {
        let (out, _) = decode_fresh_pay_once(&pb, bogus_bc.len(), t, 64 * 1024).unwrap();
        assert_eq!(out, expected);
    }
}

#[test]
fn shape1_lead2b_and_trailing_member_exact() {
    let alpha = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789{}[],: \n";
    let mut seed = 0x1EAD_2B00_9988_7766u64;
    let mut big = vec![0u8; 2 * 1024 * 1024];
    for b in &mut big {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        *b = alpha[(seed as usize) % alpha.len()];
    }
    let lead = b"[\n";
    let trail = b"]\n";
    let mut gz = Vec::new();
    gz.extend_from_slice(&wrap_gzip(
        &miniz_oxide::deflate::compress_to_vec(lead, 6),
        lead,
        &GzipOpts::default(),
    ));
    gz.extend_from_slice(&wrap_gzip(
        &miniz_oxide::deflate::compress_to_vec(&big, 6),
        &big,
        &GzipOpts::default(),
    ));
    gz.extend_from_slice(&wrap_gzip(
        &miniz_oxide::deflate::compress_to_vec(trail, 6),
        trail,
        &GzipOpts::default(),
    ));
    let mut expected = Vec::new();
    expected.extend_from_slice(lead);
    expected.extend_from_slice(&big);
    expected.extend_from_slice(trail);
    let p = pad_input(&gz);

    for &t in &[1usize, 2, 4, 10] {
        let (out, st) = decode_fresh_pay_once_stats(&p, gz.len(), t, 256 * 1024).unwrap();
        assert_eq!(out, expected);
        assert_eq!(st.members, 3);
    }
}

#[test]
fn fake_embedded_gzip_and_back_to_back_headers_exact() {
    let fake_hdr: [u8; 17] = [
        0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03, 0x01, 0x02, 0x00, 0xfd, 0xff,
        b'A', b'B',
    ];
    let fake_dyn = make_fake_dynamic_header_bytes();

    let mut seed = 0xFA4E_1234_5678_9ABCu64;
    let mut raw_stored = vec![0u8; 2 * 1024 * 1024];
    for b in &mut raw_stored {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        *b = seed as u8;
    }
    raw_stored[400_000..400_000 + fake_hdr.len()].copy_from_slice(&fake_hdr);
    raw_stored[900_000..900_000 + fake_dyn.len()].copy_from_slice(&fake_dyn);
    let gz_s = wrap_gzip(
        &miniz_oxide::deflate::compress_to_vec(&raw_stored, 0),
        &raw_stored,
        &GzipOpts::default(),
    );
    let ps = pad_input(&gz_s);
    for &t in &[1usize, 2, 4, 10] {
        let (out, _) = decode_fresh_pay_once(&ps, gz_s.len(), t, 256 * 1024).unwrap();
        assert_eq!(out, raw_stored);
    }

    // Back-to-back fake gzip headers within < eff_cb followed by 3 MiB dynamic tail (Warning 5).
    // Test both: (a) 2 fake headers (spans=3 < t=4, last span > 65%) -> enters single_scope_pay_once
    // directly with provisional_cand and exercises resolve_target's back-to-back fake-header loop;
    // (b) 3 fake headers (spans=4 >= t=4) -> enters shape2_b_recovered and still decodes in parallel.
    for n_fakes in [2usize, 3usize] {
        let mut raw_dyn = Vec::with_capacity(4 * 1024 * 1024);
        let mut blk = vec![0u8; 600_000];
        for b in &mut blk {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            *b = seed as u8;
        }
        blk[4_000..4_000 + fake_hdr.len()].copy_from_slice(&fake_hdr);
        blk[80_000..80_000 + fake_hdr.len()].copy_from_slice(&fake_hdr);
        if n_fakes == 3 {
            blk[160_000..160_000 + fake_hdr.len()].copy_from_slice(&fake_hdr);
        }
        raw_dyn.extend_from_slice(&blk);
        let alpha = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut dyn_tail = vec![0u8; 3 * 1024 * 1024];
        for b in &mut dyn_tail {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            *b = alpha[(seed as usize) % alpha.len()];
        }
        raw_dyn.extend_from_slice(&dyn_tail);
        let gz_d = wrap_gzip(
            &miniz_oxide::deflate::compress_to_vec(&raw_dyn, 6),
            &raw_dyn,
            &GzipOpts::default(),
        );
        let pd = pad_input(&gz_d);
        for &t in &[1usize, 2, 4, 10] {
            let (out, st) = decode_fresh_pay_once_stats(&pd, gz_d.len(), t, 256 * 1024).unwrap();
            assert_eq!(out, raw_dyn);
            if t == 4 {
                if n_fakes == 2 {
                    assert_eq!(
                        st.path, "single_scope_pay_once",
                        "2 fake headers must exercise direct single_scope_pay_once Warning 5 path"
                    );
                }
                assert!(
                    st.chunks_kept >= 2,
                    "must preserve parallelism past {n_fakes} back-to-back fake headers (path={}, kept={})",
                    st.path,
                    st.chunks_kept
                );
            }
        }
    }
}

#[test]
fn rfc1951_incomplete_and_single_sym_huffman_parity() {
    let build_dyn_block = |lit_lens: &[u8; 257], dist_lens: &[u8]| -> Vec<u8> {
        let mut bits: Vec<bool> = Vec::new();
        let push = |bits: &mut Vec<bool>, val: u32, n: u32| {
            for i in 0..n {
                bits.push(((val >> i) & 1) != 0);
            }
        };
        push(&mut bits, 1, 1);
        push(&mut bits, 2, 2);
        let hlit = 257u32;
        let hdist = dist_lens.len() as u32;
        let hclen = 19u32;
        push(&mut bits, hlit - 257, 5);
        push(&mut bits, hdist - 1, 5);
        push(&mut bits, hclen - 4, 4);
        let order = [
            16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
        ];
        let mut pl = [0u8; 19];
        pl[0] = 1;
        pl[2] = 2;
        pl[1] = 2;
        for &idx in &order {
            push(&mut bits, pl[idx] as u32, 3);
        }
        let emit_pre = |bits: &mut Vec<bool>, l: u8| match l {
            0 => push(bits, 0b0, 1),
            1 => push(bits, 0b01, 2),
            2 => push(bits, 0b11, 2),
            _ => unreachable!(),
        };
        for &l in lit_lens.iter() {
            emit_pre(&mut bits, l);
        }
        for &l in dist_lens.iter() {
            emit_pre(&mut bits, l);
        }
        push(&mut bits, 0, lit_lens[256] as u32);
        let mut out = vec![0u8; (bits.len() + 7) / 8];
        for (i, &b) in bits.iter().enumerate() {
            if b {
                out[i / 8] |= 1 << (i % 8);
            }
        }
        out
    };

    let mut lit_1s2 = [0u8; 257];
    lit_1s2[256] = 2;
    let gz_1s2 = wrap_gzip(
        &build_dyn_block(&lit_1s2, &[0u8]),
        b"",
        &GzipOpts::default(),
    );

    let mut lit_2s2 = [0u8; 257];
    lit_2s2[0] = 2;
    lit_2s2[256] = 2;
    let gz_2s2 = wrap_gzip(
        &build_dyn_block(&lit_2s2, &[0u8]),
        b"",
        &GzipOpts::default(),
    );

    let mut lit_ok = [0u8; 257];
    lit_ok[256] = 1;
    let gz_dist0 = wrap_gzip(&build_dyn_block(&lit_ok, &[0u8]), b"", &GzipOpts::default());
    let gz_dist1 = wrap_gzip(&build_dyn_block(&lit_ok, &[1u8]), b"", &GzipOpts::default());

    for &t in &[1usize, 2, 4, 10, 20] {
        for gz in [&gz_1s2, &gz_2s2] {
            let p = pad_input(gz);
            assert!(decode_fresh_pay_once(&p, gz.len(), t, 16 * 1024).is_err());
        }
        for gz in [&gz_dist0, &gz_dist1] {
            let p = pad_input(gz);
            let (out, n) = decode_fresh_pay_once(&p, gz.len(), t, 16 * 1024).unwrap();
            assert_eq!((out.len(), n), (0, 0));
        }
    }
}

#[test]
fn spectest_random_streams_and_w3_parity() {
    let mut seed = 0x5DEC_7E57_2026_1227u64;
    let next_u64 = |s: &mut u64| -> u64 {
        *s ^= *s << 13;
        *s ^= *s >> 7;
        *s ^= *s << 17;
        *s
    };

    for case in 0..32usize {
        let n_members = 1 + (case % 4);
        let mut gz = Vec::new();
        let mut raw = Vec::new();
        for m in 0..n_members {
            let len = match (case + m) % 5 {
                0 => 0,
                1 => (next_u64(&mut seed) as usize % 64) + 1,
                2 => (next_u64(&mut seed) as usize % 40_000) + 100,
                3 => 120_000 + (next_u64(&mut seed) as usize % 60_000),
                _ => 260_000,
            };
            let mut buf = vec![0u8; len];
            let kind = (case + m * 3) % 4;
            for (i, b) in buf.iter_mut().enumerate() {
                *b = match kind {
                    0 => ((i / 7) as u8).wrapping_mul(13),
                    1 => {
                        b"abcdefghijklmnopqrstuvwxyz0123456789\n"[next_u64(&mut seed) as usize % 37]
                    }
                    2 => next_u64(&mut seed) as u8,
                    _ => {
                        if (i % 19) < 12 {
                            b'X'
                        } else {
                            (next_u64(&mut seed) as u8) & 0x3f
                        }
                    }
                };
            }
            let lvl = match (case + m) % 3 {
                0 => 0u8,
                1 => 1u8,
                _ => 6u8,
            };
            let d = miniz_oxide::deflate::compress_to_vec(&buf, lvl);
            gz.extend_from_slice(&wrap_gzip(&d, &buf, &GzipOpts::default()));
            raw.extend_from_slice(&buf);
        }
        let p = pad_input(&gz);
        let (ref_out, _) = run_fresh(Arm::W3M3aComposed, &p, gz.len(), 4, 64 * 1024).unwrap();
        assert_eq!(ref_out, raw);
        for &t in &[1usize, 2, 4, 10, 20] {
            let (out, n) = decode_fresh_pay_once(&p, gz.len(), t, 32 * 1024)
                .unwrap_or_else(|e| panic!("spectest case={case} t={t}: {e}"));
            assert_eq!(n as usize, raw.len());
            assert_eq!(out, raw, "spectest byte mismatch case={case} t={t}");
        }
    }
}

/// Ported from W5 `#32` (`230aa59`): a gzip member whose match reaches `dist` back after `pre`
/// stored bytes and `hello`, then `tail`. CRC-32 and ISIZE match zero-filled history before the
/// member's start, so only a strict distance-vs-member-offset check can refuse invalid cases.
fn far_distance_member(empties: usize, pre: &[u8], dist: usize, tail: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let mut raw = Vec::new();
    let mut w = BitWriter::new();
    if !pre.is_empty() {
        w.stored_block(false, pre);
        raw.extend_from_slice(pre);
    }
    for _ in 0..empties {
        w.stored_block(false, &[]);
    }
    w.put_bits(0, 1);
    w.put_bits(1, 2);
    for &c in b"hello" {
        w.fixed_lit(c as u16);
        raw.push(c);
    }
    w.fixed_match(3, dist);
    for _ in 0..3 {
        raw.push(if dist <= raw.len() {
            raw[raw.len() - dist]
        } else {
            0
        });
    }
    w.fixed_lit(256);
    w.stored_block(false, &[]);
    let mut deflate = w.finish();
    deflate.extend_from_slice(&miniz_oxide::deflate::compress_to_vec(tail, 6));
    raw.extend_from_slice(tail);
    (wrap_gzip(&deflate, &raw, &GzipOpts::default()), raw)
}

#[test]
fn fault_1_match_before_member_start_refused() {
    const WIN: usize = 32_768;
    let mut seed = 0x5735_FA2D_1574u64;
    let mut noise = |n: usize| -> Vec<u8> {
        (0..n)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                b'a' + (seed >> 32) as u8 % 26
            })
            .collect()
    };
    let tails = [noise(2_500_000), noise(1_000)];
    let pre = noise(WIN);
    let good = far_distance_member(0, &[], 5, &tails[0]);
    assert!(good.0.len() > 1024 * 1024);

    let cases = [
        (0, 0, 5, true),
        (0, 0, 6, false),
        (0, 0, 1000, false),
        (0, 0, WIN, false),
        (0, 20_000, WIN, false),
        (0, WIN - 6, WIN, false),
        (0, WIN - 5, WIN, true),
        (0, WIN, WIN, true),
        (300_000, 0, 5, true),
        (300_000, 0, 6, false),
        (300_000, 20_000, 20_005, true),
        (300_000, 20_000, 20_006, false),
    ];
    for ((empties, npre, dist, valid), tail) in cases
        .into_iter()
        .flat_map(|c| tails.iter().map(move |t| (c, t)))
    {
        let one = far_distance_member(empties, &pre[..npre], dist, tail);
        let two = (
            [&good.0[..], &one.0].concat(),
            [&good.1[..], &one.1].concat(),
        );
        // Also cover Shape 1 tiny leading member + far-distance second member
        let tiny_raw = b"[\n".to_vec();
        let tiny_gz = wrap_gzip(
            &miniz_oxide::deflate::compress_to_vec(&tiny_raw, 6),
            &tiny_raw,
            &GzipOpts::default(),
        );
        let shape1 = (
            [&tiny_gz[..], &one.0].concat(),
            [&tiny_raw[..], &one.1].concat(),
        );
        for (label, (gz, raw)) in [("single", one), ("shape2", two), ("shape1", shape1)] {
            let p = pad_input(&gz);
            for &t in &[1usize, 2, 4, 10] {
                let res = decode_fresh_pay_once(&p, gz.len(), t, 1024 * 1024);
                let ctx = format!(
                    "FAULT-1 {label} t={t} empties={empties} pre={npre} dist={dist} tail={}",
                    tail.len()
                );
                if valid {
                    let (out, n) = res.unwrap_or_else(|e| panic!("{ctx}: unexpected err {e}"));
                    assert_eq!(n as usize, raw.len(), "{ctx}: len");
                    assert_eq!(out, raw, "{ctx}: bytes");
                } else {
                    assert!(res.is_err(), "{ctx}: invalid distance was accepted");
                }
            }
        }
    }
}

#[test]
fn fault_2_bgzf_bfinal_single_block_members_parity_and_fast() {
    let mut seed = 0xB62F_2026_1227u64;
    let mut next_byte = || -> u8 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        b'a' + (seed >> 40) as u8 % 16
    };
    let make_bgzf_member = |data: &[u8]| -> Vec<u8> {
        let body = miniz_oxide::deflate::compress_to_vec(data, 6);
        let bsize = (body.len() + 25) as u16;
        let mut out = Vec::with_capacity(18 + body.len() + 8);
        out.extend_from_slice(&[
            0x1f, 0x8b, 0x08, 0x04, 0, 0, 0, 0, 0, 0xff, 0x06, 0x00, b'B', b'C', 0x02, 0x00,
        ]);
        out.extend_from_slice(&bsize.to_le_bytes());
        out.extend_from_slice(&body);
        out.extend_from_slice(&crc32fast::hash(data).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out
    };

    for &n_members in &[128usize, 256] {
        let mut gz = Vec::new();
        let mut raw = Vec::new();
        for _ in 0..n_members {
            let chunk: Vec<u8> = (0..65_280).map(|_| next_byte()).collect();
            gz.extend_from_slice(&make_bgzf_member(&chunk));
            raw.extend_from_slice(&chunk);
        }
        // Empty BGZF EOF member, matching limits.py
        gz.extend_from_slice(&make_bgzf_member(&[]));
        let p = pad_input(&gz);
        for &t in &[1usize, 2, 4, 10] {
            let t0 = std::time::Instant::now();
            let (out, st) = decode_fresh_pay_once_stats(&p, gz.len(), t, 1024 * 1024)
                .unwrap_or_else(|e| panic!("FAULT-2 bgzf n={n_members} t={t}: {e}"));
            let elapsed_ms = t0.elapsed().as_secs_f64() * 1e3;
            assert_eq!(out, raw, "FAULT-2 byte mismatch n={n_members} t={t}");
            assert_eq!(
                st.members,
                n_members + 1,
                "FAULT-2 member count n={n_members} t={t}"
            );
            assert!(
                elapsed_ms < 2_000.0,
                "FAULT-2 O(M^2) regression? n={n_members} t={t} took {elapsed_ms:.1} ms"
            );
        }
    }
}

/// Ported directly from `docs/journal/2026-12-27-i9-physical-result/limits.py`:
/// builds `inc-good.gz`, `inc-lit.gz`, and `inc-dist.gz` with matching CRC-32 and ISIZE.
fn make_limits_incomplete_gz(kind: &str, noise_len: usize) -> (Vec<u8>, Vec<u8>) {
    fn canon(lens: &[u8]) -> Vec<(u32, u8)> {
        let mut code = 0u32;
        let mut out = vec![(0u32, 0u8); lens.len()];
        for n in 1u8..=15 {
            code <<= 1;
            for (i, &x) in lens.iter().enumerate() {
                if x == n {
                    out[i] = (code, n);
                    code += 1;
                }
            }
        }
        out
    }
    fn put_code(w: &mut BitWriter, code: u32, n: u8) {
        let mut rev = 0u32;
        for i in 0..n {
            rev = (rev << 1) | ((code >> i) & 1);
        }
        w.put_bits(rev, n as u32);
    }

    let mut seed = 0x1234_5678_9ABC_DEF0u64;
    let mut raw: Vec<u8> = (0..noise_len)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 24) as u8
        })
        .collect();

    let mut w = BitWriter::new();
    for chunk in raw.chunks(65_535) {
        w.stored_block(false, chunk);
    }

    let mut ll = [0u8; 258];
    for &c in b"abcdef" {
        ll[c as usize] = 3;
    }
    ll[256] = 3;
    ll[257] = 3;
    let mut dl: Vec<u8> = vec![1, 1];
    if kind == "lit" {
        ll[b'f' as usize] = 0; // 7 codes of 3 bits: incomplete literal/length tree
    }
    if kind == "dist" {
        dl = vec![2, 2, 2]; // 3 codes of 2 bits: incomplete distance tree
    }

    // Dynamic block header (BFINAL=1, BTYPE=2)
    w.put_bits(1, 1);
    w.put_bits(2, 2);
    w.put_bits((ll.len() - 257) as u32, 5);
    w.put_bits((dl.len() - 1) as u32, 5);
    w.put_bits(15, 4);
    let order = [
        16usize, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let mut pl = [0u8; 19];
    for slot in &mut pl[..16] {
        *slot = 4; // complete: 16 codes of 4 bits
    }
    for &s in &order {
        w.put_bits(pl[s] as u32, 3);
    }
    let pc = canon(&pl);
    for &x in ll.iter().chain(dl.iter()) {
        let (c, n) = pc[x as usize];
        put_code(&mut w, c, n);
    }
    let lc = canon(&ll);
    let dc = canon(&dl);
    let mut text = Vec::new();
    for _ in 0..50 {
        for &c in b"abcde" {
            let (code, n) = lc[c as usize];
            put_code(&mut w, code, n);
            text.push(c);
        }
    }
    let (mc, mn) = lc[257];
    put_code(&mut w, mc, mn);
    let (dcode, dn) = dc[1];
    put_code(&mut w, dcode, dn);
    for _ in 0..3 {
        let b = text[text.len() - 2];
        text.push(b);
    }
    for &c in b"edcba" {
        let (code, n) = lc[c as usize];
        put_code(&mut w, code, n);
        text.push(c);
    }
    let (ec, en) = lc[256];
    put_code(&mut w, ec, en);
    raw.extend_from_slice(&text);
    let deflate = w.finish();
    (wrap_gzip(&deflate, &raw, &GzipOpts::default()), raw)
}

#[test]
fn fault_3_incomplete_dynamic_huffman_limits_py_parity() {
    let (gz_good, raw_good) = make_limits_incomplete_gz("good", 300_000);
    let (gz_lit, _) = make_limits_incomplete_gz("lit", 300_000);
    let (gz_dist, _) = make_limits_incomplete_gz("dist", 300_000);

    // Note: use cb=64 KiB as well as 1 MiB so multi-thread Pass1Worker definitely decodes the
    // trailing dynamic block alongside DirectSliceDecoder (t=1).
    for &cb in &[64 * 1024usize, 1024 * 1024] {
        for &t in &[1usize, 2, 4, 10] {
            let pg = pad_input(&gz_good);
            let (out, _) = decode_fresh_pay_once(&pg, gz_good.len(), t, cb)
                .unwrap_or_else(|e| panic!("FAULT-3 inc-good t={t} cb={cb}: {e}"));
            assert_eq!(out, raw_good, "FAULT-3 inc-good bytes t={t} cb={cb}");

            for (name, gz) in [("inc-lit", &gz_lit), ("inc-dist", &gz_dist)] {
                let p = pad_input(gz);
                let res = decode_fresh_pay_once(&p, gz.len(), t, cb);
                assert!(
                    res.is_err(),
                    "FAULT-3 {name} was accepted at t={t} cb={cb} (matching CRC must NOT bypass completeness)"
                );
            }
        }
    }
}
