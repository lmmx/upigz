#![forbid(unsafe_code)]

#[path = "support/bitwriter.rs"]
#[allow(dead_code)]
mod bitwriter;
#[path = "support/suite.rs"]
#[allow(dead_code)]
mod suite;

use suite::Outcome;

#[test]
fn adversarial_545_checks() {
    let results = suite::run_all();
    assert_eq!(results.len(), 545, "expected 545 deterministic checks");

    let mut pass = 0usize;
    let mut fail = 0usize;
    let mut panic_n = 0usize;
    let mut known_gap = 0usize;
    for r in &results {
        match r.outcome {
            Outcome::Pass => pass += 1,
            Outcome::Fail => {
                fail += 1;
                eprintln!("[FAIL] {} ({}): {}", r.id, r.target, r.detail);
            }
            Outcome::Panic => {
                panic_n += 1;
                eprintln!("[PANIC] {} ({}): {}", r.id, r.target, r.detail);
            }
            Outcome::KnownGap => {
                known_gap += 1;
                eprintln!("[KNOWN_GAP] {} ({}): {}", r.id, r.target, r.detail);
            }
        }
    }
    println!("SUMMARY total={} pass={pass} fail={fail} panic={panic_n} known_gap={known_gap}", results.len());
    assert_eq!(fail, 0, "unexpected failures in 545-check adversarial suite");
    assert_eq!(panic_n, 0, "unexpected panics in 545-check adversarial suite");
    // Only fast::run::<u16> defers dist > hist to resolution time by design;
    // m3a_lin, fast_u8, fast_decode, gzip, decode_fresh, and decode_stream all pass 100%!
    for r in &results {
        if r.outcome == Outcome::KnownGap {
            assert_eq!(
                r.id, "malformed_dist_gt_hist_u8/fast_u16",
                "unexpected known gap: {}",
                r.id
            );
        }
    }
}

#[test]
fn extra_e2e_edge_cases() {
    use bitwriter::{make_fake_dynamic_header_bytes, wrap_gzip, BitWriter, GzipOpts};
    use w2_m3a_e2e::{decode_fresh, decode_fresh_stats, decode_stream, RewindSize};

    // 1. fast::decode limit <= OUT_MARGIN (322) regression: 0, 1, 4, 321, 322, 323
    for sz in [0usize, 1, 4, 321, 322, 323, 324] {
        let data: Vec<u8> = (0..sz).map(|i| (i * 17 + 3) as u8).collect();
        let def = miniz_oxide::deflate::compress_to_vec(&data, 6);
        let padded = w2_m3a_e2e::finder::pad_input(&def);
        let mut fd = w2_m3a_e2e::fast::Decoder::default();
        let mut buf = vec![0u8; sz + w2_m3a_e2e::fast::SLACK];
        let (n, _) = fd.decode(&padded, 0, &mut buf, sz).expect("fast::decode failed");
        assert_eq!(&buf[..n], &data[..], "mismatch at sz={sz}");
        // Also test full end-to-end fresh + stream across 1, 2, 4 threads
        let gz = wrap_gzip(&def, &data, &GzipOpts::default());
        for t in [1usize, 2, 4] {
            let f = decode_fresh(&gz, t, 64).expect("decode_fresh failed");
            assert_eq!(f, data, "fresh mismatch sz={sz} t={t}");
            let mut s = Vec::new();
            decode_stream(&gz, t, 64, 1, &mut s).expect("decode_stream cap=1 failed");
            assert_eq!(s, data, "stream cap=1 mismatch sz={sz} t={t}");
        }
    }

    // 2. Truncated header/body/trailer, trailing garbage, corrupt FHCRC rejected cleanly by BOTH modes
    let raw = b"hello gzip world! ".repeat(500);
    let def = miniz_oxide::deflate::compress_to_vec(&raw, 6);
    let opts = GzipOpts {
        fextra: Some(b"EX"),
        fname: Some(b"test.txt"),
        fcomment: Some(b"hello comment"),
        fhcrc: true,
        ..GzipOpts::default()
    };
    let valid_gz = wrap_gzip(&def, &raw, &opts);
    // Valid all-4-flags header passes
    assert_eq!(decode_fresh(&valid_gz, 2, 128).unwrap(), raw);
    let mut s_ok = Vec::new();
    decode_stream(&valid_gz, 2, 128, 2, &mut s_ok).unwrap();
    assert_eq!(s_ok, raw);

    // Corrupt FHCRC (2 bytes right after FCOMMENT NUL terminator)
    let hdr_len = w2_m3a_e2e::gzip::parse_header(&valid_gz, 0).unwrap();
    let mut bad_fhcrc = valid_gz.clone();
    bad_fhcrc[hdr_len - 1] ^= 0x01;
    assert!(decode_fresh(&bad_fhcrc, 2, 128).is_err());
    assert!(decode_stream(&bad_fhcrc, 2, 128, 2, &mut Vec::new()).is_err());

    // Trailing garbage rejected
    let mut trailing = valid_gz.clone();
    trailing.extend_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);
    assert!(decode_fresh(&trailing, 2, 128).is_err());
    assert!(decode_stream(&trailing, 2, 128, 2, &mut Vec::new()).is_err());

    // Truncated at various points (0..header, mid-body, trailer-1)
    for cut in [0, 1, 2, 5, 9, hdr_len - 1, valid_gz.len() / 2, valid_gz.len() - 1, valid_gz.len() - 4, valid_gz.len() - 8] {
        assert!(decode_fresh(&valid_gz[..cut], 2, 128).is_err(), "fresh accepted cut={cut}");
        assert!(decode_stream(&valid_gz[..cut], 2, 128, 2, &mut Vec::new()).is_err(), "stream accepted cut={cut}");
    }

    // 3. Flipped CRC-32 and flipped ISIZE rejected
    let mut bad_crc = valid_gz.clone();
    let len = bad_crc.len();
    bad_crc[len - 8] ^= 0x40;
    assert!(decode_fresh(&bad_crc, 2, 128).is_err());
    assert!(decode_stream(&bad_crc, 2, 128, 2, &mut Vec::new()).is_err());

    let mut bad_isize = valid_gz.clone();
    bad_isize[len - 1] ^= 0x01;
    assert!(decode_fresh(&bad_isize, 2, 128).is_err());
    assert!(decode_stream(&bad_isize, 2, 128, 2, &mut Vec::new()).is_err());

    // 4. Multi-member concatenated stream: empty + "[\n" + large payload, t=1,2,4, cap=1,2,4
    let m0 = wrap_gzip(&miniz_oxide::deflate::compress_to_vec(b"", 6), b"", &GzipOpts::default());
    let m1 = wrap_gzip(&miniz_oxide::deflate::compress_to_vec(b"[\n", 6), b"[\n", &GzipOpts::default());
    let m2_raw = b"{\"k\":\"v\"}\n".repeat(10_000);
    let m2 = wrap_gzip(&miniz_oxide::deflate::compress_to_vec(&m2_raw, 6), &m2_raw, &GzipOpts::default());
    let mut concat = Vec::new();
    concat.extend_from_slice(&m0);
    concat.extend_from_slice(&m1);
    concat.extend_from_slice(&m2);
    let mut want = b"[\n".to_vec();
    want.extend_from_slice(&m2_raw);
    for t in [1usize, 2, 4] {
        let (f, st) = decode_fresh_stats(&concat, t, 2048, RewindSize::R160K).unwrap();
        assert_eq!(st.members, 3);
        assert_eq!(f, want);
        for cap in [1usize, 2, 4] {
            let mut s = Vec::new();
            let ss = decode_stream(&concat, t, 2048, cap, &mut s).unwrap();
            assert_eq!(ss.members, 3);
            assert_eq!(s, want);
        }
    }

    // 5. Multiple planted false positives inside stored block at t=1,2,4 and cap=1,2,4 (160K + 192K)
    let fake_dyn = make_fake_dynamic_header_bytes();
    let mut s0 = vec![0x55u8; 50000];
    s0[12000..12000 + fake_dyn.len()].copy_from_slice(&fake_dyn);
    s0[26000..26000 + fake_dyn.len()].copy_from_slice(&fake_dyn);
    let s1 = vec![0x66u8; 50000];
    let mut bw = BitWriter::new();
    bw.stored_block(false, &s0);
    bw.stored_block(true, &s1);
    let d = bw.finish();
    let mut want_fp = s0.clone();
    want_fp.extend_from_slice(&s1);
    let gz_fp = wrap_gzip(&d, &want_fp, &GzipOpts::default());
    for rewind in [RewindSize::R160K, RewindSize::R192K] {
        for t in [1usize, 2, 4] {
            let (f, fs) = decode_fresh_stats(&gz_fp, t, 10000, rewind).unwrap();
            assert_eq!(f, want_fp);
            assert!(fs.fp_recoveries >= 2, "expected >=2 fp recoveries, got {}", fs.fp_recoveries);
            for cap in [1usize, 2, 4] {
                let mut s = Vec::new();
                let ss = w2_m3a_e2e::decode_stream_with_rewind(&gz_fp, t, 10000, cap, rewind, &mut s).unwrap();
                assert_eq!(s, want_fp);
                assert!(ss.fp_recoveries >= 2, "expected >=2 stream fp recoveries, got {}", ss.fp_recoveries);
            }
        }
    }

    // 6. BOT rejection in decode_fresh / decode_stream (match distance > history across short chunk)
    let mut bw = BitWriter::new();
    bw.fixed_block(true, &[bitwriter::Op::Lit(b'A'), bitwriter::Op::Match(3, 2)]);
    let bad_dist_def = bw.finish();
    let bad_dist_gz = wrap_gzip(&bad_dist_def, b"AAA", &GzipOpts::default());
    assert!(decode_fresh(&bad_dist_gz, 2, 4096).is_err());
    assert!(decode_stream(&bad_dist_gz, 2, 4096, 2, &mut Vec::new()).is_err());

    // 7. Replay Phase-1/2/3 boundary lengths (0, 1, 321, 322, 323, 32767, 32768, 32769, 65536, 70000)
    for sz in [0usize, 1, 321, 322, 323, 32767, 32768, 32769, 65536, 70000] {
        let data: Vec<u8> = (0..sz).map(|i| ((i * 31) ^ (i >> 3)) as u8).collect();
        let def = miniz_oxide::deflate::compress_to_vec(&data, 6);
        let gz = wrap_gzip(&def, &data, &GzipOpts::default());
        assert_eq!(decode_fresh(&gz, 2, 16384).unwrap(), data, "fresh boundary sz={sz}");
        let mut s = Vec::new();
        decode_stream(&gz, 2, 16384, 2, &mut s).unwrap();
        assert_eq!(s, data, "stream boundary sz={sz}");
    }
}
