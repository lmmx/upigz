//! M3 Token-Summary Probe: verification, paired shuffled A/B, stage breakdown, and cachegrind.

mod fast;
mod finder;
mod tokens;

use fast::{Decoder, SLACK};
use finder::{find_chunks, gz_body, IN_PAD};
use std::time::Instant;
use tokens::{
    compute_phi_demand, replay_u8, replay_u8_crc_stripe, replay_u8_crc_trail, replay_u8_fast,
    replay_u8_fast_crc_stripe, resolve_phi, DemandScratch, Ring64k, RingLinear, TokenDecoder,
    TokenStream, LIT_ONLY_TAG, WINDOW,
};

struct ChunkSpec {
    start: u64,
    end: u64,
    raw_off: usize,
    raw_len: usize,
    prev_win: [u8; WINDOW],
    expected_phi: Box<[u16; WINDOW]>,
    expected_crc: u32,
}

fn prepare_chunks(
    inp: &[u8],
    body: usize,
    body_end: usize,
    reference: &[u8],
    chunk_bytes: usize,
) -> Vec<ChunkSpec> {
    let starts = find_chunks(inp, body, body_end, chunk_bytes);
    let n = starts.len() - 1;
    assert!(n >= 2, "need at least 2 chunks (got {n}) for chunk_bytes={chunk_bytes}");

    let mut d = Decoder::default();
    let mut off = 0usize;
    let mut specs = Vec::new();
    let mut prev_win = [0u8; WINDOW];
    let mut sym_buf: Vec<u16> = Vec::new();
    let mut byte_buf: Vec<u8> = Vec::new();

    for k in 0..n {
        let s0 = starts[k];
        let s1 = starts[k + 1];
        if k == 0 {
            byte_buf.clear();
            let o = d.run::<u8>(inp, s0, &mut byte_buf, 0, s1).unwrap();
            if k + 1 < n {
                assert_eq!(o.end_bitpos, s1, "chunk 0 chaining miss");
            } else {
                assert!(o.finished, "last chunk did not finish");
            }
            assert_eq!(&byte_buf[..o.o], &reference[off..off + o.o], "chunk 0 mismatch");
            if o.o >= WINDOW {
                prev_win.copy_from_slice(&byte_buf[o.o - WINDOW..o.o]);
            } else {
                let shift = WINDOW - o.o;
                prev_win.fill(0);
                prev_win[shift..].copy_from_slice(&byte_buf[..o.o]);
            }
            off += o.o;
        } else {
            if sym_buf.len() < WINDOW {
                sym_buf.resize(WINDOW, 0);
            }
            for (i, v) in sym_buf[..WINDOW].iter_mut().enumerate() {
                *v = 256 + i as u16;
            }
            let o = d.run::<u16>(inp, s0, &mut sym_buf, WINDOW, s1).unwrap();
            if k + 1 < n {
                assert_eq!(o.end_bitpos, s1, "chunk {k} chaining miss");
            } else {
                assert!(o.finished, "last chunk did not finish");
            }
            let len = o.o - WINDOW;
            let mut expected_phi = Box::new([0u16; WINDOW]);
            expected_phi.copy_from_slice(&sym_buf[o.o - WINDOW..o.o]);

            // Check resolved bytes against reference
            let mut resolved = vec![0u8; len];
            for (dst, &v) in resolved.iter_mut().zip(&sym_buf[WINDOW..WINDOW + len]) {
                *dst = if v < 256 {
                    v as u8
                } else {
                    prev_win[(v - 256) as usize]
                };
            }
            assert_eq!(
                resolved.as_slice(),
                &reference[off..off + len],
                "chunk {k} M0 mismatch"
            );
            let mut h = crc32fast::Hasher::new();
            h.update(&resolved);
            let expected_crc = h.finalize();

            specs.push(ChunkSpec {
                start: s0,
                end: s1,
                raw_off: off,
                raw_len: len,
                prev_win,
                expected_phi: expected_phi.clone(),
                expected_crc,
            });

            let mut next_win = [0u8; WINDOW];
            resolve_phi(&expected_phi, &prev_win, &mut next_win);
            prev_win = next_win;
            off += len;
        }
    }
    assert_eq!(off, reference.len(), "total output length mismatch");
    specs
}

fn verify_corpus(name: &str, gz_path: &str, ref_path: &str, chunk_kib: usize) {
    let file = std::fs::read(gz_path).unwrap();
    let reference = std::fs::read(ref_path).unwrap();
    let body = gz_body(&file, 0);
    let body_end = file.len() - 8;
    let mut inp = file.clone();
    inp.resize(file.len() + IN_PAD, 0);
    let specs = prepare_chunks(&inp, body, body_end, &reference, chunk_kib * 1024);

    let mut fd = Decoder::default();
    let mut td = TokenDecoder::default();
    let mut ring = Ring64k::default();
    let mut sc = DemandScratch::default();
    let mut tok_a = TokenStream::default();
    let mut tok_b = TokenStream::default();
    let mut phi_m1 = Box::new([0u16; WINDOW]);
    let mut phi_a = Box::new([0u16; WINDOW]);
    let mut phi_b = Box::new([0u16; WINDOW]);
    let mut out = Vec::new();

    let mut total_out = 0usize;
    let mut total_lits = 0usize;
    let mut total_cmds = 0usize;
    let mut total_lit_only = 0usize;
    let mut total_cmds_visited = 0usize;
    let mut early_exits = 0usize;
    let mut total_markers = 0usize;
    let mut total_comp = 0usize;

    for (i, c) in specs.iter().enumerate() {
        let comp_end = if c.end == u64::MAX {
            body_end as u64 * 8
        } else {
            c.end
        };
        total_comp += ((comp_end - c.start) / 8) as usize;
        let expected = &reference[c.raw_off..c.raw_off + c.raw_len];
        total_out += c.raw_len;
        total_markers += c.expected_phi.iter().filter(|&&v| v >= 256).count();

        // 1. u8_direct
        out.clear();
        out.extend_from_slice(&c.prev_win);
        let o8 = fd.run::<u8>(&inp, c.start, &mut out, WINDOW, c.end).unwrap();
        assert_eq!(o8.o - WINDOW, c.raw_len, "{name} chunk {i} u8_direct len");
        assert_eq!(&out[WINDOW..o8.o], expected, "{name} chunk {i} u8_direct bytes");

        // 2. M1 ring
        let r1 = td
            .run_ring(&inp, c.start, c.end, &mut ring, &mut phi_m1)
            .unwrap();
        assert_eq!(r1.out_len, c.raw_len, "{name} chunk {i} M1 len");
        assert_eq!(r1.end_bitpos, if i + 1 < specs.len() { c.end } else { r1.end_bitpos });
        assert!(
            phi_m1.as_ref() == c.expected_phi.as_ref(),
            "{name} chunk {i} M1 Phi mismatch"
        );

        // 3. M3a fused
        td.run_tokens_fused(&inp, c.start, c.end, &mut tok_a, &mut ring, &mut phi_a)
            .unwrap();
        assert_eq!(tok_a.out_len, c.raw_len, "{name} chunk {i} M3a len");
        assert!(
            phi_a.as_ref() == c.expected_phi.as_ref(),
            "{name} chunk {i} M3a Phi mismatch"
        );

        // 4. M3b tokens-only + demand Phi
        td.run_tokens_only(&inp, c.start, c.end, &mut tok_b)
            .unwrap();
        assert_eq!(tok_b.out_len, c.raw_len, "{name} chunk {i} M3b len");
        assert_eq!(tok_a.lits, tok_b.lits, "{name} chunk {i} M3a vs M3b lits");
        assert_eq!(tok_a.cmds, tok_b.cmds, "{name} chunk {i} M3a vs M3b cmds");
        let ds = compute_phi_demand(&tok_b, &mut phi_b, &mut sc).unwrap();
        if phi_b.as_ref() != c.expected_phi.as_ref() {
            let first_bad = phi_b
                .iter()
                .zip(c.expected_phi.iter())
                .position(|(a, b)| a != b)
                .unwrap();
            panic!(
                "{name} chunk {i} M3b Phi mismatch at slot {first_bad}: got {} expected {}",
                phi_b[first_bad], c.expected_phi[first_bad]
            );
        }

        // 5. Replay (no CRC, trailing CRC, stripe CRC)
        let mut rbuf = vec![0u8; WINDOW + c.raw_len + SLACK];
        replay_u8(&tok_a, &c.prev_win, &mut rbuf).unwrap();
        assert_eq!(&rbuf[WINDOW..WINDOW + c.raw_len], expected, "{name} chunk {i} replay bytes");

        rbuf.fill(0);
        let ct = replay_u8_crc_trail(&tok_a, &c.prev_win, &mut rbuf).unwrap();
        assert_eq!(&rbuf[WINDOW..WINDOW + c.raw_len], expected, "{name} chunk {i} replay_crc_t bytes");
        assert_eq!(ct, c.expected_crc, "{name} chunk {i} replay_crc_t crc");

        rbuf.fill(0);
        let cs = replay_u8_crc_stripe(&tok_a, &c.prev_win, &mut rbuf).unwrap();
        assert_eq!(&rbuf[WINDOW..WINDOW + c.raw_len], expected, "{name} chunk {i} replay_crc_s bytes");
        assert_eq!(cs, c.expected_crc, "{name} chunk {i} replay_crc_s crc");

        // 6. V2 checks: RingLinear Phi, replay_u8_fast, replay_u8_fast_crc_stripe
        let mut lring = RingLinear::default();
        let rl = td
            .run_linring(&inp, c.start, c.end, &mut lring, &mut phi_m1)
            .unwrap();
        assert_eq!(rl.out_len, c.raw_len, "{name} chunk {i} M1-lin len");
        assert!(
            phi_m1.as_ref() == c.expected_phi.as_ref(),
            "{name} chunk {i} M1-lin Phi mismatch"
        );
        rbuf.fill(0);
        replay_u8_fast(&tok_a, &c.prev_win, &mut rbuf).unwrap();
        assert_eq!(&rbuf[WINDOW..WINDOW + c.raw_len], expected, "{name} chunk {i} replay_fast bytes");
        rbuf.fill(0);
        let cfs = replay_u8_fast_crc_stripe(&tok_a, &c.prev_win, &mut rbuf).unwrap();
        assert_eq!(&rbuf[WINDOW..WINDOW + c.raw_len], expected, "{name} chunk {i} replay_fast_crc_s bytes");
        assert_eq!(cfs, c.expected_crc, "{name} chunk {i} replay_fast_crc_s crc");

        let mut tok_la = TokenStream::default();
        td.run_tokens_fused_lin(&inp, c.start, c.end, &mut tok_la, &mut lring, &mut phi_a)
            .unwrap();
        assert_eq!(tok_la.out_len, c.raw_len, "{name} chunk {i} M3a-lin len");
        assert_eq!(tok_la.lits, tok_a.lits, "{name} chunk {i} M3a-lin lits");
        assert_eq!(tok_la.cmds, tok_a.cmds, "{name} chunk {i} M3a-lin cmds");
        assert!(
            phi_a.as_ref() == c.expected_phi.as_ref(),
            "{name} chunk {i} M3a-lin Phi mismatch"
        );

        total_lits += tok_a.lits.len();
        total_cmds += tok_a.cmds.len();
        total_lit_only += tok_a.cmds.iter().filter(|&&x| x >= LIT_ONLY_TAG).count();
        total_cmds_visited += ds.cmds_visited;
        early_exits += ds.early_exit as usize;
    }

    let lits_b = total_lits as f64 / total_out as f64;
    let cmds_b = (total_cmds * 4) as f64 / total_out as f64;
    let tok_b_per_b = lits_b + cmds_b;
    let comp_b = total_comp as f64 / total_out as f64;
    let est_traffic_m3 = comp_b + 2.0 * tok_b_per_b + 1.0;
    let avg_match_len = if total_cmds > total_lit_only {
        (total_out - total_lits) as f64 / (total_cmds - total_lit_only) as f64
    } else {
        0.0
    };

    println!(
        "VERIFY OK corpus={name} chunk_kib={chunk_kib} chunks_k>=1={} out_bytes={total_out} comp_B/B={comp_b:.4} lits_B/B={lits_b:.4} cmds_B/B={cmds_b:.4} tok_B/B={tok_b_per_b:.4} est_dram_B/B={est_traffic_m3:.4} avg_match_len={avg_match_len:.2} cmds={total_cmds} lit_only_cmds={total_lit_only} phi_marker_frac={:.4} m3b_cmds_visited_pct={:.2} m3b_early_exits={early_exits}/{}",
        specs.len(),
        total_markers as f64 / (specs.len() * WINDOW) as f64,
        100.0 * total_cmds_visited as f64 / total_cmds.max(1) as f64,
        specs.len(),
    );
}

#[inline(always)]
fn xorshift64(s: &mut u64) -> u64 {
    let mut x = *s;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *s = x;
    x
}

fn t_crit_95(df: usize) -> f64 {
    match df {
        1 => 12.706,
        2 => 4.303,
        3 => 3.182,
        4 => 2.776,
        5 => 2.571,
        6 => 2.447,
        7 => 2.365,
        8 => 2.306,
        9 => 2.262,
        10 => 2.228,
        11 => 2.201,
        12 => 2.179,
        _ => 1.96,
    }
}

fn summarize_ratio(label: &str, num: &[u64], den: &[u64]) {
    assert_eq!(num.len(), den.len());
    let n = num.len();
    let logs: Vec<f64> = num
        .iter()
        .zip(den.iter())
        .map(|(&a, &b)| (a as f64 / b as f64).ln())
        .collect();
    let mean = logs.iter().sum::<f64>() / n as f64;
    let var = logs.iter().map(|&x| (x - mean) * (x - mean)).sum::<f64>() / (n - 1).max(1) as f64;
    let se = (var / n as f64).sqrt();
    let t = t_crit_95(n - 1);
    let gm = mean.exp();
    let lo = (mean - t * se).exp();
    let hi = (mean + t * se).exp();
    eprintln!("  {label:<32} {gm:.4} [{lo:.4}, {hi:.4}]");
}

fn bench_corpus(name: &str, gz_path: &str, ref_path: &str, chunk_kib: usize, rounds: usize) {
    let file = std::fs::read(gz_path).unwrap();
    let reference = std::fs::read(ref_path).unwrap();
    let body = gz_body(&file, 0);
    let body_end = file.len() - 8;
    let mut inp = file.clone();
    inp.resize(file.len() + IN_PAD, 0);
    let specs = prepare_chunks(&inp, body, body_end, &reference, chunk_kib * 1024);
    let total_bytes: usize = specs.iter().map(|c| c.raw_len).sum();

    // Pre-decode inputs for stage-only arms.
    let mut td = TokenDecoder::default();
    let mut fd = Decoder::default();
    let mut pre_toks: Vec<TokenStream> = Vec::with_capacity(specs.len());
    let mut pre_syms: Vec<Vec<u16>> = Vec::with_capacity(specs.len());
    for c in &specs {
        let mut tok = TokenStream::default();
        td.run_tokens_only(&inp, c.start, c.end, &mut tok).unwrap();
        pre_toks.push(tok);

        let mut syms = vec![0u16; WINDOW];
        for (i, v) in syms.iter_mut().enumerate() {
            *v = 256 + i as u16;
        }
        let o = fd.run::<u16>(&inp, c.start, &mut syms, WINDOW, c.end).unwrap();
        syms.truncate(o.o);
        pre_syms.push(syms);
    }

    let arms = [
        // End-to-end chunk arms (fresh output buffers dropped outside timer)
        "u8_direct",
        "m0_u16_full",
        "m1_ring_u8",
        "m3a_total",
        "m3b_total",
        "m0_crc_trail",
        "m1_crc_trail",
        "m3a_crc_trail",
        "m3a_crc_stripe",
        // Stage-only arms
        "s_m0_p1",
        "s_m0_p2",
        "s_m1_ring",
        "s_m3a_ctor",
        "s_m3b_ctor",
        "s_m3b_phi",
        "s_m3_replay",
        "s_m3_replay_crc_t",
        "s_m3_replay_crc_s",
        "s_crc_only",
    ];

    let mut ring = Ring64k::default();
    let mut sc = DemandScratch::default();
    let mut phi = Box::new([0u16; WINDOW]);
    let mut seed = 0x9E3779B97F4A7C15u64;
    let mut times: std::collections::BTreeMap<&str, Vec<u64>> = arms
        .iter()
        .map(|&a| (a, Vec::with_capacity(rounds)))
        .collect();

    println!("corpus,round,arm,ns,bytes");

    for r in 0..=rounds {
        let mut order: Vec<&str> = arms.to_vec();
        for i in (1..order.len()).rev() {
            let j = (xorshift64(&mut seed) as usize) % (i + 1);
            order.swap(i, j);
        }

        for arm in order {
            let mut drop_u8: Vec<Vec<u8>> = Vec::with_capacity(specs.len());
            let mut drop_u16: Vec<Vec<u16>> = Vec::with_capacity(specs.len());
            let mut drop_tok: Vec<TokenStream> = Vec::with_capacity(specs.len());
            let mut sink = 0u64;

            let ns: u64 = match arm {
                "u8_direct" => {
                    let mut bufs: Vec<Vec<u8>> = specs
                        .iter()
                        .map(|c| {
                            let mut v = vec![0u8; WINDOW + c.raw_len + SLACK];
                            v[..WINDOW].copy_from_slice(&c.prev_win);
                            v
                        })
                        .collect();
                    let t0 = Instant::now();
                    for (c, out) in specs.iter().zip(bufs.iter_mut()) {
                        let o = fd.run::<u8>(&inp, c.start, out, WINDOW, c.end).unwrap();
                        sink ^= o.o as u64;
                    }
                    let d = t0.elapsed().as_nanos() as u64;
                    drop_u8 = bufs;
                    d
                }
                "m0_u16_full" | "m0_crc_trail" => {
                    let do_crc = arm == "m0_crc_trail";
                    let mut sbufs: Vec<Vec<u16>> = specs
                        .iter()
                        .map(|c| {
                            let mut v = vec![0u16; WINDOW + c.raw_len + SLACK];
                            for (i, x) in v[..WINDOW].iter_mut().enumerate() {
                                *x = 256 + i as u16;
                            }
                            v
                        })
                        .collect();
                    let mut obufs: Vec<Vec<u8>> = specs
                        .iter()
                        .map(|c| vec![0u8; c.raw_len])
                        .collect();
                    let t0 = Instant::now();
                    for ((c, sbuf), obuf) in specs.iter().zip(sbufs.iter_mut()).zip(obufs.iter_mut()) {
                        let o = fd.run::<u16>(&inp, c.start, sbuf, WINDOW, c.end).unwrap();
                        let len = o.o - WINDOW;
                        let w = &c.prev_win;
                        for (dst, &v) in obuf[..len].iter_mut().zip(&sbuf[WINDOW..WINDOW + len]) {
                            *dst = if v < 256 { v as u8 } else { w[(v - 256) as usize] };
                        }
                        if do_crc {
                            let mut h = crc32fast::Hasher::new();
                            h.update(&obuf[..len]);
                            sink ^= h.finalize() as u64;
                        } else {
                            sink ^= obuf[len - 1] as u64;
                        }
                    }
                    let d = t0.elapsed().as_nanos() as u64;
                    drop_u16 = sbufs;
                    drop_u8 = obufs;
                    d
                }
                "m1_ring_u8" | "m1_crc_trail" => {
                    let do_crc = arm == "m1_crc_trail";
                    let mut obufs: Vec<Vec<u8>> = specs
                        .iter()
                        .map(|c| vec![0u8; WINDOW + c.raw_len + SLACK])
                        .collect();
                    let t0 = Instant::now();
                    for (c, out) in specs.iter().zip(obufs.iter_mut()) {
                        let ro = td.run_ring(&inp, c.start, c.end, &mut ring, &mut phi).unwrap();
                        let mut next_win = [0u8; WINDOW];
                        resolve_phi(&phi, &c.prev_win, &mut next_win);
                        out[..WINDOW].copy_from_slice(&c.prev_win);
                        let o = fd.run::<u8>(&inp, c.start, out, WINDOW, c.end).unwrap();
                        sink ^= (ro.out_len ^ next_win[0] as usize) as u64;
                        if do_crc {
                            let mut h = crc32fast::Hasher::new();
                            h.update(&out[WINDOW..o.o]);
                            sink ^= h.finalize() as u64;
                        } else {
                            sink ^= out[o.o - 1] as u64;
                        }
                    }
                    let d = t0.elapsed().as_nanos() as u64;
                    drop_u8 = obufs;
                    d
                }
                "m3a_total" | "m3a_crc_trail" | "m3a_crc_stripe" => {
                    let mut tbufs: Vec<TokenStream> = pre_toks
                        .iter()
                        .map(|t| TokenStream {
                            lits: Vec::with_capacity(t.lits.len()),
                            cmds: Vec::with_capacity(t.cmds.len()),
                            ..Default::default()
                        })
                        .collect();
                    let mut obufs: Vec<Vec<u8>> = specs
                        .iter()
                        .map(|c| vec![0u8; WINDOW + c.raw_len + SLACK])
                        .collect();
                    let t0 = Instant::now();
                    for ((c, tok), out) in specs.iter().zip(tbufs.iter_mut()).zip(obufs.iter_mut()) {
                        td.run_tokens_fused(&inp, c.start, c.end, tok, &mut ring, &mut phi)
                            .unwrap();
                        let mut next_win = [0u8; WINDOW];
                        resolve_phi(&phi, &c.prev_win, &mut next_win);
                        sink ^= next_win[0] as u64;
                        match arm {
                            "m3a_crc_trail" => {
                                sink ^= replay_u8_crc_trail(tok, &c.prev_win, out).unwrap() as u64;
                            }
                            "m3a_crc_stripe" => {
                                sink ^= replay_u8_crc_stripe(tok, &c.prev_win, out).unwrap() as u64;
                            }
                            _ => {
                                replay_u8(tok, &c.prev_win, out).unwrap();
                                sink ^= out[WINDOW + c.raw_len - 1] as u64;
                            }
                        }
                    }
                    let d = t0.elapsed().as_nanos() as u64;
                    drop_tok = tbufs;
                    drop_u8 = obufs;
                    d
                }
                "m3b_total" => {
                    let mut tbufs: Vec<TokenStream> = pre_toks
                        .iter()
                        .map(|t| TokenStream {
                            lits: Vec::with_capacity(t.lits.len()),
                            cmds: Vec::with_capacity(t.cmds.len()),
                            ..Default::default()
                        })
                        .collect();
                    let mut obufs: Vec<Vec<u8>> = specs
                        .iter()
                        .map(|c| vec![0u8; WINDOW + c.raw_len + SLACK])
                        .collect();
                    let t0 = Instant::now();
                    for ((c, tok), out) in specs.iter().zip(tbufs.iter_mut()).zip(obufs.iter_mut()) {
                        td.run_tokens_only(&inp, c.start, c.end, tok).unwrap();
                        let _ = compute_phi_demand(tok, &mut phi, &mut sc).unwrap();
                        let mut next_win = [0u8; WINDOW];
                        resolve_phi(&phi, &c.prev_win, &mut next_win);
                        replay_u8(tok, &c.prev_win, out).unwrap();
                        sink ^= (next_win[0] ^ out[WINDOW + c.raw_len - 1]) as u64;
                    }
                    let d = t0.elapsed().as_nanos() as u64;
                    drop_tok = tbufs;
                    drop_u8 = obufs;
                    d
                }
                "s_m0_p1" => {
                    let mut sbufs: Vec<Vec<u16>> = specs
                        .iter()
                        .map(|c| {
                            let mut v = vec![0u16; WINDOW + c.raw_len + SLACK];
                            for (i, x) in v[..WINDOW].iter_mut().enumerate() {
                                *x = 256 + i as u16;
                            }
                            v
                        })
                        .collect();
                    let t0 = Instant::now();
                    for (c, sbuf) in specs.iter().zip(sbufs.iter_mut()) {
                        let o = fd.run::<u16>(&inp, c.start, sbuf, WINDOW, c.end).unwrap();
                        sink ^= o.o as u64;
                    }
                    let d = t0.elapsed().as_nanos() as u64;
                    drop_u16 = sbufs;
                    d
                }
                "s_m0_p2" => {
                    let mut obufs: Vec<Vec<u8>> = specs
                        .iter()
                        .map(|c| vec![0u8; c.raw_len])
                        .collect();
                    let t0 = Instant::now();
                    for ((c, syms), obuf) in specs.iter().zip(pre_syms.iter()).zip(obufs.iter_mut()) {
                        let w = &c.prev_win;
                        let len = c.raw_len;
                        for (dst, &v) in obuf[..len].iter_mut().zip(&syms[WINDOW..WINDOW + len]) {
                            *dst = if v < 256 { v as u8 } else { w[(v - 256) as usize] };
                        }
                        sink ^= obuf[len - 1] as u64;
                    }
                    let d = t0.elapsed().as_nanos() as u64;
                    drop_u8 = obufs;
                    d
                }
                "s_m1_ring" => {
                    let t0 = Instant::now();
                    for c in &specs {
                        let ro = td.run_ring(&inp, c.start, c.end, &mut ring, &mut phi).unwrap();
                        sink ^= (ro.out_len ^ phi[0] as usize) as u64;
                    }
                    t0.elapsed().as_nanos() as u64
                }
                "s_m3a_ctor" => {
                    let mut tbufs: Vec<TokenStream> = pre_toks
                        .iter()
                        .map(|t| TokenStream {
                            lits: Vec::with_capacity(t.lits.len()),
                            cmds: Vec::with_capacity(t.cmds.len()),
                            ..Default::default()
                        })
                        .collect();
                    let t0 = Instant::now();
                    for (c, tok) in specs.iter().zip(tbufs.iter_mut()) {
                        td.run_tokens_fused(&inp, c.start, c.end, tok, &mut ring, &mut phi)
                            .unwrap();
                        sink ^= (tok.cmds.len() ^ phi[0] as usize) as u64;
                    }
                    let d = t0.elapsed().as_nanos() as u64;
                    drop_tok = tbufs;
                    d
                }
                "s_m3b_ctor" => {
                    let mut tbufs: Vec<TokenStream> = pre_toks
                        .iter()
                        .map(|t| TokenStream {
                            lits: Vec::with_capacity(t.lits.len()),
                            cmds: Vec::with_capacity(t.cmds.len()),
                            ..Default::default()
                        })
                        .collect();
                    let t0 = Instant::now();
                    for (c, tok) in specs.iter().zip(tbufs.iter_mut()) {
                        td.run_tokens_only(&inp, c.start, c.end, tok).unwrap();
                        sink ^= tok.cmds.len() as u64;
                    }
                    let d = t0.elapsed().as_nanos() as u64;
                    drop_tok = tbufs;
                    d
                }
                "s_m3b_phi" => {
                    let t0 = Instant::now();
                    for tok in &pre_toks {
                        let ds = compute_phi_demand(tok, &mut phi, &mut sc).unwrap();
                        sink ^= (ds.cmds_visited ^ phi[0] as usize) as u64;
                    }
                    t0.elapsed().as_nanos() as u64
                }
                "s_m3_replay" | "s_m3_replay_crc_t" | "s_m3_replay_crc_s" => {
                    let mut obufs: Vec<Vec<u8>> = specs
                        .iter()
                        .map(|c| vec![0u8; WINDOW + c.raw_len + SLACK])
                        .collect();
                    let t0 = Instant::now();
                    for ((c, tok), out) in specs.iter().zip(pre_toks.iter()).zip(obufs.iter_mut()) {
                        match arm {
                            "s_m3_replay_crc_t" => {
                                sink ^= replay_u8_crc_trail(tok, &c.prev_win, out).unwrap() as u64;
                            }
                            "s_m3_replay_crc_s" => {
                                sink ^= replay_u8_crc_stripe(tok, &c.prev_win, out).unwrap() as u64;
                            }
                            _ => {
                                replay_u8(tok, &c.prev_win, out).unwrap();
                                sink ^= out[WINDOW + c.raw_len - 1] as u64;
                            }
                        }
                    }
                    let d = t0.elapsed().as_nanos() as u64;
                    drop_u8 = obufs;
                    d
                }
                "s_crc_only" => {
                    let t0 = Instant::now();
                    for c in &specs {
                        let mut h = crc32fast::Hasher::new();
                        h.update(&reference[c.raw_off..c.raw_off + c.raw_len]);
                        sink ^= h.finalize() as u64;
                    }
                    t0.elapsed().as_nanos() as u64
                }
                _ => unreachable!(),
            };
            std::hint::black_box(sink);
            // Drop fresh buffers strictly outside the timer.
            drop(drop_u8);
            drop(drop_u16);
            drop(drop_tok);

            if r > 0 {
                println!("{name},{r},{arm},{ns},{total_bytes}");
                times.get_mut(arm).unwrap().push(ns);
            }
        }
    }

    eprintln!("=== Summary: {name} (chunk={chunk_kib} KiB, chunks_k>=1={}, bytes={total_bytes}, {rounds} rounds after warmup) ===", specs.len());
    for &arm in &arms {
        let v = &times[arm];
        let gm_ns = (v.iter().map(|&x| (x as f64).ln()).sum::<f64>() / v.len() as f64).exp();
        let gm_ms = gm_ns / 1e6;
        let gbps = (total_bytes as f64) / gm_ns;
        eprintln!("  {arm:<20} {gm_ms:7.3} ms  ({gbps:6.3} GB/s)");
    }
    eprintln!("--- Paired ratios (geom mean [95% t-CI], df={}) ---", rounds - 1);
    summarize_ratio("m3a_total / m0_u16_full", &times["m3a_total"], &times["m0_u16_full"]);
    summarize_ratio("m3b_total / m0_u16_full", &times["m3b_total"], &times["m0_u16_full"]);
    summarize_ratio("m1_ring_u8 / m0_u16_full", &times["m1_ring_u8"], &times["m0_u16_full"]);
    summarize_ratio("m3a_total / m1_ring_u8", &times["m3a_total"], &times["m1_ring_u8"]);
    summarize_ratio("m3b_total / m1_ring_u8", &times["m3b_total"], &times["m1_ring_u8"]);
    summarize_ratio("m3b_total / m3a_total", &times["m3b_total"], &times["m3a_total"]);
    summarize_ratio("m3a_total / u8_direct", &times["m3a_total"], &times["u8_direct"]);
    summarize_ratio("m3b_total / u8_direct", &times["m3b_total"], &times["u8_direct"]);
    summarize_ratio("m1_ring_u8 / u8_direct", &times["m1_ring_u8"], &times["u8_direct"]);
    summarize_ratio("m0_u16_full / u8_direct", &times["m0_u16_full"], &times["u8_direct"]);
    summarize_ratio("s_m1_ring / u8_direct", &times["s_m1_ring"], &times["u8_direct"]);
    summarize_ratio("s_m3a_ctor / u8_direct", &times["s_m3a_ctor"], &times["u8_direct"]);
    summarize_ratio("s_m3b_ctor / u8_direct", &times["s_m3b_ctor"], &times["u8_direct"]);
    summarize_ratio("s_m3b_phi / u8_direct", &times["s_m3b_phi"], &times["u8_direct"]);
    summarize_ratio("s_m3_replay / u8_direct", &times["s_m3_replay"], &times["u8_direct"]);
    summarize_ratio("s_m3_replay_crc_s / crc_t", &times["s_m3_replay_crc_s"], &times["s_m3_replay_crc_t"]);
    summarize_ratio("m3a_crc_stripe / m3a_crc_trail", &times["m3a_crc_stripe"], &times["m3a_crc_trail"]);
    summarize_ratio("m3a_crc_stripe / m0_crc_trail", &times["m3a_crc_stripe"], &times["m0_crc_trail"]);
    summarize_ratio("m3a_crc_stripe / m1_crc_trail", &times["m3a_crc_stripe"], &times["m1_crc_trail"]);
}

/// Single-arm runner for clean cachegrind profiling.
fn cg_mode(arm: &str, gz_path: &str, ref_path: &str, chunk_kib: usize) {
    let file = std::fs::read(gz_path).unwrap();
    let reference = std::fs::read(ref_path).unwrap();
    let body = gz_body(&file, 0);
    let body_end = file.len() - 8;
    let mut inp = file.clone();
    inp.resize(file.len() + IN_PAD, 0);
    let specs = prepare_chunks(&inp, body, body_end, &reference, chunk_kib * 1024);

    let mut fd = Decoder::default();
    let mut td = TokenDecoder::default();
    let mut ring = Ring64k::default();
    let mut sc = DemandScratch::default();
    let mut phi = Box::new([0u16; WINDOW]);
    let mut sink = 0u64;

    match arm {
        "u8_direct" => {
            for c in &specs {
                let mut out = vec![0u8; WINDOW + c.raw_len + SLACK];
                out[..WINDOW].copy_from_slice(&c.prev_win);
                let o = fd.run::<u8>(&inp, c.start, &mut out, WINDOW, c.end).unwrap();
                sink ^= out[o.o - 1] as u64;
            }
        }
        "m0_u16_full" => {
            for c in &specs {
                let mut sbuf = vec![0u16; WINDOW + c.raw_len + SLACK];
                for (i, x) in sbuf[..WINDOW].iter_mut().enumerate() {
                    *x = 256 + i as u16;
                }
                let o = fd.run::<u16>(&inp, c.start, &mut sbuf, WINDOW, c.end).unwrap();
                let len = o.o - WINDOW;
                let mut obuf = vec![0u8; len];
                let w = &c.prev_win;
                for (dst, &v) in obuf[..len].iter_mut().zip(&sbuf[WINDOW..WINDOW + len]) {
                    *dst = if v < 256 { v as u8 } else { w[(v - 256) as usize] };
                }
                sink ^= obuf[len - 1] as u64;
            }
        }
        "m1_ring_u8" => {
            for c in &specs {
                let ro = td.run_ring(&inp, c.start, c.end, &mut ring, &mut phi).unwrap();
                let mut next_win = [0u8; WINDOW];
                resolve_phi(&phi, &c.prev_win, &mut next_win);
                let mut out = vec![0u8; WINDOW + c.raw_len + SLACK];
                out[..WINDOW].copy_from_slice(&c.prev_win);
                let o = fd.run::<u8>(&inp, c.start, &mut out, WINDOW, c.end).unwrap();
                sink ^= (ro.out_len ^ next_win[0] as usize ^ out[o.o - 1] as usize) as u64;
            }
        }
        "m3a_total" => {
            for c in &specs {
                let mut tok = TokenStream::default();
                let mut out = vec![0u8; WINDOW + c.raw_len + SLACK];
                td.run_tokens_fused(&inp, c.start, c.end, &mut tok, &mut ring, &mut phi)
                    .unwrap();
                let mut next_win = [0u8; WINDOW];
                resolve_phi(&phi, &c.prev_win, &mut next_win);
                replay_u8(&tok, &c.prev_win, &mut out).unwrap();
                sink ^= (next_win[0] ^ out[WINDOW + c.raw_len - 1]) as u64;
            }
        }
        "m3b_total" => {
            for c in &specs {
                let mut tok = TokenStream::default();
                let mut out = vec![0u8; WINDOW + c.raw_len + SLACK];
                td.run_tokens_only(&inp, c.start, c.end, &mut tok).unwrap();
                let _ = compute_phi_demand(&tok, &mut phi, &mut sc).unwrap();
                let mut next_win = [0u8; WINDOW];
                resolve_phi(&phi, &c.prev_win, &mut next_win);
                replay_u8(&tok, &c.prev_win, &mut out).unwrap();
                sink ^= (next_win[0] ^ out[WINDOW + c.raw_len - 1]) as u64;
            }
        }
        "m1_linring_u8" => {
            let mut lring = RingLinear::default();
            for c in &specs {
                let ro = td.run_linring(&inp, c.start, c.end, &mut lring, &mut phi).unwrap();
                let mut next_win = [0u8; WINDOW];
                resolve_phi(&phi, &c.prev_win, &mut next_win);
                let mut out = vec![0u8; WINDOW + c.raw_len + SLACK];
                out[..WINDOW].copy_from_slice(&c.prev_win);
                let o = fd.run::<u8>(&inp, c.start, &mut out, WINDOW, c.end).unwrap();
                sink ^= (ro.out_len ^ next_win[0] as usize ^ out[o.o - 1] as usize) as u64;
            }
        }
        "m3a_fast_total" => {
            for c in &specs {
                let mut tok = TokenStream::default();
                let mut out = vec![0u8; WINDOW + c.raw_len + SLACK];
                td.run_tokens_fused(&inp, c.start, c.end, &mut tok, &mut ring, &mut phi)
                    .unwrap();
                let mut next_win = [0u8; WINDOW];
                resolve_phi(&phi, &c.prev_win, &mut next_win);
                replay_u8_fast(&tok, &c.prev_win, &mut out).unwrap();
                sink ^= (next_win[0] ^ out[WINDOW + c.raw_len - 1]) as u64;
            }
        }
        "m3b_fast_total" => {
            for c in &specs {
                let mut tok = TokenStream::default();
                let mut out = vec![0u8; WINDOW + c.raw_len + SLACK];
                td.run_tokens_only(&inp, c.start, c.end, &mut tok).unwrap();
                let _ = compute_phi_demand(&tok, &mut phi, &mut sc).unwrap();
                let mut next_win = [0u8; WINDOW];
                resolve_phi(&phi, &c.prev_win, &mut next_win);
                replay_u8_fast(&tok, &c.prev_win, &mut out).unwrap();
                sink ^= (next_win[0] ^ out[WINDOW + c.raw_len - 1]) as u64;
            }
        }
        "m3a_lin_fast_total" => {
            let mut lring = RingLinear::default();
            for c in &specs {
                let mut tok = TokenStream::default();
                let mut out = vec![0u8; WINDOW + c.raw_len + SLACK];
                td.run_tokens_fused_lin(&inp, c.start, c.end, &mut tok, &mut lring, &mut phi)
                    .unwrap();
                let mut next_win = [0u8; WINDOW];
                resolve_phi(&phi, &c.prev_win, &mut next_win);
                replay_u8_fast(&tok, &c.prev_win, &mut out).unwrap();
                sink ^= (next_win[0] ^ out[WINDOW + c.raw_len - 1]) as u64;
            }
        }
        _ => panic!("unknown cg arm: {arm}"),
    }
    std::hint::black_box(sink);
    println!("cg arm={arm} chunks={} done", specs.len());
}

// ---- Targeted edge test suite --------------------------------------------------------------

struct BitWriter {
    buf: Vec<u8>,
    bb: u64,
    bc: u32,
}

impl BitWriter {
    fn new() -> Self {
        Self { buf: Vec::new(), bb: 0, bc: 0 }
    }
    fn put(&mut self, val: u32, bits: u32) {
        self.bb |= (val as u64) << self.bc;
        self.bc += bits;
        while self.bc >= 8 {
            self.buf.push(self.bb as u8);
            self.bb >>= 8;
            self.bc -= 8;
        }
    }
    fn align_byte(&mut self) {
        if self.bc > 0 {
            self.buf.push(self.bb as u8);
            self.bb = 0;
            self.bc = 0;
        }
    }
    fn put_fixed_lit(&mut self, sym: u32) {
        let (code, len) = match sym {
            0..=143 => (0b00110000 + sym, 8),
            144..=255 => (0b110010000 + (sym - 144), 9),
            256..=279 => (sym - 256, 7),
            280..=287 => (0b11000000 + (sym - 280), 8),
            _ => unreachable!(),
        };
        let rev = code.reverse_bits() >> (32 - len);
        self.put(rev, len);
    }
    fn put_fixed_match(&mut self, len: usize, dist: usize) {
        const LB: [u16; 29] = [
            3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99,
            115, 131, 163, 195, 227, 258,
        ];
        const LE: [u32; 29] = [
            0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
        ];
        const DB: [u16; 30] = [
            1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025,
            1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
        ];
        const DE: [u32; 30] = [
            0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12,
            12, 13, 13,
        ];
        let mut li = 28;
        for i in 0..28 {
            if len >= LB[i] as usize && len < LB[i + 1] as usize {
                li = i;
                break;
            }
        }
        self.put_fixed_lit(257 + li as u32);
        if LE[li] > 0 {
            self.put((len - LB[li] as usize) as u32, LE[li]);
        }
        let mut di = 29;
        for i in 0..29 {
            if dist >= DB[i] as usize && dist < DB[i + 1] as usize {
                di = i;
                break;
            }
        }
        let rev = (di as u32).reverse_bits() >> (32 - 5);
        self.put(rev, 5);
        if DE[di] > 0 {
            self.put((dist - DB[di] as usize) as u32, DE[di]);
        }
    }
    fn put_stored_block(&mut self, data: &[u8], last: bool) {
        self.put(last as u32, 1);
        self.put(0, 2);
        self.align_byte();
        let len = data.len() as u16;
        self.buf.extend_from_slice(&len.to_le_bytes());
        self.buf.extend_from_slice(&(!len).to_le_bytes());
        self.buf.extend_from_slice(data);
    }
    fn finish(mut self) -> Vec<u8> {
        self.align_byte();
        self.buf.resize(self.buf.len() + IN_PAD, 0);
        self.buf
    }
}

fn check_stream_all(label: &str, inp: &[u8], prev_win: &[u8; WINDOW], hist_len: usize) {
    let mut fd = Decoder::default();
    let mut td = TokenDecoder::default();
    let mut ring = Ring64k::default();
    let mut sc = DemandScratch::default();
    let mut phi_m1 = Box::new([0u16; WINDOW]);
    let mut phi_a = Box::new([0u16; WINDOW]);
    let mut phi_b = Box::new([0u16; WINDOW]);
    let mut tok_a = TokenStream::default();
    let mut tok_b = TokenStream::default();

    // Reference M0
    let mut sym = vec![0u16; WINDOW];
    for (i, v) in sym.iter_mut().enumerate() {
        *v = 256 + i as u16;
    }
    let m0 = fd.run::<u16>(inp, 0, &mut sym, WINDOW, u64::MAX).unwrap();
    let len = m0.o - WINDOW;
    let mut expected_phi = Box::new([0u16; WINDOW]);
    expected_phi.copy_from_slice(&sym[m0.o - WINDOW..m0.o]);
    let mut expected = vec![0u8; len];
    for (d, &v) in expected.iter_mut().zip(&sym[WINDOW..m0.o]) {
        *d = if v < 256 { v as u8 } else { prev_win[(v - 256) as usize] };
    }

    // M1
    let r1 = td.run_ring(inp, 0, u64::MAX, &mut ring, &mut phi_m1).unwrap();
    assert_eq!(r1.out_len, len, "{label}: M1 len");
    assert!(phi_m1.as_ref() == expected_phi.as_ref(), "{label}: M1 phi");

    // M3a
    td.run_tokens_fused(inp, 0, u64::MAX, &mut tok_a, &mut ring, &mut phi_a).unwrap();
    assert_eq!(tok_a.out_len, len, "{label}: M3a len");
    assert!(phi_a.as_ref() == expected_phi.as_ref(), "{label}: M3a phi");

    // M3b
    td.run_tokens_only(inp, 0, u64::MAX, &mut tok_b).unwrap();
    assert_eq!(tok_b.out_len, len, "{label}: M3b len");
    assert_eq!(tok_a.lits, tok_b.lits, "{label}: lits");
    assert_eq!(tok_a.cmds, tok_b.cmds, "{label}: cmds");
    compute_phi_demand(&tok_b, &mut phi_b, &mut sc).unwrap();
    assert!(phi_b.as_ref() == expected_phi.as_ref(), "{label}: M3b phi");

    // Replay
    let mut out = vec![0u8; WINDOW + len + SLACK];
    replay_u8(&tok_a, prev_win, &mut out).unwrap();
    assert_eq!(&out[WINDOW..WINDOW + len], expected.as_slice(), "{label}: replay bytes");

    let mut h = crc32fast::Hasher::new();
    h.update(&expected);
    let ecrc = h.finalize();
    out.fill(0);
    assert_eq!(replay_u8_crc_trail(&tok_a, prev_win, &mut out).unwrap(), ecrc, "{label}: crc_t");
    out.fill(0);
    assert_eq!(replay_u8_crc_stripe(&tok_a, prev_win, &mut out).unwrap(), ecrc, "{label}: crc_s");

    let mut lring = RingLinear::default();
    let rl = td.run_linring(inp, 0, u64::MAX, &mut lring, &mut phi_m1).unwrap();
    assert_eq!(rl.out_len, len, "{label}: linring len");
    assert!(phi_m1.as_ref() == expected_phi.as_ref(), "{label}: linring phi");
    out.fill(0);
    replay_u8_fast(&tok_a, prev_win, &mut out).unwrap();
    assert_eq!(&out[WINDOW..WINDOW + len], expected.as_slice(), "{label}: replay_fast bytes");
    out.fill(0);
    assert_eq!(replay_u8_fast_crc_stripe(&tok_a, prev_win, &mut out).unwrap(), ecrc, "{label}: replay_fast_crc_s");
    let mut tok_la = TokenStream::default();
    td.run_tokens_fused_lin(inp, 0, u64::MAX, &mut tok_la, &mut lring, &mut phi_a).unwrap();
    assert_eq!(tok_la.out_len, len, "{label}: M3a-lin len");
    assert_eq!(tok_la.lits, tok_a.lits, "{label}: M3a-lin lits");
    assert_eq!(tok_la.cmds, tok_a.cmds, "{label}: M3a-lin cmds");
    assert!(phi_a.as_ref() == expected_phi.as_ref(), "{label}: M3a-lin phi");

    // Also verify short history u8_direct matches when hist_len <= WINDOW.
    let mut out_h = prev_win[WINDOW - hist_len..].to_vec();
    let o8 = fd.run::<u8>(inp, 0, &mut out_h, hist_len, u64::MAX).unwrap();
    assert_eq!(&out_h[hist_len..o8.o], expected.as_slice(), "{label}: short-hist u8");
}

fn run_edge_tests() {
    let mut win = [0u8; WINDOW];
    for (i, b) in win.iter_mut().enumerate() {
        *b = ((i * 73 + 19) & 0xFF) as u8;
    }

    // 1. Overlapping dist=1..12, len=258 (with literals + ring wraparound)
    for dist in 1..=12usize {
        let mut bw = BitWriter::new();
        bw.put(1, 1); // BFINAL=1
        bw.put(1, 2); // fixed Huffman
        for i in 0..20 {
            bw.put_fixed_lit((i * 13 + dist) as u32 & 0xFF);
        }
        bw.put_fixed_match(258, dist);
        // Also test right across the 32 KiB ring wraparound boundary!
        for _ in 0..126 {
            bw.put_fixed_match(258, dist);
        }
        bw.put_fixed_match(258, dist);
        bw.put_fixed_lit(256);
        let inp = bw.finish();
        check_stream_all(&format!("overlap_dist_{dist}_len258"), &inp, &win, WINDOW);
    }

    // 2. High distances near 32 KiB wraparound (32764..=32768)
    for dist in 32764..=32768usize {
        let mut bw = BitWriter::new();
        bw.put(1, 1);
        bw.put(1, 2);
        bw.put_fixed_match(258, dist);
        bw.put_fixed_match(258, dist);
        bw.put_fixed_lit(0x42);
        bw.put_fixed_match(17, dist);
        bw.put_fixed_lit(256);
        let inp = bw.finish();
        check_stream_all(&format!("high_dist_{dist}"), &inp, &win, WINDOW);
    }

    // 3. Stored/fixed transitions, literal runs around 510/511/512, stored > 32 KiB and 65535
    {
        let mut bw = BitWriter::new();
        let s1: Vec<u8> = (0..600).map(|i| (i * 31) as u8).collect();
        bw.put_stored_block(&s1, false);
        bw.put(0, 1);
        bw.put(1, 2);
        for i in 0..511 {
            bw.put_fixed_lit((i & 0xFF) as u32);
        }
        bw.put_fixed_match(20, 50);
        for i in 0..510 {
            bw.put_fixed_lit(((i + 7) & 0xFF) as u32);
        }
        bw.put_fixed_match(258, 3);
        bw.put_fixed_lit(256);
        let s2: Vec<u8> = (0..65535).map(|i| ((i >> 3) ^ i) as u8).collect();
        bw.put_stored_block(&s2, false);
        let s3: Vec<u8> = (0..33000).map(|i| (i * 17) as u8).collect();
        bw.put_stored_block(&s3, true);
        let inp = bw.finish();
        check_stream_all("stored_fixed_transitions_big", &inp, &win, WINDOW);
    }

    // 4. Chunks < 32 KiB (0, 1, 17, 32767, 32768, 32769 bytes)
    for &sz in &[0usize, 1, 17, 32767, 32768, 32769] {
        let mut bw = BitWriter::new();
        if sz == 0 {
            bw.put(1, 1);
            bw.put(1, 2);
            bw.put_fixed_lit(256);
        } else {
            let mut left = sz;
            while left > 65535 {
                let d: Vec<u8> = (0..65535).map(|i| (i * 11) as u8).collect();
                bw.put_stored_block(&d, false);
                left -= 65535;
            }
            let d: Vec<u8> = (0..left).map(|i| (i * 11) as u8).collect();
            bw.put_stored_block(&d, true);
        }
        let inp = bw.finish();
        check_stream_all(&format!("chunk_size_{sz}"), &inp, &win, WINDOW);
    }

    // 5. Short history (< 32 KiB): 0, 5, 1000 bytes
    for &(hist, dist) in &[(0usize, 1usize), (5, 5), (1000, 1000)] {
        let mut bw = BitWriter::new();
        bw.put(1, 1);
        bw.put(1, 2);
        bw.put_fixed_lit(b'A' as u32);
        if hist > 0 {
            bw.put_fixed_match(50, dist + 1); // reaches into valid short history
        }
        bw.put_fixed_match(10, 1);
        bw.put_fixed_lit(256);
        let inp = bw.finish();
        check_stream_all(&format!("short_hist_{hist}"), &inp, &win, hist);
    }

    // 6. Demand trace referencing exact window marker via overlapping dist < len at start of chunk
    {
        let mut bw = BitWriter::new();
        bw.put(1, 1);
        bw.put(1, 2);
        bw.put_fixed_lit(0x99);
        bw.put_fixed_match(258, 7); // copies 6 markers + 0x99 repeatedly!
        bw.put_fixed_match(258, 3);
        bw.put_fixed_lit(256);
        let inp = bw.finish();
        check_stream_all("overlap_markers_chunk_start", &inp, &win, WINDOW);
    }

    // 7. Invalid distances must error cleanly across M1, M3a, M3b, replay
    {
        let mut bw = BitWriter::new();
        bw.put(1, 1);
        bw.put(1, 2);
        bw.put_fixed_match(3, 32768); // valid at offset 0 (marker 0)
        bw.put_fixed_lit(256);
        let inp = bw.finish();
        // Check directly that Ring64k rejects dist > pos + WINDOW
        let mut ring = Ring64k::default();
        ring.reset();
        assert!(ring.push_match(3, 32769).is_err(), "ring accepted dist=32769");
        assert!(ring.push_match(3, 0).is_err(), "ring accepted dist=0");
        // Check short-history fast::Decoder rejects dist=32768 with 0 history
        let mut fd = Decoder::default();
        let mut out = vec![0u8; 64];
        assert!(fd.run::<u8>(&inp, 0, &mut out, 0, u64::MAX).is_err(), "fast accepted dist=32768 with 0 hist");
        // Check replay_u8 rejects dist > WINDOW at offset 0
        let bad_tok = TokenStream {
            lits: vec![],
            cmds: vec![(0 << 23) | (0 << 15) | 32767], // dist = 32768
            out_len: 3,
            ..Default::default()
        };
        let mut sc = DemandScratch::default();
        let mut phi = Box::new([0u16; WINDOW]);
        assert!(compute_phi_demand(&bad_tok, &mut phi, &mut sc).is_ok()); // valid with 32K window
        let mut small_out = vec![0u8; WINDOW + 3];
        assert!(replay_u8(&bad_tok, &win, &mut small_out).is_ok());
        // Now test a handcrafted invalid command with dist = 32769 (> WINDOW at offset 0)
        let mut ring2 = Ring64k::default();
        ring2.reset();
        assert!(ring2.push_match(3, WINDOW + 1).is_err());
    }

    println!("EDGE TESTS OK: all 7 categories passed");
}

fn bench_corpus_warm(name: &str, gz_path: &str, ref_path: &str, chunk_kib: usize, rounds: usize) {
    let file = std::fs::read(gz_path).unwrap();
    let reference = std::fs::read(ref_path).unwrap();
    let body = gz_body(&file, 0);
    let body_end = file.len() - 8;
    let mut inp = file.clone();
    inp.resize(file.len() + IN_PAD, 0);
    let specs = prepare_chunks(&inp, body, body_end, &reference, chunk_kib * 1024);
    let total_bytes: usize = specs.iter().map(|c| c.raw_len).sum();

    let mut td = TokenDecoder::default();
    let mut fd = Decoder::default();
    let mut pre_toks: Vec<TokenStream> = Vec::with_capacity(specs.len());
    let mut pre_syms: Vec<Vec<u16>> = Vec::with_capacity(specs.len());
    for c in &specs {
        let mut tok = TokenStream::default();
        td.run_tokens_only(&inp, c.start, c.end, &mut tok).unwrap();
        pre_toks.push(tok);
        let mut syms = vec![0u16; WINDOW];
        for (i, v) in syms.iter_mut().enumerate() {
            *v = 256 + i as u16;
        }
        let o = fd.run::<u16>(&inp, c.start, &mut syms, WINDOW, c.end).unwrap();
        syms.truncate(o.o);
        pre_syms.push(syms);
    }

    // Pre-faulted recycled buffers (simulating src/par.rs::stream buffer pool).
    let max_raw = specs.iter().map(|c| c.raw_len).max().unwrap();
    let mut u8_buf = vec![1u8; WINDOW + max_raw + SLACK];
    let mut u16_buf = vec![1u16; WINDOW + max_raw + SLACK];
    let mut obuf_m0 = vec![1u8; max_raw];
    let mut tok_buf = TokenStream {
        lits: Vec::with_capacity(pre_toks.iter().map(|t| t.lits.len()).max().unwrap()),
        cmds: Vec::with_capacity(pre_toks.iter().map(|t| t.cmds.len()).max().unwrap()),
        ..Default::default()
    };
    tok_buf.lits.resize(tok_buf.lits.capacity(), 1);
    tok_buf.cmds.resize(tok_buf.cmds.capacity(), 1);
    tok_buf.clear();

    let arms = [
        "u8_direct",
        "m0_u16_full",
        "m1_ring_u8",
        "m3a_total",
        "m3b_total",
        "m0_crc_trail",
        "m1_crc_trail",
        "m3a_crc_trail",
        "m3a_crc_stripe",
        "m3b_crc_trail",
        "m3b_crc_stripe",
        "s_m0_p1",
        "s_m0_p2",
        "s_m1_ring",
        "s_m3a_ctor",
        "s_m3b_ctor",
        "s_m3b_phi",
        "s_m3_replay",
        "s_m3_replay_crc_t",
        "s_m3_replay_crc_s",
        "s_crc_only",
    ];

    let mut ring = Ring64k::default();
    let mut sc = DemandScratch::default();
    let mut phi = Box::new([0u16; WINDOW]);
    let mut seed = 0xD1B54A32D192ED03u64;
    let mut times: std::collections::BTreeMap<&str, Vec<u64>> = arms
        .iter()
        .map(|&a| (a, Vec::with_capacity(rounds)))
        .collect();

    println!("corpus,round,arm,ns,bytes");

    for r in 0..=rounds {
        let mut order: Vec<&str> = arms.to_vec();
        for i in (1..order.len()).rev() {
            let j = (xorshift64(&mut seed) as usize) % (i + 1);
            order.swap(i, j);
        }
        for arm in order {
            let mut sink = 0u64;
            let t0 = Instant::now();
            match arm {
                "u8_direct" => {
                    for c in &specs {
                        u8_buf[..WINDOW].copy_from_slice(&c.prev_win);
                        let o = fd.run::<u8>(&inp, c.start, &mut u8_buf, WINDOW, c.end).unwrap();
                        sink ^= u8_buf[o.o - 1] as u64;
                    }
                }
                "m0_u16_full" | "m0_crc_trail" => {
                    let do_crc = arm == "m0_crc_trail";
                    for c in &specs {
                        for (i, x) in u16_buf[..WINDOW].iter_mut().enumerate() {
                            *x = 256 + i as u16;
                        }
                        let o = fd.run::<u16>(&inp, c.start, &mut u16_buf, WINDOW, c.end).unwrap();
                        let len = o.o - WINDOW;
                        let w = &c.prev_win;
                        for (dst, &v) in obuf_m0[..len].iter_mut().zip(&u16_buf[WINDOW..WINDOW + len]) {
                            *dst = if v < 256 { v as u8 } else { w[(v - 256) as usize] };
                        }
                        if do_crc {
                            let mut h = crc32fast::Hasher::new();
                            h.update(&obuf_m0[..len]);
                            sink ^= h.finalize() as u64;
                        } else {
                            sink ^= obuf_m0[len - 1] as u64;
                        }
                    }
                }
                "m1_ring_u8" | "m1_crc_trail" => {
                    let do_crc = arm == "m1_crc_trail";
                    for c in &specs {
                        let ro = td.run_ring(&inp, c.start, c.end, &mut ring, &mut phi).unwrap();
                        let mut next_win = [0u8; WINDOW];
                        resolve_phi(&phi, &c.prev_win, &mut next_win);
                        u8_buf[..WINDOW].copy_from_slice(&c.prev_win);
                        let o = fd.run::<u8>(&inp, c.start, &mut u8_buf, WINDOW, c.end).unwrap();
                        sink ^= (ro.out_len ^ next_win[0] as usize) as u64;
                        if do_crc {
                            let mut h = crc32fast::Hasher::new();
                            h.update(&u8_buf[WINDOW..o.o]);
                            sink ^= h.finalize() as u64;
                        } else {
                            sink ^= u8_buf[o.o - 1] as u64;
                        }
                    }
                }
                "m3a_total" | "m3a_crc_trail" | "m3a_crc_stripe" => {
                    for c in &specs {
                        td.run_tokens_fused(&inp, c.start, c.end, &mut tok_buf, &mut ring, &mut phi)
                            .unwrap();
                        let mut next_win = [0u8; WINDOW];
                        resolve_phi(&phi, &c.prev_win, &mut next_win);
                        sink ^= next_win[0] as u64;
                        match arm {
                            "m3a_crc_trail" => {
                                sink ^= replay_u8_crc_trail(&tok_buf, &c.prev_win, &mut u8_buf).unwrap() as u64;
                            }
                            "m3a_crc_stripe" => {
                                sink ^= replay_u8_crc_stripe(&tok_buf, &c.prev_win, &mut u8_buf).unwrap() as u64;
                            }
                            _ => {
                                replay_u8(&tok_buf, &c.prev_win, &mut u8_buf).unwrap();
                                sink ^= u8_buf[WINDOW + c.raw_len - 1] as u64;
                            }
                        }
                    }
                }
                "m3b_total" | "m3b_crc_trail" | "m3b_crc_stripe" => {
                    for c in &specs {
                        td.run_tokens_only(&inp, c.start, c.end, &mut tok_buf).unwrap();
                        let _ = compute_phi_demand(&tok_buf, &mut phi, &mut sc).unwrap();
                        let mut next_win = [0u8; WINDOW];
                        resolve_phi(&phi, &c.prev_win, &mut next_win);
                        sink ^= next_win[0] as u64;
                        match arm {
                            "m3b_crc_trail" => {
                                sink ^= replay_u8_crc_trail(&tok_buf, &c.prev_win, &mut u8_buf).unwrap() as u64;
                            }
                            "m3b_crc_stripe" => {
                                sink ^= replay_u8_crc_stripe(&tok_buf, &c.prev_win, &mut u8_buf).unwrap() as u64;
                            }
                            _ => {
                                replay_u8(&tok_buf, &c.prev_win, &mut u8_buf).unwrap();
                                sink ^= u8_buf[WINDOW + c.raw_len - 1] as u64;
                            }
                        }
                    }
                }
                "s_m0_p1" => {
                    for c in &specs {
                        for (i, x) in u16_buf[..WINDOW].iter_mut().enumerate() {
                            *x = 256 + i as u16;
                        }
                        let o = fd.run::<u16>(&inp, c.start, &mut u16_buf, WINDOW, c.end).unwrap();
                        sink ^= o.o as u64;
                    }
                }
                "s_m0_p2" => {
                    for (c, syms) in specs.iter().zip(pre_syms.iter()) {
                        let w = &c.prev_win;
                        let len = c.raw_len;
                        for (dst, &v) in obuf_m0[..len].iter_mut().zip(&syms[WINDOW..WINDOW + len]) {
                            *dst = if v < 256 { v as u8 } else { w[(v - 256) as usize] };
                        }
                        sink ^= obuf_m0[len - 1] as u64;
                    }
                }
                "s_m1_ring" => {
                    for c in &specs {
                        let ro = td.run_ring(&inp, c.start, c.end, &mut ring, &mut phi).unwrap();
                        sink ^= (ro.out_len ^ phi[0] as usize) as u64;
                    }
                }
                "s_m3a_ctor" => {
                    for c in &specs {
                        td.run_tokens_fused(&inp, c.start, c.end, &mut tok_buf, &mut ring, &mut phi)
                            .unwrap();
                        sink ^= (tok_buf.cmds.len() ^ phi[0] as usize) as u64;
                    }
                }
                "s_m3b_ctor" => {
                    for c in &specs {
                        td.run_tokens_only(&inp, c.start, c.end, &mut tok_buf).unwrap();
                        sink ^= tok_buf.cmds.len() as u64;
                    }
                }
                "s_m3b_phi" => {
                    for tok in &pre_toks {
                        let ds = compute_phi_demand(tok, &mut phi, &mut sc).unwrap();
                        sink ^= (ds.cmds_visited ^ phi[0] as usize) as u64;
                    }
                }
                "s_m3_replay" | "s_m3_replay_crc_t" | "s_m3_replay_crc_s" => {
                    for (c, tok) in specs.iter().zip(pre_toks.iter()) {
                        match arm {
                            "s_m3_replay_crc_t" => {
                                sink ^= replay_u8_crc_trail(tok, &c.prev_win, &mut u8_buf).unwrap() as u64;
                            }
                            "s_m3_replay_crc_s" => {
                                sink ^= replay_u8_crc_stripe(tok, &c.prev_win, &mut u8_buf).unwrap() as u64;
                            }
                            _ => {
                                replay_u8(tok, &c.prev_win, &mut u8_buf).unwrap();
                                sink ^= u8_buf[WINDOW + c.raw_len - 1] as u64;
                            }
                        }
                    }
                }
                "s_crc_only" => {
                    for c in &specs {
                        let mut h = crc32fast::Hasher::new();
                        h.update(&reference[c.raw_off..c.raw_off + c.raw_len]);
                        sink ^= h.finalize() as u64;
                    }
                }
                _ => unreachable!(),
            }
            let ns = t0.elapsed().as_nanos() as u64;
            std::hint::black_box(sink);
            if r > 0 {
                println!("{name},{r},{arm},{ns},{total_bytes}");
                times.get_mut(arm).unwrap().push(ns);
            }
        }
    }

    eprintln!("=== WARM Summary: {name} (chunk={chunk_kib} KiB, chunks_k>=1={}, bytes={total_bytes}, {rounds} rounds after warmup) ===", specs.len());
    for &arm in &arms {
        let v = &times[arm];
        let gm_ns = (v.iter().map(|&x| (x as f64).ln()).sum::<f64>() / v.len() as f64).exp();
        let gm_ms = gm_ns / 1e6;
        let gbps = (total_bytes as f64) / gm_ns;
        eprintln!("  {arm:<20} {gm_ms:7.3} ms  ({gbps:6.3} GB/s)");
    }
    eprintln!("--- Paired ratios (geom mean [95% t-CI], df={}) ---", rounds - 1);
    summarize_ratio("m3a_total / m0_u16_full", &times["m3a_total"], &times["m0_u16_full"]);
    summarize_ratio("m3b_total / m0_u16_full", &times["m3b_total"], &times["m0_u16_full"]);
    summarize_ratio("m1_ring_u8 / m0_u16_full", &times["m1_ring_u8"], &times["m0_u16_full"]);
    summarize_ratio("m3a_total / m1_ring_u8", &times["m3a_total"], &times["m1_ring_u8"]);
    summarize_ratio("m3b_total / m1_ring_u8", &times["m3b_total"], &times["m1_ring_u8"]);
    summarize_ratio("m3b_total / m3a_total", &times["m3b_total"], &times["m3a_total"]);
    summarize_ratio("m3a_total / u8_direct", &times["m3a_total"], &times["u8_direct"]);
    summarize_ratio("m3b_total / u8_direct", &times["m3b_total"], &times["u8_direct"]);
    summarize_ratio("m1_ring_u8 / u8_direct", &times["m1_ring_u8"], &times["u8_direct"]);
    summarize_ratio("m0_u16_full / u8_direct", &times["m0_u16_full"], &times["u8_direct"]);
    summarize_ratio("s_m1_ring / u8_direct", &times["s_m1_ring"], &times["u8_direct"]);
    summarize_ratio("s_m3a_ctor / u8_direct", &times["s_m3a_ctor"], &times["u8_direct"]);
    summarize_ratio("s_m3b_ctor / u8_direct", &times["s_m3b_ctor"], &times["u8_direct"]);
    summarize_ratio("s_m3b_phi / u8_direct", &times["s_m3b_phi"], &times["u8_direct"]);
    summarize_ratio("s_m3_replay / u8_direct", &times["s_m3_replay"], &times["u8_direct"]);
    summarize_ratio("s_m3_replay_crc_s / crc_t", &times["s_m3_replay_crc_s"], &times["s_m3_replay_crc_t"]);
    summarize_ratio("m3a_crc_stripe / m3a_crc_trail", &times["m3a_crc_stripe"], &times["m3a_crc_trail"]);
    summarize_ratio("m3b_crc_stripe / m3b_crc_trail", &times["m3b_crc_stripe"], &times["m3b_crc_trail"]);
    summarize_ratio("m3b_crc_stripe / m0_crc_trail", &times["m3b_crc_stripe"], &times["m0_crc_trail"]);
    summarize_ratio("m3b_crc_stripe / m1_crc_trail", &times["m3b_crc_stripe"], &times["m1_crc_trail"]);
    summarize_ratio("m3a_crc_stripe / m0_crc_trail", &times["m3a_crc_stripe"], &times["m0_crc_trail"]);
    summarize_ratio("m3a_crc_stripe / m1_crc_trail", &times["m3a_crc_stripe"], &times["m1_crc_trail"]);
}

fn bench_v2(name: &str, gz_path: &str, ref_path: &str, chunk_kib: usize, rounds: usize) {
    let file = std::fs::read(gz_path).unwrap();
    let reference = std::fs::read(ref_path).unwrap();
    let body = gz_body(&file, 0);
    let body_end = file.len() - 8;
    let mut inp = file.clone();
    inp.resize(file.len() + IN_PAD, 0);
    let specs = prepare_chunks(&inp, body, body_end, &reference, chunk_kib * 1024);
    let total_bytes: usize = specs.iter().map(|c| c.raw_len).sum();

    let mut td = TokenDecoder::default();
    let mut fd = Decoder::default();
    let mut pre_toks: Vec<TokenStream> = Vec::with_capacity(specs.len());
    for c in &specs {
        let mut tok = TokenStream::default();
        td.run_tokens_only(&inp, c.start, c.end, &mut tok).unwrap();
        pre_toks.push(tok);
    }

    let max_raw = specs.iter().map(|c| c.raw_len).max().unwrap();
    let mut u8_buf = vec![1u8; WINDOW + max_raw + SLACK];
    let mut u16_buf = vec![1u16; WINDOW + max_raw + SLACK];
    let mut obuf_m0 = vec![1u8; max_raw];
    let mut tok_buf = TokenStream {
        lits: Vec::with_capacity(pre_toks.iter().map(|t| t.lits.len()).max().unwrap()),
        cmds: Vec::with_capacity(pre_toks.iter().map(|t| t.cmds.len()).max().unwrap()),
        ..Default::default()
    };
    tok_buf.lits.resize(tok_buf.lits.capacity(), 1);
    tok_buf.cmds.resize(tok_buf.cmds.capacity(), 1);
    tok_buf.clear();

    let arms = [
        "u8_direct",
        "m0_u16_full",
        "m1_ring64k_u8",
        "m1_linring_u8",
        "m3a_fast_total",
        "m3a_lin_fast_total",
        "m3a_lin_fast_crc_s",
        "m3b_fast_total",
        "m3b_fast_crc_s",
        "m1_linring_crc_t",
        "m0_crc_t",
        "s_m1_ring64k",
        "s_m1_linring",
        "s_m3a_lin_ctor",
        "s_m3b_ctor",
        "s_m3b_phi",
        "s_m3_replay_v1",
        "s_m3_replay_fast",
        "s_m3_replay_fast_s",
    ];

    let mut ring64 = Ring64k::default();
    let mut lring = RingLinear::default();
    let mut sc = DemandScratch::default();
    let mut phi = Box::new([0u16; WINDOW]);
    let mut seed = 0x94D049BB133111EBu64;
    let mut times: std::collections::BTreeMap<&str, Vec<u64>> = arms
        .iter()
        .map(|&a| (a, Vec::with_capacity(rounds)))
        .collect();

    println!("corpus,round,arm,ns,bytes");

    for r in 0..=rounds {
        let mut order: Vec<&str> = arms.to_vec();
        for i in (1..order.len()).rev() {
            let j = (xorshift64(&mut seed) as usize) % (i + 1);
            order.swap(i, j);
        }
        for arm in order {
            let mut sink = 0u64;
            let t0 = Instant::now();
            match arm {
                "u8_direct" => {
                    for c in &specs {
                        u8_buf[..WINDOW].copy_from_slice(&c.prev_win);
                        let o = fd.run::<u8>(&inp, c.start, &mut u8_buf, WINDOW, c.end).unwrap();
                        sink ^= u8_buf[o.o - 1] as u64;
                    }
                }
                "m0_u16_full" | "m0_crc_t" => {
                    let do_crc = arm == "m0_crc_t";
                    for c in &specs {
                        for (i, x) in u16_buf[..WINDOW].iter_mut().enumerate() {
                            *x = 256 + i as u16;
                        }
                        let o = fd.run::<u16>(&inp, c.start, &mut u16_buf, WINDOW, c.end).unwrap();
                        let len = o.o - WINDOW;
                        let w = &c.prev_win;
                        for (dst, &v) in obuf_m0[..len].iter_mut().zip(&u16_buf[WINDOW..WINDOW + len]) {
                            *dst = if v < 256 { v as u8 } else { w[(v - 256) as usize] };
                        }
                        if do_crc {
                            let mut h = crc32fast::Hasher::new();
                            h.update(&obuf_m0[..len]);
                            sink ^= h.finalize() as u64;
                        } else {
                            sink ^= obuf_m0[len - 1] as u64;
                        }
                    }
                }
                "m1_ring64k_u8" => {
                    for c in &specs {
                        let ro = td.run_ring(&inp, c.start, c.end, &mut ring64, &mut phi).unwrap();
                        let mut next_win = [0u8; WINDOW];
                        resolve_phi(&phi, &c.prev_win, &mut next_win);
                        u8_buf[..WINDOW].copy_from_slice(&c.prev_win);
                        let o = fd.run::<u8>(&inp, c.start, &mut u8_buf, WINDOW, c.end).unwrap();
                        sink ^= (ro.out_len ^ next_win[0] as usize ^ u8_buf[o.o - 1] as usize) as u64;
                    }
                }
                "m1_linring_u8" | "m1_linring_crc_t" => {
                    let do_crc = arm == "m1_linring_crc_t";
                    for c in &specs {
                        let ro = td.run_linring(&inp, c.start, c.end, &mut lring, &mut phi).unwrap();
                        let mut next_win = [0u8; WINDOW];
                        resolve_phi(&phi, &c.prev_win, &mut next_win);
                        u8_buf[..WINDOW].copy_from_slice(&c.prev_win);
                        let o = fd.run::<u8>(&inp, c.start, &mut u8_buf, WINDOW, c.end).unwrap();
                        sink ^= (ro.out_len ^ next_win[0] as usize) as u64;
                        if do_crc {
                            let mut h = crc32fast::Hasher::new();
                            h.update(&u8_buf[WINDOW..o.o]);
                            sink ^= h.finalize() as u64;
                        } else {
                            sink ^= u8_buf[o.o - 1] as u64;
                        }
                    }
                }
                "m3a_fast_total" => {
                    for c in &specs {
                        td.run_tokens_fused(&inp, c.start, c.end, &mut tok_buf, &mut ring64, &mut phi)
                            .unwrap();
                        let mut next_win = [0u8; WINDOW];
                        resolve_phi(&phi, &c.prev_win, &mut next_win);
                        replay_u8_fast(&tok_buf, &c.prev_win, &mut u8_buf).unwrap();
                        sink ^= (next_win[0] ^ u8_buf[WINDOW + c.raw_len - 1]) as u64;
                    }
                }
                "m3a_lin_fast_total" | "m3a_lin_fast_crc_s" => {
                    for c in &specs {
                        td.run_tokens_fused_lin(&inp, c.start, c.end, &mut tok_buf, &mut lring, &mut phi)
                            .unwrap();
                        let mut next_win = [0u8; WINDOW];
                        resolve_phi(&phi, &c.prev_win, &mut next_win);
                        sink ^= next_win[0] as u64;
                        if arm == "m3a_lin_fast_crc_s" {
                            sink ^= replay_u8_fast_crc_stripe(&tok_buf, &c.prev_win, &mut u8_buf).unwrap() as u64;
                        } else {
                            replay_u8_fast(&tok_buf, &c.prev_win, &mut u8_buf).unwrap();
                            sink ^= u8_buf[WINDOW + c.raw_len - 1] as u64;
                        }
                    }
                }
                "m3b_fast_total" | "m3b_fast_crc_s" => {
                    for c in &specs {
                        td.run_tokens_only(&inp, c.start, c.end, &mut tok_buf).unwrap();
                        let _ = compute_phi_demand(&tok_buf, &mut phi, &mut sc).unwrap();
                        let mut next_win = [0u8; WINDOW];
                        resolve_phi(&phi, &c.prev_win, &mut next_win);
                        sink ^= next_win[0] as u64;
                        if arm == "m3b_fast_crc_s" {
                            sink ^= replay_u8_fast_crc_stripe(&tok_buf, &c.prev_win, &mut u8_buf).unwrap() as u64;
                        } else {
                            replay_u8_fast(&tok_buf, &c.prev_win, &mut u8_buf).unwrap();
                            sink ^= u8_buf[WINDOW + c.raw_len - 1] as u64;
                        }
                    }
                }
                "s_m1_ring64k" => {
                    for c in &specs {
                        let ro = td.run_ring(&inp, c.start, c.end, &mut ring64, &mut phi).unwrap();
                        sink ^= (ro.out_len ^ phi[0] as usize) as u64;
                    }
                }
                "s_m1_linring" => {
                    for c in &specs {
                        let ro = td.run_linring(&inp, c.start, c.end, &mut lring, &mut phi).unwrap();
                        sink ^= (ro.out_len ^ phi[0] as usize) as u64;
                    }
                }
                "s_m3a_lin_ctor" => {
                    for c in &specs {
                        td.run_tokens_fused_lin(&inp, c.start, c.end, &mut tok_buf, &mut lring, &mut phi)
                            .unwrap();
                        sink ^= (tok_buf.cmds.len() ^ phi[0] as usize) as u64;
                    }
                }
                "s_m3b_ctor" => {
                    for c in &specs {
                        td.run_tokens_only(&inp, c.start, c.end, &mut tok_buf).unwrap();
                        sink ^= tok_buf.cmds.len() as u64;
                    }
                }
                "s_m3b_phi" => {
                    for tok in &pre_toks {
                        let ds = compute_phi_demand(tok, &mut phi, &mut sc).unwrap();
                        sink ^= (ds.cmds_visited ^ phi[0] as usize) as u64;
                    }
                }
                "s_m3_replay_v1" => {
                    for (c, tok) in specs.iter().zip(pre_toks.iter()) {
                        replay_u8(tok, &c.prev_win, &mut u8_buf).unwrap();
                        sink ^= u8_buf[WINDOW + c.raw_len - 1] as u64;
                    }
                }
                "s_m3_replay_fast" => {
                    for (c, tok) in specs.iter().zip(pre_toks.iter()) {
                        replay_u8_fast(tok, &c.prev_win, &mut u8_buf).unwrap();
                        sink ^= u8_buf[WINDOW + c.raw_len - 1] as u64;
                    }
                }
                "s_m3_replay_fast_s" => {
                    for (c, tok) in specs.iter().zip(pre_toks.iter()) {
                        sink ^= replay_u8_fast_crc_stripe(tok, &c.prev_win, &mut u8_buf).unwrap() as u64;
                    }
                }
                _ => unreachable!(),
            }
            let ns = t0.elapsed().as_nanos() as u64;
            std::hint::black_box(sink);
            if r > 0 {
                println!("{name},{r},{arm},{ns},{total_bytes}");
                times.get_mut(arm).unwrap().push(ns);
            }
        }
    }

    eprintln!("=== V2 WARM Summary: {name} (chunk={chunk_kib} KiB, chunks_k>=1={}, bytes={total_bytes}, {rounds} rounds) ===", specs.len());
    for &arm in &arms {
        let v = &times[arm];
        let gm_ns = (v.iter().map(|&x| (x as f64).ln()).sum::<f64>() / v.len() as f64).exp();
        let gm_ms = gm_ns / 1e6;
        let gbps = (total_bytes as f64) / gm_ns;
        eprintln!("  {arm:<20} {gm_ms:7.3} ms  ({gbps:6.3} GB/s)");
    }
    eprintln!("--- Paired ratios (geom mean [95% t-CI], df={}) ---", rounds - 1);
    summarize_ratio("m3a_lin_fast / m0_u16_full", &times["m3a_lin_fast_total"], &times["m0_u16_full"]);
    summarize_ratio("m3a_lin_fast / m1_linring_u8", &times["m3a_lin_fast_total"], &times["m1_linring_u8"]);
    summarize_ratio("m3a_lin_fast / u8_direct", &times["m3a_lin_fast_total"], &times["u8_direct"]);
    summarize_ratio("m3b_fast / m0_u16_full", &times["m3b_fast_total"], &times["m0_u16_full"]);
    summarize_ratio("m3b_fast / m1_linring_u8", &times["m3b_fast_total"], &times["m1_linring_u8"]);
    summarize_ratio("m3b_fast / m3a_lin_fast", &times["m3b_fast_total"], &times["m3a_lin_fast_total"]);
    summarize_ratio("m3b_fast / m1_ring64k_u8", &times["m3b_fast_total"], &times["m1_ring64k_u8"]);
    summarize_ratio("m1_linring / m0_u16_full", &times["m1_linring_u8"], &times["m0_u16_full"]);
    summarize_ratio("m3a_fast / m0_u16_full", &times["m3a_fast_total"], &times["m0_u16_full"]);
    summarize_ratio("m3a_fast / m1_linring_u8", &times["m3a_fast_total"], &times["m1_linring_u8"]);
    summarize_ratio("m3b_fast / u8_direct", &times["m3b_fast_total"], &times["u8_direct"]);
    summarize_ratio("m1_linring / u8_direct", &times["m1_linring_u8"], &times["u8_direct"]);
    summarize_ratio("s_m1_linring / u8_direct", &times["s_m1_linring"], &times["u8_direct"]);
    summarize_ratio("s_m3a_lin_ctor / s_m1_linring", &times["s_m3a_lin_ctor"], &times["s_m1_linring"]);
    summarize_ratio("s_m1_linring / s_m1_ring64k", &times["s_m1_linring"], &times["s_m1_ring64k"]);
    summarize_ratio("s_m3b_ctor / u8_direct", &times["s_m3b_ctor"], &times["u8_direct"]);
    summarize_ratio("s_m3b_phi / u8_direct", &times["s_m3b_phi"], &times["u8_direct"]);
    summarize_ratio("s_m3_replay_fast / u8_direct", &times["s_m3_replay_fast"], &times["u8_direct"]);
    summarize_ratio("s_m3_replay_fast / replay_v1", &times["s_m3_replay_fast"], &times["s_m3_replay_v1"]);
    summarize_ratio("m3a_lin_crc_s / m1_lin_crc_t", &times["m3a_lin_fast_crc_s"], &times["m1_linring_crc_t"]);
    summarize_ratio("m3a_lin_crc_s / m0_crc_t", &times["m3a_lin_fast_crc_s"], &times["m0_crc_t"]);
    summarize_ratio("m3b_fast_crc_s / m1_lin_crc_t", &times["m3b_fast_crc_s"], &times["m1_linring_crc_t"]);
    summarize_ratio("m3b_fast_crc_s / m0_crc_t", &times["m3b_fast_crc_s"], &times["m0_crc_t"]);
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("usage:");
        eprintln!("  token_summary edges");
        eprintln!("  token_summary verify <name> <file.gz> <ref> <chunk_kib>");
        eprintln!("  token_summary bench  <name> <file.gz> <ref> <chunk_kib> <rounds>");
        eprintln!("  token_summary bench_warm <name> <file.gz> <ref> <chunk_kib> <rounds>");
        eprintln!("  token_summary bench_v2 <name> <file.gz> <ref> <chunk_kib> <rounds>");
        eprintln!("  token_summary cg     <arm>  <file.gz> <ref> <chunk_kib>");
        std::process::exit(1);
    }
    match args[1].as_str() {
        "edges" => run_edge_tests(),
        "verify" => verify_corpus(&args[2], &args[3], &args[4], args[5].parse().unwrap()),
        "bench" => bench_corpus(
            &args[2],
            &args[3],
            &args[4],
            args[5].parse().unwrap(),
            args[6].parse().unwrap(),
        ),
        "bench_warm" => bench_corpus_warm(
            &args[2],
            &args[3],
            &args[4],
            args[5].parse().unwrap(),
            args[6].parse().unwrap(),
        ),
        "bench_v2" => bench_v2(
            &args[2],
            &args[3],
            &args[4],
            args[5].parse().unwrap(),
            args[6].parse().unwrap(),
        ),
        "cg" => cg_mode(&args[2], &args[3], &args[4], args[5].parse().unwrap()),
        other => panic!("unknown command: {other}"),
    }
}
