#![forbid(unsafe_code)]

use std::fs;
use std::io::Write;
use std::time::Instant;
use w2_m3c_m1::adversarial_suite::{self, Outcome};
use w2_m3c_m1::bitwriter::{BitWriter, Op};
use w2_m3c_m1::fast::Decoder;
use w2_m3c_m1::gzip::{find_chunks, pad_input, parse_gzip_header};
use w2_m3c_m1::m1_lin::{self, StreamScratch, WinState};
use w2_m3c_m1::m3c::{
    compute_phi_jump_bucket, compute_phi_jump_bucket_batch, compute_phi_jump_heap,
    compute_phi_jump_rev_l1, CheckpointedTokens, CkTokenDecoder, JumpScratch, JumpStats,
    RevL1Scratch,
};
use w2_m3c_m1::tokens::{
    replay_u8_fast, resolve_phi, RingLinear, TokenDecoder, TokenStream, WINDOW,
};

const T_95_DF10: f64 = 2.228_138_851_964_938_5;

struct PreparedChunk {
    start: u64,
    end: u64,
    out_len: usize,
    prev_win: [u8; WINDOW],
    phi_ref: [u16; WINDOW],
}

fn prepare_spec_chunks(gz_path: &str, chunk_kib: usize) -> (Vec<u8>, Vec<PreparedChunk>) {
    let raw = fs::read(gz_path).expect("read gzip");
    let body = parse_gzip_header(&raw, 0).expect("gzip header");
    let body_end = raw.len() - 8;
    let padded = pad_input(&raw);
    let starts = find_chunks(&padded, body, body_end, chunk_kib * 1024, 1);

    let mut td = TokenDecoder::default();
    let mut ring = RingLinear::default();
    let mut prev_state = WinState::default();
    let mut out = Vec::new();

    for k in 0..starts.len() - 1 {
        let mut phi = [0u16; WINDOW];
        let o = td
            .run_linring(&padded, starts[k], starts[k + 1], &mut ring, &mut phi)
            .expect("prepare run_linring");
        assert!(
            o.finished || o.end_bitpos == starts[k + 1],
            "unexpected finder miss during prepare at chunk {k}"
        );
        let mut next_state = WinState::default();
        prev_state.resolve_into(&phi, &mut next_state);
        if k >= 1 && !prev_state.has_bot {
            out.push(PreparedChunk {
                start: starts[k],
                end: o.end_bitpos,
                out_len: o.out_len,
                prev_win: prev_state.bytes,
                phi_ref: phi,
            });
        }
        prev_state = next_state;
        if o.finished {
            break;
        }
    }
    (padded, out)
}

fn verify_m3c_edges() -> usize {
    let mut cases = 0usize;
    let mut td = TokenDecoder::default();
    let mut ring = RingLinear::default();
    let mut ck_dec = CkTokenDecoder::default();
    let mut ct4 = CheckpointedTokens::default();
    let mut ct8 = CheckpointedTokens::default();
    let mut sc = JumpScratch::default();

    let mut check_stream = |name: &str, deflate: &[u8]| {
        let padded = pad_input(deflate);
        let mut phi_ref = [0u16; WINDOW];
        let o_ref = td
            .run_linring(&padded, 0, u64::MAX, &mut ring, &mut phi_ref)
            .unwrap_or_else(|e| panic!("edge {name} ring err: {e}"));

        for (label, shift, ct) in [("4k", 12u32, &mut ct4), ("8k", 13u32, &mut ct8)] {
            if shift == 12 {
                ck_dec
                    .run_tokens_only_ck::<12>(&padded, 0, u64::MAX, ct)
                    .unwrap_or_else(|e| panic!("edge {name} ctor {label} err: {e}"));
            } else {
                ck_dec
                    .run_tokens_only_ck::<13>(&padded, 0, u64::MAX, ct)
                    .unwrap_or_else(|e| panic!("edge {name} ctor {label} err: {e}"));
            }
            assert_eq!(ct.tok.out_len, o_ref.out_len, "{name} {label} out_len");
            assert_eq!(ct.tok.end_bitpos, o_ref.end_bitpos, "{name} {label} end");
            assert_eq!(ct.tok.finished, o_ref.finished, "{name} {label} finished");

            let mut phi_b = [0u16; WINDOW];
            compute_phi_jump_bucket(ct, &mut sc, &mut phi_b).unwrap();
            if phi_b != phi_ref {
                let d = phi_b.iter().zip(&phi_ref).position(|(a, b)| a != b).unwrap();
                panic!("{name} {label} jump_bucket phi mismatch @{d}: got {} want {} (out_len={})", phi_b[d], phi_ref[d], o_ref.out_len);
            }

            let mut phi_bb = [0u16; WINDOW];
            compute_phi_jump_bucket_batch(ct, &mut sc, &mut phi_bb).unwrap();
            if phi_bb != phi_ref {
                let d = phi_bb.iter().zip(&phi_ref).position(|(a, b)| a != b).unwrap();
                panic!("{name} {label} jump_bucket_batch phi mismatch @{d}: got {} want {} (out_len={})", phi_bb[d], phi_ref[d], o_ref.out_len);
            }

            if o_ref.out_len <= 40000 {
                let mut phi_h = [0u16; WINDOW];
                compute_phi_jump_heap(ct, &mut phi_h).unwrap();
                if phi_h != phi_ref {
                    let d = phi_h.iter().zip(&phi_ref).position(|(a, b)| a != b).unwrap();
                    panic!("{name} {label} jump_heap phi mismatch @{d}: got {} want {} (out_len={})", phi_h[d], phi_ref[d], o_ref.out_len);
                }
            }
            cases += 1;
        }
    };

    // 1. Overlapping copies dist = 1..=12, len = 258 (including across 32 KiB boundary and from markers).
    for dist in 1..=12usize {
        let mut bw = BitWriter::new();
        let mut ops = Vec::new();
        ops.push(Op::Match(258, dist)); // directly overlapping markers from offset 0!
        for _ in 0..16 {
            ops.push(Op::Lit((dist * 7) as u8));
        }
        ops.push(Op::Match(258, dist));
        bw.fixed_block(true, &ops);
        check_stream(&format!("overlap_marker_d{dist}"), &bw.finish());

        // Cross a 32 KiB window boundary with stored + overlapping match.
        let mut bw2 = BitWriter::new();
        bw2.stored_block(false, &vec![0xABu8; WINDOW - 5]);
        bw2.fixed_block(true, &[Op::Match(258, dist), Op::Match(258, dist)]);
        check_stream(&format!("overlap_cross32k_d{dist}"), &bw2.finish());
    }

    // 2. Stored blocks spanning multiple 4 KiB / 8 KiB pages, exact page boundaries.
    for sz in [0usize, 1, 17, 4095, 4096, 4097, 8192, 32767, 32768, 32769, 65535] {
        let mut bw = BitWriter::new();
        let data: Vec<u8> = (0..sz).map(|i| (i * 31 + 7) as u8).collect();
        bw.stored_block(true, &data);
        check_stream(&format!("stored_{sz}"), &bw.finish());
    }

    // 3. Stored -> fixed -> stored -> fixed across > 64 KiB (with markers surviving from offset 0).
    {
        let mut bw = BitWriter::new();
        bw.fixed_block(false, &[Op::Match(200, 3), Op::Lit(b'X')]);
        bw.stored_block(false, &vec![0x5Au8; 10000]);
        bw.fixed_block(false, &[Op::Match(258, 10001)]);
        bw.stored_block(false, &vec![0x33u8; 25000]);
        bw.fixed_block(true, &[Op::Match(258, 32768), Op::Match(100, 7)]);
        check_stream("mixed_multi_page_marker_chain", &bw.finish());
    }

    // 4. Multi-page match chain (> 100 KiB) forcing deep jump_backward across 25 pages.
    {
        let mut bw = BitWriter::new();
        let mut ops = vec![Op::Match(258, 5)];
        let mut pos = 258usize;
        while pos < 120_000 {
            let step = (pos / 4).clamp(16, 4096);
            ops.push(Op::Lit((pos & 0xff) as u8));
            pos += 1;
            let dist = pos.min(32768);
            ops.push(Op::Match(258, dist));
            pos += 258;
            let _ = step;
        }
        bw.fixed_block(true, &ops);
        check_stream("deep_jump_chain_120k", &bw.finish());
    }

    // 5. Invalid distance (> WINDOW) cleanly rejected.
    {
        let mut bw = BitWriter::new();
        bw.put_bits(1, 1);
        bw.put_bits(1, 2); // fixed
        // literal 'A' then invalid dist code 30
        bw.put_bits(0b1000000, 7); // 256? wait use fixed_block helper with bad dist = 32769 impossible in valid code
        // Directly construct distance code 30 via BitWriter.
        let mut bw = BitWriter::new();
        bw.put_bits(1, 1);
        bw.put_bits(1, 2);
        // sym 257 (len 3) in fixed Huffman = 7-bit 0000001 reversed -> 0b1000000
        bw.put_bits(0b1000000, 7);
        // dist code 30 (5 bits reversed = 0b01111)
        bw.put_bits(0b01111, 5);
        let d = pad_input(&bw.finish());
        let mut ct = CheckpointedTokens::default();
        assert!(ck_dec.run_tokens_only_ck::<12>(&d, 0, u64::MAX, &mut ct).is_err());
        cases += 1;
    }

    cases
}

fn verify_m3c_corpora() {
    let edge_n = verify_m3c_edges();
    println!("M3C_EDGES PASS cases={edge_n}");

    let specs = [
        ("wd-256", "/home/antigravity/upigz-corpora/wd-256.json.gz", 1024usize),
        ("wd-64", "/home/antigravity/upigz-corpora/wd-64.json.gz", 1024),
        ("source", "/home/antigravity/upigz-corpora/source.tar.gz", 128),
        ("binary", "/home/antigravity/upigz-corpora/binary.tar.gz", 256),
    ];

    let mut ck_dec = CkTokenDecoder::default();
    let mut ct4 = CheckpointedTokens::default();
    let mut ct8 = CheckpointedTokens::default();
    let mut sc = JumpScratch::default();
    let mut rsc = RevL1Scratch::default();

    for (name, path, ckib) in specs {
        let (padded, chunks) = prepare_spec_chunks(path, ckib);
        let mut tot_out = 0usize;
        let mut tot_tok = 0usize;
        let mut tot_ck4 = 0usize;
        let mut tot_ck8 = 0usize;
        let mut sum_b4 = JumpStats::default();
        let mut sum_bb4 = JumpStats::default();
        let mut sum_rev4 = JumpStats::default();
        let mut sum_rev8 = JumpStats::default();

        for (i, c) in chunks.iter().enumerate() {
            ck_dec
                .run_tokens_only_ck::<12>(&padded, c.start, c.end, &mut ct4)
                .unwrap();
            ck_dec
                .run_tokens_only_ck::<13>(&padded, c.start, c.end, &mut ct8)
                .unwrap();
            assert_eq!(ct4.tok.out_len, c.out_len, "{name} chunk {i} len");

            let mut phi_b4 = [0u16; WINDOW];
            let sb4 = compute_phi_jump_bucket(&ct4, &mut sc, &mut phi_b4).unwrap();
            assert_eq!(phi_b4, c.phi_ref, "{name} chunk {i} bucket4k phi");

            let mut phi_bb4 = [0u16; WINDOW];
            let sbb4 = compute_phi_jump_bucket_batch(&ct4, &mut sc, &mut phi_bb4).unwrap();
            assert_eq!(phi_bb4, c.phi_ref, "{name} chunk {i} batch4k phi");

            let mut phi_rev4 = [0u16; WINDOW];
            let srev4 = compute_phi_jump_rev_l1(&ct4, &mut rsc, &mut phi_rev4).unwrap();
            if phi_rev4 != c.phi_ref {
                let d = phi_rev4.iter().zip(&c.phi_ref).position(|(a, b)| a != b).unwrap();
                panic!(
                    "{name} chunk {i} rev_l1 4k phi mismatch @{d}: got {} want {}",
                    phi_rev4[d], c.phi_ref[d]
                );
            }

            let mut phi_rev8 = [0u16; WINDOW];
            let srev8 = compute_phi_jump_rev_l1(&ct8, &mut rsc, &mut phi_rev8).unwrap();
            if phi_rev8 != c.phi_ref {
                let d = phi_rev8.iter().zip(&c.phi_ref).position(|(a, b)| a != b).unwrap();
                panic!(
                    "{name} chunk {i} rev_l1 8k phi mismatch @{d}: got {} want {}",
                    phi_rev8[d], c.phi_ref[d]
                );
            }

            if i == 0 || name == "source" {
                let mut phi_h = [0u16; WINDOW];
                let _sh = compute_phi_jump_heap(&ct4, &mut phi_h).unwrap();
                assert_eq!(phi_h, c.phi_ref, "{name} chunk {i} heap4k phi");
            }

            tot_out += c.out_len;
            tot_tok += ct4.tok.tok_bytes();
            tot_ck4 += ct4.ck_bytes();
            tot_ck8 += ct8.ck_bytes();

            sum_b4.pages_total += sb4.pages_total;
            sum_b4.pages_visited += sb4.pages_visited;
            sum_b4.cmds_total += sb4.cmds_total;
            sum_b4.cmds_scanned += sb4.cmds_scanned;

            sum_bb4.pages_total += sbb4.pages_total;
            sum_bb4.pages_visited += sbb4.pages_visited;
            sum_bb4.cmds_total += sbb4.cmds_total;
            sum_bb4.cmds_scanned += sbb4.cmds_scanned;

            sum_rev4.pages_total += srev4.pages_total;
            sum_rev4.pages_visited += srev4.pages_visited;
            sum_rev4.cmds_total += srev4.cmds_total;
            sum_rev4.cmds_scanned += srev4.cmds_scanned;
            sum_rev4.reqs_pushed += srev4.reqs_pushed;
            sum_rev4.reqs_deduped += srev4.reqs_deduped;

            sum_rev8.pages_total += srev8.pages_total;
            sum_rev8.pages_visited += srev8.pages_visited;
            sum_rev8.cmds_total += srev8.cmds_total;
            sum_rev8.cmds_scanned += srev8.cmds_scanned;
        }

        println!(
            "M3C_CORPUS name={name} chunk_kib={ckib} chunks={} out_b={tot_out} tok_b_per_b={:.4} ck4_b_per_b={:.5} ck8_b_per_b={:.5} b4_pages={}/{}({:.1}%) b4_cmds={}/{}({:.1}%) bb4_pages={}/{}({:.1}%) bb4_cmds={}/{}({:.1}%) rev4_pages={}/{}({:.1}%) rev4_cmds={}/{}({:.1}%) rev4_pushed={} rev4_dedup={} rev8_pages={}/{}({:.1}%) rev8_cmds={}/{}({:.1}%)",
            chunks.len(),
            tot_tok as f64 / tot_out as f64,
            tot_ck4 as f64 / tot_out as f64,
            tot_ck8 as f64 / tot_out as f64,
            sum_b4.pages_visited, sum_b4.pages_total, 100.0 * sum_b4.pages_visited as f64 / sum_b4.pages_total.max(1) as f64,
            sum_b4.cmds_scanned, sum_b4.cmds_total, 100.0 * sum_b4.cmds_scanned as f64 / sum_b4.cmds_total.max(1) as f64,
            sum_bb4.pages_visited, sum_bb4.pages_total, 100.0 * sum_bb4.pages_visited as f64 / sum_bb4.pages_total.max(1) as f64,
            sum_bb4.cmds_scanned, sum_bb4.cmds_total, 100.0 * sum_bb4.cmds_scanned as f64 / sum_bb4.cmds_total.max(1) as f64,
            sum_rev4.pages_visited, sum_rev4.pages_total, 100.0 * sum_rev4.pages_visited as f64 / sum_rev4.pages_total.max(1) as f64,
            sum_rev4.cmds_scanned, sum_rev4.cmds_total, 100.0 * sum_rev4.cmds_scanned as f64 / sum_rev4.cmds_total.max(1) as f64,
            sum_rev4.reqs_pushed, sum_rev4.reqs_deduped,
            sum_rev8.pages_visited, sum_rev8.pages_total, 100.0 * sum_rev8.pages_visited as f64 / sum_rev8.pages_total.max(1) as f64,
            sum_rev8.cmds_scanned, sum_rev8.cmds_total, 100.0 * sum_rev8.cmds_scanned as f64 / sum_rev8.cmds_total.max(1) as f64,
        );
    }
}

fn sha256_hex_via_cmd(bytes: &[u8]) -> String {
    // Simple pure-Rust SHA-256? Shell out to sha256sum via stdin avoids extra crates and deps.
    use std::process::{Command, Stdio};
    let mut child = Command::new("sha256sum")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn sha256sum");
    {
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(bytes).unwrap();
    }
    let out = child.wait_with_output().unwrap();
    String::from_utf8(out.stdout)
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .to_string()
}

fn verify_adv_and_corpora() {
    let results = adversarial_suite::run_all();
    let (mut pass, mut fail, mut panic, mut gap) = (0usize, 0usize, 0usize, 0usize);
    for r in &results {
        match r.outcome {
            Outcome::Pass => pass += 1,
            Outcome::Fail => {
                fail += 1;
                println!("FAIL {} ({}): {}", r.id, r.target, r.detail);
            }
            Outcome::Panic => {
                panic += 1;
                println!("PANIC {} ({}): {}", r.id, r.target, r.detail);
            }
            Outcome::KnownGap => {
                gap += 1;
                println!("KNOWN_GAP {} ({}): {}", r.id, r.target, r.detail);
            }
        }
    }
    println!(
        "ADV_SUMMARY total={} pass={} fail={} panic={} known_gap={}",
        results.len(),
        pass,
        fail,
        panic,
        gap
    );
    assert_eq!(
        (fail, panic, gap),
        (0, 0, 0),
        "adversarial suite did not pass 100%"
    );

    // Extra malformed/truncated/FHCRC end-to-end checks on m1_lin::decode_fresh & decode_stream.
    let valid_gz = fs::read("/home/antigravity/upigz-corpora/source.tar.gz").unwrap();
    for cut in [0usize, 1, 2, 5, 9, 10, 50, valid_gz.len() / 2, valid_gz.len() - 1] {
        assert!(m1_lin::decode_fresh(&valid_gz[..cut], 2, 65536).is_err());
        let mut sink = Vec::new();
        assert!(m1_lin::decode_stream(&valid_gz[..cut], 2, 65536, &mut sink).is_err());
    }
    // Corrupt trailer CRC / ISIZE.
    let mut bad_crc = valid_gz.clone();
    let n = bad_crc.len();
    bad_crc[n - 8] ^= 1;
    assert!(m1_lin::decode_fresh(&bad_crc, 2, 65536).is_err());
    let mut bad_isize = valid_gz.clone();
    bad_isize[n - 4] ^= 1;
    assert!(m1_lin::decode_fresh(&bad_isize, 2, 65536).is_err());

    // Exact SHA-256 verification across all 4 corpora at 1, 2, 4 threads for both fresh & stream.
    let corpora = [
        (
            "wd-256",
            "/home/antigravity/upigz-corpora/wd-256.json.gz",
            "5de4eebf486518c14592d6b3df4f289b26840e8b9fc2fbbc3d9e792b9efea868",
            268_385_295usize,
            1024 * 1024usize,
        ),
        (
            "wd-64",
            "/home/antigravity/upigz-corpora/wd-64.json.gz",
            "f01838cbc75502c032a68d12c433b813bb9572a06b3508ba12bf10026e014ed3",
            67_098_931usize,
            1024 * 1024usize,
        ),
        (
            "source",
            "/home/antigravity/upigz-corpora/source.tar.gz",
            "273ac5eac0e890d60e5ad74cfe6c2ddf3dbeff8cd9efe31619e1e96745b9a13d",
            1_423_360usize,
            128 * 1024usize,
        ),
        (
            "binary",
            "/home/antigravity/upigz-corpora/binary.tar.gz",
            "bc871f1b1a706afef7932f4e97ef520631e9f2577ee3b9d0d096c3ecb76ab9e6",
            17_428_480usize,
            256 * 1024usize,
        ),
    ];

    for (name, path, want_sha, want_len, chunk_bytes) in corpora {
        let gz = fs::read(path).unwrap();
        for threads in [1usize, 2, 4] {
            let (out_f, st_f) = m1_lin::decode_fresh(&gz, threads, chunk_bytes)
                .unwrap_or_else(|e| panic!("{name} fresh t={threads}: {e}"));
            assert_eq!(out_f.len(), want_len, "{name} fresh len");
            let sha_f = sha256_hex_via_cmd(&out_f);
            assert_eq!(sha_f, want_sha, "{name} fresh t={threads} sha256");

            let mut out_s = Vec::with_capacity(want_len);
            let st_s = m1_lin::decode_stream(&gz, threads, chunk_bytes, &mut out_s)
                .unwrap_or_else(|e| panic!("{name} stream t={threads}: {e}"));
            assert_eq!(out_s.len(), want_len, "{name} stream len");
            let sha_s = sha256_hex_via_cmd(&out_s);
            assert_eq!(sha_s, want_sha, "{name} stream t={threads} sha256");
            println!(
                "CORPUS_SHA PASS name={name} t={threads} chunks={} merges={} bytes={want_len} sha256={sha_f}",
                st_f.chunks_total, st_f.finder_merges
            );
            assert_eq!(st_f.total_out_bytes, st_s.total_out_bytes);
        }
    }
}

fn xorshift64(state: &mut u64) -> u64 {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *state = x;
    x
}

fn geom_ci95(ratios: &[f64]) -> (f64, f64, f64) {
    let n = ratios.len() as f64;
    let logs: Vec<f64> = ratios.iter().map(|r| r.ln()).collect();
    let mean = logs.iter().sum::<f64>() / n;
    let var = logs.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1.0);
    let se = (var / n).sqrt();
    let half = T_95_DF10 * se;
    (mean.exp(), (mean - half).exp(), (mean + half).exp())
}

fn bench_m3c(gz_path: &str, chunk_kib: usize, csv_out: &str) {
    let (padded, chunks) = prepare_spec_chunks(gz_path, chunk_kib);
    let tot_out: usize = chunks.iter().map(|c| c.out_len).sum();
    let max_out: usize = chunks.iter().map(|c| c.out_len).max().unwrap_or(0);
    println!(
        "BENCH_M3C corpus={gz_path} chunk_kib={chunk_kib} chunks={} tot_out={tot_out} max_out={max_out}",
        chunks.len()
    );

    // Pre-faulted recycled scratch buffers (compute A/B, zero page-fault jitter).
    let mut fd = Decoder::default();
    let mut td = TokenDecoder::default();
    let mut ck_dec = CkTokenDecoder::default();
    let mut ring = RingLinear::default();
    let mut tok = TokenStream::default();
    let mut ct4 = CheckpointedTokens::default();
    let mut ct8 = CheckpointedTokens::default();
    let mut sc = JumpScratch::default();
    let mut rsc = RevL1Scratch::default();
    let mut out_u8 = vec![0u8; WINDOW + max_out + 64];
    let mut phi = [0u16; WINDOW];
    let mut next_win = [0u8; WINDOW];
    let mut win_state = WinState::default();
    let mut p2_dec = m1_lin::Pass2Decoder::default();

    // Warm caches / populate ct4 and ct8 once so standalone phi arms have valid inputs.
    let mut pre_ct4: Vec<CheckpointedTokens> = Vec::with_capacity(chunks.len());
    let mut pre_ct8: Vec<CheckpointedTokens> = Vec::with_capacity(chunks.len());
    for c in &chunks {
        let mut a = CheckpointedTokens::default();
        ck_dec.run_tokens_only_ck::<12>(&padded, c.start, c.end, &mut a).unwrap();
        pre_ct4.push(a);
        let mut b = CheckpointedTokens::default();
        ck_dec.run_tokens_only_ck::<13>(&padded, c.start, c.end, &mut b).unwrap();
        pre_ct8.push(b);
    }

    let arms = [
        "u8_direct",
        "m1_linring_192k",
        "m3a_lin_ctor_192k",
        "m3b_ctor",
        "m3b_ctor_ck4k",
        "m3b_ctor_ck8k",
        "m3c_phi_bucket_4k",
        "m3c_phi_batch_4k",
        "m3c_phi_rev4k",
        "m3c_phi_rev8k",
        "m3c_ctor_plus_batch_4k",
        "m3c_ctor_plus_rev4k",
        "m3c_ctor_plus_rev8k",
        "m3a_lin_fast_total",
        "m3c_rev4k_total",
        "m3c_rev8k_total",
    ];
    let n_arms = arms.len();
    let rounds = 12usize; // round 0 warmup dropped
    let mut times_ms = vec![vec![0.0f64; rounds]; n_arms];
    let mut rng = 0x5EED_CAFE_1234_5678u64;
    let mut csv = String::from("round,arm,ms,gb_s\n");

    for r in 0..rounds {
        let mut order: Vec<usize> = (0..n_arms).collect();
        for i in (1..n_arms).rev() {
            let j = (xorshift64(&mut rng) as usize) % (i + 1);
            order.swap(i, j);
        }
        for ai in order {
            let t0 = Instant::now();
            match arms[ai] {
                "u8_direct" => {
                    for c in &chunks {
                        win_state.bytes = c.prev_win;
                        win_state.has_bot = false;
                        let (w, _, _) = p2_dec
                            .decode_known_window_stripe(
                                &padded,
                                c.start,
                                c.end,
                                &win_state,
                                &mut out_u8[..c.out_len],
                                false,
                            )
                            .unwrap();
                        std::hint::black_box(w);
                    }
                }
                "m1_linring_192k" => {
                    for c in &chunks {
                        let o = td
                            .run_linring(&padded, c.start, c.end, &mut ring, &mut phi)
                            .unwrap();
                        resolve_phi(&phi, &c.prev_win, &mut next_win);
                        win_state.bytes = next_win;
                        win_state.has_bot = false;
                        let (w, _, _) = p2_dec
                            .decode_known_window_stripe(
                                &padded,
                                c.start,
                                c.end,
                                &win_state,
                                &mut out_u8[..o.out_len],
                                false,
                            )
                            .unwrap();
                        std::hint::black_box(w);
                    }
                }
                "m3a_lin_ctor_192k" => {
                    for c in &chunks {
                        td.run_tokens_fused_lin(
                            &padded, c.start, c.end, &mut tok, &mut ring, &mut phi,
                        )
                        .unwrap();
                        std::hint::black_box((tok.cmds.len(), phi[0]));
                    }
                }
                "m3b_ctor" => {
                    for c in &chunks {
                        td.run_tokens_only(&padded, c.start, c.end, &mut tok).unwrap();
                        std::hint::black_box(tok.cmds.len());
                    }
                }
                "m3b_ctor_ck4k" => {
                    for c in &chunks {
                        ck_dec
                            .run_tokens_only_ck::<12>(&padded, c.start, c.end, &mut ct4)
                            .unwrap();
                        std::hint::black_box((ct4.tok.cmds.len(), ct4.ck.len()));
                    }
                }
                "m3b_ctor_ck8k" => {
                    for c in &chunks {
                        ck_dec
                            .run_tokens_only_ck::<13>(&padded, c.start, c.end, &mut ct8)
                            .unwrap();
                        std::hint::black_box((ct8.tok.cmds.len(), ct8.ck.len()));
                    }
                }
                "m3c_phi_bucket_4k" => {
                    for ct in &pre_ct4 {
                        compute_phi_jump_bucket(ct, &mut sc, &mut phi).unwrap();
                        std::hint::black_box(phi[0]);
                    }
                }
                "m3c_phi_batch_4k" => {
                    for ct in &pre_ct4 {
                        compute_phi_jump_bucket_batch(ct, &mut sc, &mut phi).unwrap();
                        std::hint::black_box(phi[0]);
                    }
                }
                "m3c_phi_rev4k" => {
                    for ct in &pre_ct4 {
                        compute_phi_jump_rev_l1(ct, &mut rsc, &mut phi).unwrap();
                        std::hint::black_box(phi[0]);
                    }
                }
                "m3c_phi_rev8k" => {
                    for ct in &pre_ct8 {
                        compute_phi_jump_rev_l1(ct, &mut rsc, &mut phi).unwrap();
                        std::hint::black_box(phi[0]);
                    }
                }
                "m3c_ctor_plus_batch_4k" => {
                    for c in &chunks {
                        ck_dec
                            .run_tokens_only_ck::<12>(&padded, c.start, c.end, &mut ct4)
                            .unwrap();
                        compute_phi_jump_bucket_batch(&ct4, &mut sc, &mut phi).unwrap();
                        std::hint::black_box(phi[0]);
                    }
                }
                "m3c_ctor_plus_rev4k" => {
                    for c in &chunks {
                        ck_dec
                            .run_tokens_only_ck::<12>(&padded, c.start, c.end, &mut ct4)
                            .unwrap();
                        compute_phi_jump_rev_l1(&ct4, &mut rsc, &mut phi).unwrap();
                        std::hint::black_box(phi[0]);
                    }
                }
                "m3c_ctor_plus_rev8k" => {
                    for c in &chunks {
                        ck_dec
                            .run_tokens_only_ck::<13>(&padded, c.start, c.end, &mut ct8)
                            .unwrap();
                        compute_phi_jump_rev_l1(&ct8, &mut rsc, &mut phi).unwrap();
                        std::hint::black_box(phi[0]);
                    }
                }
                "m3a_lin_fast_total" => {
                    for c in &chunks {
                        td.run_tokens_fused_lin(
                            &padded, c.start, c.end, &mut tok, &mut ring, &mut phi,
                        )
                        .unwrap();
                        resolve_phi(&phi, &c.prev_win, &mut next_win);
                        replay_u8_fast(&tok, &c.prev_win, &mut out_u8[..WINDOW + tok.out_len])
                            .unwrap();
                        std::hint::black_box(out_u8[WINDOW]);
                    }
                }
                "m3c_rev4k_total" => {
                    for c in &chunks {
                        ck_dec
                            .run_tokens_only_ck::<12>(&padded, c.start, c.end, &mut ct4)
                            .unwrap();
                        compute_phi_jump_rev_l1(&ct4, &mut rsc, &mut phi).unwrap();
                        resolve_phi(&phi, &c.prev_win, &mut next_win);
                        replay_u8_fast(&ct4.tok, &c.prev_win, &mut out_u8[..WINDOW + ct4.tok.out_len])
                            .unwrap();
                        std::hint::black_box(out_u8[WINDOW]);
                    }
                }
                "m3c_rev8k_total" => {
                    for c in &chunks {
                        ck_dec
                            .run_tokens_only_ck::<13>(&padded, c.start, c.end, &mut ct8)
                            .unwrap();
                        compute_phi_jump_rev_l1(&ct8, &mut rsc, &mut phi).unwrap();
                        resolve_phi(&phi, &c.prev_win, &mut next_win);
                        replay_u8_fast(&ct8.tok, &c.prev_win, &mut out_u8[..WINDOW + ct8.tok.out_len])
                            .unwrap();
                        std::hint::black_box(out_u8[WINDOW]);
                    }
                }
                _ => unreachable!(),
            }
            let ms = t0.elapsed().as_secs_f64() * 1000.0;
            let gb_s = (tot_out as f64 / 1e9) / (ms / 1000.0);
            times_ms[ai][r] = ms;
            csv.push_str(&format!("{r},{},{ms:.4},{gb_s:.4}\n", arms[ai]));
        }
    }
    let _ = &mut fd;
    fs::write(csv_out, &csv).expect("write csv");

    println!("\nArm                          med_ms     GB/s");
    for (ai, name) in arms.iter().enumerate() {
        let mut s: Vec<f64> = times_ms[ai][1..].to_vec();
        s.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let med = s[s.len() / 2];
        let gbs = (tot_out as f64 / 1e9) / (med / 1000.0);
        println!("{name:<28} {med:>7.3}  {gbs:>7.3}");
    }

    let idx = |name: &str| arms.iter().position(|&a| a == name).unwrap();
    let pairs = [
        ("m3b_ctor_ck4k", "m3b_ctor"),
        ("m3b_ctor_ck8k", "m3b_ctor"),
        ("m3c_ctor_plus_batch_4k", "m3a_lin_ctor_192k"),
        ("m3c_ctor_plus_rev4k", "m3a_lin_ctor_192k"),
        ("m3c_ctor_plus_rev8k", "m3a_lin_ctor_192k"),
        ("m3c_rev4k_total", "m3a_lin_fast_total"),
        ("m3c_rev8k_total", "m3a_lin_fast_total"),
        ("m3c_rev4k_total", "m1_linring_192k"),
        ("m3a_lin_fast_total", "m1_linring_192k"),
    ];
    println!("\nPaired ratios (rounds 1..=11, 95% t-CI, df=10):");
    for (num, den) in pairs {
        let ni = idx(num);
        let di = idx(den);
        let ratios: Vec<f64> = (1..rounds).map(|r| times_ms[ni][r] / times_ms[di][r]).collect();
        let (gm, lo, hi) = geom_ci95(&ratios);
        println!("  {num} / {den} = {gm:.4} [{lo:.4}, {hi:.4}]");
    }
}

fn cg_m3c(gz_path: &str, chunk_kib: usize, arm: &str) {
    let (padded, chunks) = prepare_spec_chunks(gz_path, chunk_kib);
    let max_out: usize = chunks.iter().map(|c| c.out_len).max().unwrap_or(0);
    let mut td = TokenDecoder::default();
    let mut ck_dec = CkTokenDecoder::default();
    let mut ring = RingLinear::default();
    let mut tok = TokenStream::default();
    let mut ct4 = CheckpointedTokens::default();
    let mut sc = JumpScratch::default();
    let mut rsc = RevL1Scratch::default();
    let mut out_u8 = vec![0u8; WINDOW + max_out + 64];
    let mut phi = [0u16; WINDOW];
    let mut win_state = WinState::default();
    let mut p2_dec = m1_lin::Pass2Decoder::default();

    match arm {
        "m3a_lin_ctor_192k" => {
            for c in &chunks {
                td.run_tokens_fused_lin(&padded, c.start, c.end, &mut tok, &mut ring, &mut phi)
                    .unwrap();
                std::hint::black_box((tok.cmds.len(), phi[0]));
            }
        }
        "m3b_ctor_ck4k" => {
            for c in &chunks {
                ck_dec
                    .run_tokens_only_ck::<12>(&padded, c.start, c.end, &mut ct4)
                    .unwrap();
                std::hint::black_box((ct4.tok.cmds.len(), ct4.ck.len()));
            }
        }
        "m3c_ctor_plus_batch_4k" => {
            for c in &chunks {
                ck_dec
                    .run_tokens_only_ck::<12>(&padded, c.start, c.end, &mut ct4)
                    .unwrap();
                compute_phi_jump_bucket_batch(&ct4, &mut sc, &mut phi).unwrap();
                std::hint::black_box(phi[0]);
            }
        }
        "m3c_ctor_plus_rev4k" => {
            for c in &chunks {
                ck_dec
                    .run_tokens_only_ck::<12>(&padded, c.start, c.end, &mut ct4)
                    .unwrap();
                compute_phi_jump_rev_l1(&ct4, &mut rsc, &mut phi).unwrap();
                std::hint::black_box(phi[0]);
            }
        }
        "m1_linring_192k" => {
            for c in &chunks {
                let o = td
                    .run_linring(&padded, c.start, c.end, &mut ring, &mut phi)
                    .unwrap();
                let mut nw = [0u8; WINDOW];
                resolve_phi(&phi, &c.prev_win, &mut nw);
                win_state.bytes = nw;
                win_state.has_bot = false;
                let (w, _, _) = p2_dec
                    .decode_known_window_stripe(
                        &padded,
                        c.start,
                        c.end,
                        &win_state,
                        &mut out_u8[..o.out_len],
                        false,
                    )
                    .unwrap();
                std::hint::black_box(w);
            }
        }
        "m3a_lin_fast_total" => {
            for c in &chunks {
                td.run_tokens_fused_lin(&padded, c.start, c.end, &mut tok, &mut ring, &mut phi)
                    .unwrap();
                replay_u8_fast(&tok, &c.prev_win, &mut out_u8[..WINDOW + tok.out_len]).unwrap();
                std::hint::black_box(out_u8[WINDOW]);
            }
        }
        "m3c_rev4k_total" => {
            for c in &chunks {
                ck_dec
                    .run_tokens_only_ck::<12>(&padded, c.start, c.end, &mut ct4)
                    .unwrap();
                compute_phi_jump_rev_l1(&ct4, &mut rsc, &mut phi).unwrap();
                replay_u8_fast(&ct4.tok, &c.prev_win, &mut out_u8[..WINDOW + ct4.tok.out_len])
                    .unwrap();
                std::hint::black_box(out_u8[WINDOW]);
            }
        }
        other => panic!("unknown cg arm: {other}"),
    }
}

fn bench_e2e(gz_path: &str, chunk_kib: usize, csv_out: &str) {
    let gz = fs::read(gz_path).expect("read gz");
    let chunk_bytes = chunk_kib * 1024;
    let mut csv = String::from("round,mode,threads,ms,gb_s\n");
    let rounds = 12usize;

    let modes = ["m1_lin_fresh", "m1_lin_stream"];
    let thread_counts = [1usize, 2, 4];

    let mut scratch = StreamScratch::default();
    let (sample, _) = m1_lin::decode_fresh(&gz, 2, chunk_bytes).unwrap();
    let out_bytes = sample.len();
    drop(sample);

    // Pre-warm stream scratch once.
    m1_lin::decode_stream_with_scratch(&gz, 4, chunk_bytes, &mut std::io::sink(), &mut scratch)
        .unwrap();

    let mut rng = 0xCAFE_BABE_DEAD_BEEFu64;
    let mut configs: Vec<(&str, usize)> = Vec::new();
    for m in modes {
        for t in thread_counts {
            configs.push((m, t));
        }
    }
    let mut times = vec![vec![0.0f64; rounds]; configs.len()];

    for r in 0..rounds {
        let mut order: Vec<usize> = (0..configs.len()).collect();
        for i in (1..order.len()).rev() {
            let j = (xorshift64(&mut rng) as usize) % (i + 1);
            order.swap(i, j);
        }
        for ci in order {
            let (mode, t) = configs[ci];
            let t0 = Instant::now();
            match mode {
                "m1_lin_fresh" => {
                    let (out, _) = m1_lin::decode_fresh(&gz, t, chunk_bytes).unwrap();
                    let ms = t0.elapsed().as_secs_f64() * 1000.0;
                    std::hint::black_box(out.len());
                    drop(out); // drop outside timer (call-only fresh timing)
                    times[ci][r] = ms;
                    let gbs = (out_bytes as f64 / 1e9) / (ms / 1000.0);
                    csv.push_str(&format!("{r},{mode},{t},{ms:.4},{gbs:.4}\n"));
                }
                "m1_lin_stream" => {
                    m1_lin::decode_stream_with_scratch(
                        &gz,
                        t,
                        chunk_bytes,
                        &mut std::io::sink(),
                        &mut scratch,
                    )
                    .unwrap();
                    let ms = t0.elapsed().as_secs_f64() * 1000.0;
                    times[ci][r] = ms;
                    let gbs = (out_bytes as f64 / 1e9) / (ms / 1000.0);
                    csv.push_str(&format!("{r},{mode},{t},{ms:.4},{gbs:.4}\n"));
                }
                _ => unreachable!(),
            }
        }
    }
    fs::write(csv_out, &csv).expect("write csv");
    println!(
        "\nE2E corpus={gz_path} chunk_kib={chunk_kib} out_bytes={out_bytes} (11 rounds after warmup):"
    );
    println!("Mode             T    med_ms     GB/s");
    for (ci, (mode, t)) in configs.iter().enumerate() {
        let mut s: Vec<f64> = times[ci][1..].to_vec();
        s.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let med = s[s.len() / 2];
        let gbs = (out_bytes as f64 / 1e9) / (med / 1000.0);
        println!("{mode:<16} {t}   {med:>7.3}  {gbs:>7.3}");
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(|s| s.as_str()).unwrap_or("") {
        "verify-m3c" => verify_m3c_corpora(),
        "verify-adv" => verify_adv_and_corpora(),
        "bench-m3c" => {
            let path = &args[2];
            let ckib: usize = args[3].parse().unwrap();
            let csv = &args[4];
            bench_m3c(path, ckib, csv);
        }
        "cg-m3c" => {
            let path = &args[2];
            let ckib: usize = args[3].parse().unwrap();
            let arm = &args[4];
            cg_m3c(path, ckib, arm);
        }
        "bench-e2e" => {
            let path = &args[2];
            let ckib: usize = args[3].parse().unwrap();
            let csv = &args[4];
            bench_e2e(path, ckib, csv);
        }
        other => {
            eprintln!("usage: w2_m3c_m1 <verify-m3c | verify-adv | bench-m3c <gz> <ckib> <csv> | cg-m3c <gz> <ckib> <arm> | bench-e2e <gz> <ckib> <csv>>");
            eprintln!("got: {other}");
            std::process::exit(2);
        }
    }
}
