#![forbid(unsafe_code)]
//! Comprehensive safe-Rust parity, adversarial, spill, bomb, multi-member, BGZF, fake-header,
//! and cross-member isolation tests for `pay_once_fresh`.

use upigz_fresh_pay_once::pay_once::{decode_fresh_pay_once, decode_fresh_pay_once_stats};
use upigz_integration_candidate::adversarial_suite;
use upigz_integration_candidate::bitwriter::{
    make_fake_dynamic_header_bytes, wrap_gzip, BitWriter, GzipOpts, Op,
};
use upigz_w5_candidate::{pad_input, run_fresh, Arm};

fn make_bgzf_member(payload: &[u8]) -> Vec<u8> {
    let deflate = miniz_oxide::deflate::compress_to_vec(payload, 6);
    // BGZF header: 10B base + XLEN=6 + BC subfield (SI1='B', SI2='C', SLEN=2, BSIZE=total-1).
    let total_len = 10 + 2 + 6 + deflate.len() + 8;
    let bsize = (total_len - 1) as u16;
    let mut out = Vec::with_capacity(total_len);
    out.extend_from_slice(&[0x1f, 0x8b, 0x08, 0x04, 0, 0, 0, 0, 0, 0xff]);
    out.extend_from_slice(&6u16.to_le_bytes()); // XLEN = 6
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

#[test]
fn baseline_545_adversarial_suite_zero_gaps() {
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
    let payload = b"Pay-once RFC 1952 strict boundary verification payload 0123456789.\n".repeat(120);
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

        // Truncated at critical offsets including `gz.len() - 1` (trailing zero `IN_PAD` never read!).
        for cut in [
            0usize,
            1,
            5,
            9,
            10,
            gz.len() - 9,
            gz.len() - 8,
            gz.len() - 4,
            gz.len() - 1,
        ] {
            let tp = pad_input(&gz[..cut]);
            assert!(
                decode_fresh_pay_once(&tp, cut, t, 16 * 1024).is_err(),
                "expected Err for cut={cut} t={t}"
            );
        }

        // Trailing garbage rejected.
        let mut g = gz.clone();
        g.extend_from_slice(b"junk");
        let gp = pad_input(&g);
        assert!(decode_fresh_pay_once(&gp, g.len(), t, 16 * 1024).is_err());

        // CRC mismatch rejected.
        let mut bad_crc = gz.clone();
        let len = bad_crc.len();
        bad_crc[len - 8] ^= 0xff;
        let cp = pad_input(&bad_crc);
        assert!(decode_fresh_pay_once(&cp, bad_crc.len(), t, 16 * 1024).is_err());

        // ISIZE mismatch (too small & too large) rejected.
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
    // 4 MiB of repeated pattern compresses to ~12 KiB (~340:1 ratio) so `bomb_safe_prealloc_cap`
    // (32x gz = ~384 KiB) is strictly smaller than 4 MiB, exercising real valid overflow/spill
    // stitching in `decode_front_direct` AND `ReplayDest::Spill`!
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

    // Now test multi-chunk spill specifically: > 256 KiB compressed with > 32:1 expansion so
    // the parallel single-scope engine runs multiple chunks AND spills into `ReplayDest::Spill`!
    let mut raw_big = Vec::with_capacity(16 * 1024 * 1024);
    let mut seed = 0x5111_5111_u64;
    // 100 KiB incompressible seed + 15 MiB highly compressible tail -> gz ~ 120 KiB, raw ~ 15.1 MiB (> 32*gz!)
    for _ in 0..100_000 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        raw_big.push(seed as u8);
    }
    raw_big.resize(15 * 1024 * 1024, b'Z');
    let d_big = miniz_oxide::deflate::compress_to_vec(&raw_big, 6);
    assert!(d_big.len() > 64 * 1024 && d_big.len() * 32 < raw_big.len());
    let gz_big = wrap_gzip(&d_big, &raw_big, &GzipOpts::default());
    let p_big = pad_input(&gz_big);
    for &t in &[1usize, 2, 4] {
        let (out, st) = decode_fresh_pay_once_stats(&p_big, gz_big.len(), t, 32 * 1024)
            .unwrap_or_else(|e| panic!("multi-chunk valid spill failed t={t}: {e}"));
        assert_eq!(out.len(), raw_big.len());
        assert_eq!(out, raw_big);
        assert!(st.out_bytes as usize == raw_big.len());
    }
}

#[test]
fn cross_member_corrupt_backref_distance_rejected() {
    // Member 1: valid 100 bytes of 'A'.
    let m1_raw = vec![b'A'; 100];
    let m1_gz = wrap_gzip(
        &miniz_oxide::deflate::compress_to_vec(&m1_raw, 6),
        &m1_raw,
        &GzipOpts::default(),
    );

    // Member 2: invalid fixed-Huffman block whose VERY FIRST symbol is a back-reference
    // with dist=10, len=5 at o=0! A leaky decoder checking `dst > o_global` would read from
    // Member 1 instead of returning `Err("distance too far back")`.
    let mut bw = BitWriter::new();
    bw.fixed_block(true, &[Op::Match(5, 10)]);
    let m2_deflate = bw.finish();
    let m2_gz = wrap_gzip(&m2_deflate, b"AAAAA", &GzipOpts::default());

    let mut combined = m1_gz.clone();
    combined.extend_from_slice(&m2_gz);
    let p = pad_input(&combined);

    for &t in &[1usize, 2, 4, 10] {
        let err = decode_fresh_pay_once(&p, combined.len(), t, 16 * 1024)
            .expect_err("MUST reject cross-member distance leak!");
        assert_eq!(err, "distance too far back", "unexpected error at t={t}: {err}");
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
        let (out, st) = decode_fresh_pay_once_stats(&p_stored, gz_stored.len(), t, 64 * 1024).unwrap();
        assert_eq!(st.path, "pure_stored");
        assert_eq!(out, raw);
    }

    // Corrupt NLEN in stored block must be rejected!
    let mut bad_nlen = gz_stored.clone();
    bad_nlen[13] ^= 0x01;
    let p_bad = pad_input(&bad_nlen);
    for &t in &[1usize, 2, 4] {
        assert!(decode_fresh_pay_once(&p_bad, bad_nlen.len(), t, 64 * 1024).is_err());
    }
}

#[test]
fn bgzf_valid_and_corrupt_bc_handling() {
    // 1. Realistic ~4:1 BGZF members -> must take Rule B1 Option (a) `shape2_parallel_calloc`.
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

    // 2. Extreme >200:1 repetitive BGZF members -> Rule B1 bomb guard routes to `shape2_option_b` cleanly.
    let mut bgzf_hi = Vec::new();
    let mut expected_hi = Vec::new();
    for i in 0..24usize {
        let chunk = format!("BGZF record #{i:04}: payload-alpha-beta-gamma-0123456789\n").repeat(800);
        expected_hi.extend_from_slice(chunk.as_bytes());
        bgzf_hi.extend_from_slice(&make_bgzf_member(chunk.as_bytes()));
    }
    let p_hi = pad_input(&bgzf_hi);
    let (out_hi, st_hi) = decode_fresh_pay_once_stats(&p_hi, bgzf_hi.len(), 4, 64 * 1024).unwrap();
    assert_eq!(out_hi, expected_hi);
    assert_eq!(st_hi.path, "shape2_option_b");

    // 3. Bogus BSIZE in BGZF FEXTRA: valid RFC 1952 gzip (since FEXTRA is opaque to RFC 1952!),
    // so decoder MUST fall back cleanly and still decode exact output without panicking!
    let mut bogus_bc = bgzf.clone();
    // Corrupt BSIZE in member 0 FEXTRA (bytes 16..18) to 0x1234 (still valid FEXTRA bytes!).
    bogus_bc[16] = 0x34;
    bogus_bc[17] = 0x12;
    let pb = pad_input(&bogus_bc);
    for &t in &[1usize, 2, 4] {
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
fn fake_embedded_gzip_and_dynamic_headers_exact() {
    let fake_hdr: [u8; 17] = [
        0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03, 0x01, 0x02, 0x00, 0xfd, 0xff,
        b'A', b'B',
    ];
    let fake_dyn = make_fake_dynamic_header_bytes();

    // 1. Embedded fake gzip header + fake dynamic header inside pure-stored payload.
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

    // 2. Embedded fake gzip header inside incompressible block followed by dynamic Huffman tail
    // (single member > 2.5 MiB compressed, forcing Shape 2 fail-back AND ExtendPlan!).
    let mut raw_dyn = Vec::with_capacity(4 * 1024 * 1024);
    let mut blk = vec![0u8; 600_000];
    for b in &mut blk {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        *b = seed as u8;
    }
    blk[100_000..100_000 + fake_hdr.len()].copy_from_slice(&fake_hdr);
    blk[350_000..350_000 + fake_hdr.len()].copy_from_slice(&fake_hdr);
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
        let (out, _) = decode_fresh_pay_once(&pd, gz_d.len(), t, 256 * 1024).unwrap();
        assert_eq!(out, raw_dyn);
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
        let order = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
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
    let gz_1s2 = wrap_gzip(&build_dyn_block(&lit_1s2, &[0u8]), b"", &GzipOpts::default());

    let mut lit_2s2 = [0u8; 257];
    lit_2s2[0] = 2;
    lit_2s2[256] = 2;
    let gz_2s2 = wrap_gzip(&build_dyn_block(&lit_2s2, &[0u8]), b"", &GzipOpts::default());

    let mut lit_ok = [0u8; 257];
    lit_ok[256] = 1;
    let gz_dist0 = wrap_gzip(&build_dyn_block(&lit_ok, &[0u8]), b"", &GzipOpts::default());
    let gz_dist1 = wrap_gzip(&build_dyn_block(&lit_ok, &[1u8]), b"", &GzipOpts::default());

    for &t in &[1usize, 2, 4] {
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
    // 32 deterministic random streams spanning stored, fixed, dynamic, repeated patterns,
    // short histories, overlapping matches, and multi-member concatenations.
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
                    0 => ((i / 7) as u8).wrapping_mul(13), // overlapping short-dist matches
                    1 => b"abcdefghijklmnopqrstuvwxyz0123456789\n"[next_u64(&mut seed) as usize % 37],
                    2 => next_u64(&mut seed) as u8, // incompressible
                    _ => if (i % 19) < 12 { b'X' } else { (next_u64(&mut seed) as u8) & 0x3f },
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
        for &t in &[1usize, 2, 4] {
            let (out, n) = decode_fresh_pay_once(&p, gz.len(), t, 32 * 1024)
                .unwrap_or_else(|e| panic!("spectest case={case} t={t}: {e}"));
            assert_eq!(n as usize, raw.len());
            assert_eq!(out, raw, "spectest byte mismatch case={case} t={t}");
        }
    }
}
