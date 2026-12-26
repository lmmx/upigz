//! CLI harness for `w2_kernel_finder`: verification, spectest, paired A/B,
//! cachegrind targets, and structural diagnostics.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::Instant;
use w2_kernel_finder::fast::{self, SLACK};
use w2_kernel_finder::fast_bce::{self, Decoder as BceDecoder};
use w2_kernel_finder::fast_multilit::{DecoderMultiLit, MultiLitStats};
use w2_kernel_finder::lut_finder::{
    find_block_with_stored_fallback, lut_find_block, lut_find_block_nibble, Lut16, Lut16Nibble,
};
use w2_kernel_finder::m3_bce::{
    replay_u8_fast_bce, replay_u8_fast_old, M3Decoder, TokenStream,
};
use w2_kernel_finder::par;
use w2_kernel_finder::resolve_m0::{
    resolve_m0_branchless_1x, resolve_m0_branchless_8x, resolve_m0_branchless_8x_gp,
    resolve_m0_branchless_8x_mask, resolve_m0_branchless_8x_nocount,
    resolve_m0_branchless_strict, resolve_m0_fastskip_8x, resolve_m0_hoisted_guarded,
    resolve_m0_old,
};
use w2_kernel_finder::{gz_body_checked, pad_input, spec, suite_bce, WINDOW};

const CORPORA_DIR: &str = "/home/antigravity/upigz-corpora";

struct Corpus {
    name: &'static str,
    inp: Vec<u8>,
    body: usize,
    body_end: usize,
    raw: Vec<u8>,
    chunk_bytes: usize,
}

fn load_corpus(name: &'static str, gz_file: &str, raw_file: &str, chunk_kib: usize) -> Corpus {
    let file = std::fs::read(format!("{CORPORA_DIR}/{gz_file}")).expect("read gz");
    let body = gz_body_checked(&file, 0).expect("gzip header");
    let body_end = file.len() - 8;
    let raw = std::fs::read(format!("{CORPORA_DIR}/{raw_file}")).expect("read raw");
    let inp = pad_input(&file);
    Corpus {
        name,
        inp,
        body,
        body_end,
        raw,
        chunk_bytes: chunk_kib * 1024,
    }
}

fn make_stored_corpus(raw_bytes: usize, chunk_kib: usize) -> Corpus {
    let mut seed = 0xD1B54A32D192ED03u64;
    let mut raw = Vec::with_capacity(raw_bytes);
    for _ in 0..raw_bytes {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        raw.push(seed as u8);
    }
    // Level 0 produces incompressible stored blocks (65535 B each, BTYPE=0).
    let comp = miniz_oxide::deflate::compress_to_vec(&raw, 0);
    let inp = pad_input(&comp);
    let body_end = comp.len();
    Corpus {
        name: "stored_4m",
        inp,
        body: 0,
        body_end,
        raw,
        chunk_bytes: chunk_kib * 1024,
    }
}

struct ChunkData {
    start: u64,
    end: u64,
    raw_off: usize,
    raw_len: usize,
    prev_win: [u8; WINDOW],
    sym_u16: Vec<u16>, // length = raw_len (no leading WINDOW)
    tok: TokenStream,
}

fn find_chunk_starts(c: &Corpus) -> Vec<u64> {
    let n = ((c.body_end - c.body) + c.chunk_bytes - 1) / c.chunk_bytes;
    let mut s = vec![c.body as u64 * 8];
    let mut d = fast::Decoder::default();
    for k in 1..n {
        let from = (c.body + k * c.chunk_bytes) as u64 * 8;
        let to = ((c.body + (k + 1) * c.chunk_bytes).min(c.body_end)) as u64 * 8;
        if let Some(bp) = par::find_block(&mut d, &c.inp, from, to) {
            s.push(bp);
        }
    }
    s.push(u64::MAX);
    s
}

fn prepare_chunks(c: &Corpus) -> Vec<ChunkData> {
    let starts = find_chunk_starts(c);
    let n = starts.len() - 1;
    let mut d = fast::Decoder::default();
    let mut m3 = M3Decoder::default();
    let mut off = 0usize;
    let mut prev_win = [0u8; WINDOW];
    let mut sym_buf: Vec<u16> = Vec::new();
    let mut byte_buf: Vec<u8> = Vec::new();
    let mut out = Vec::new();

    for k in 0..n {
        let s0 = starts[k];
        let s1 = starts[k + 1];
        if k == 0 {
            byte_buf.clear();
            let o = d.run::<u8>(&c.inp, s0, &mut byte_buf, 0, s1).unwrap();
            assert_eq!(&byte_buf[..o.o], &c.raw[off..off + o.o]);
            if o.o >= WINDOW {
                prev_win.copy_from_slice(&byte_buf[o.o - WINDOW..o.o]);
            } else {
                prev_win.fill(0);
                prev_win[WINDOW - o.o..].copy_from_slice(&byte_buf[..o.o]);
            }
            off += o.o;
        } else {
            sym_buf.clear();
            sym_buf.resize(WINDOW, 0);
            for (i, v) in sym_buf[..WINDOW].iter_mut().enumerate() {
                *v = 256 + i as u16;
            }
            let o = d.run::<u16>(&c.inp, s0, &mut sym_buf, WINDOW, s1).unwrap();
            if k + 1 < n {
                assert_eq!(o.end_bitpos, s1, "chaining miss chunk {k} in {}", c.name);
            } else {
                assert!(o.finished, "last chunk not finished in {}", c.name);
            }
            let len = o.o - WINDOW;
            let syms = sym_buf[WINDOW..WINDOW + len].to_vec();
            let mut resolved = vec![0u8; len];
            resolve_m0_branchless_8x(&syms, &prev_win, &mut resolved);
            assert_eq!(resolved.as_slice(), &c.raw[off..off + len]);

            let mut tok = TokenStream::default();
            m3.run_tokens_only_bce(&c.inp, s0, &mut tok, s1).unwrap();
            assert_eq!(tok.out_len, len);

            let mut next_win = [0u8; WINDOW];
            next_win.copy_from_slice(&resolved[len - WINDOW..len]);
            out.push(ChunkData {
                start: s0,
                end: s1,
                raw_off: off,
                raw_len: len,
                prev_win,
                sym_u16: syms,
                tok,
            });
            prev_win = next_win;
            off += len;
        }
    }
    assert_eq!(off, c.raw.len(), "length mismatch on {}", c.name);
    out
}

// ---- Deterministic PRNG & Stats ----

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn shuffle<T>(&mut self, s: &mut [T]) {
        for i in (1..s.len()).rev() {
            let j = (self.next() as usize) % (i + 1);
            s.swap(i, j);
        }
    }
}

fn median(vals: &[f64]) -> f64 {
    let mut v = vals.to_vec();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    if v.len() % 2 == 1 {
        v[v.len() / 2]
    } else {
        0.5 * (v[v.len() / 2 - 1] + v[v.len() / 2])
    }
}

/// Geometric mean & two-sided 95% t-CI (`df=10`, `t=2.228`) of `num / den`.
fn paired_ratio_ci(num: &[f64], den: &[f64]) -> (f64, f64, f64) {
    assert_eq!(num.len(), den.len());
    let n = num.len() as f64;
    let logs: Vec<f64> = num.iter().zip(den).map(|(a, b)| (a / b).ln()).collect();
    let mean = logs.iter().sum::<f64>() / n;
    let var = logs.iter().map(|x| (x - mean) * (x - mean)).sum::<f64>() / (n - 1.0);
    let se = (var / n).sqrt();
    let t = match num.len() {
        11 => 2.228,
        15 => 2.145,
        _ => 2.228,
    };
    (mean.exp(), (mean - t * se).exp(), (mean + t * se).exp())
}

fn run_paired_ab<F>(
    suite_name: &str,
    corpus_name: &str,
    bytes: usize,
    rounds: usize,
    arms: &[&str],
    mut run_arm: F,
) -> Vec<Vec<f64>>
where
    F: FnMut(usize) -> f64,
{
    let n_arms = arms.len();
    let mut times: Vec<Vec<f64>> = vec![Vec::with_capacity(rounds); n_arms];
    let mut order: Vec<usize> = (0..n_arms).collect();
    let mut rng = Rng(0xA5A5_1234_5678_9E37 ^ (bytes as u64));

    for r in 0..=rounds {
        rng.shuffle(&mut order);
        for &idx in &order {
            let ms = run_arm(idx);
            if r > 0 {
                times[idx].push(ms);
            }
        }
    }

    println!("=== {suite_name} | {corpus_name} ({bytes} B, {rounds} rounds, round 0 dropped) ===");
    println!("{:<28} {:>10} {:>10}", "arm", "med_ms", "GB/s");
    for (i, &name) in arms.iter().enumerate() {
        let m = median(&times[i]);
        let gbs = (bytes as f64) / (m * 1e6);
        println!("{:<28} {:>10.3} {:>10.3}", name, m, gbs);
    }
    println!("--- paired ratios (num / den, GM [95% CI]) ---");
    for i in 1..n_arms {
        let (gm, lo, hi) = paired_ratio_ci(&times[i], &times[0]);
        println!(
            "  {:<24} / {:<20}: {:.4} [{:.4}, {:.4}]",
            arms[i], arms[0], gm, lo, hi
        );
    }
    // Emit raw CSV lines for archiving.
    for r in 0..rounds {
        for (i, &name) in arms.iter().enumerate() {
            println!("CSV,{suite_name},{corpus_name},{r},{name},{:.6},{bytes}", times[i][r]);
        }
    }
    times
}

// ---- Subcommand: verify ----

fn cmd_verify() {
    println!("--- 1. Adversarial suite (545 checks) on fast_bce ---");
    let results = suite_bce::run_all();
    let mut pass = 0usize;
    let mut fail = 0usize;
    let mut panic = 0usize;
    let mut gap = 0usize;
    for r in &results {
        match r.outcome {
            suite_bce::Outcome::Pass => pass += 1,
            suite_bce::Outcome::Fail => {
                fail += 1;
                println!("  FAIL: {} {} {}", r.id, r.target, r.detail);
            }
            suite_bce::Outcome::Panic => {
                panic += 1;
                println!("  PANIC: {} {} {}", r.id, r.target, r.detail);
            }
            suite_bce::Outcome::KnownGap => {
                gap += 1;
                println!("  KNOWN_GAP: {} {} {}", r.id, r.target, r.detail);
            }
        }
    }
    println!(
        "ADVERSARIAL_FAST_BCE total={} pass={} fail={} panic={} known_gap={}",
        results.len(),
        pass,
        fail,
        panic,
        gap
    );
    assert_eq!(fail, 0, "adversarial failures in fast_bce");
    assert_eq!(panic, 0, "adversarial panics in fast_bce (limit<=322 bug must be fixed!)");

    println!("\n--- 2. Explicit limit <= 322 regression test ---");
    // Build a dynamic block with single-symbol incomplete distance tree (4-byte output)
    // plus longer small streams up to 350 bytes.
    for target_len in [0usize, 1, 2, 3, 4, 16, 64, 100, 320, 321, 322, 323, 324, 350, 512] {
        let mut raw = vec![b'A'; target_len];
        for (i, b) in raw.iter_mut().enumerate() {
            if i % 7 == 0 {
                *b = b'B';
            }
        }
        let comp = miniz_oxide::deflate::compress_to_vec(&raw, 6);
        let inp = pad_input(&comp);

        let mut d_bce = BceDecoder::default();
        let mut out_bce = vec![0u8; target_len + SLACK];
        let (n1, _) = d_bce.decode(&inp, 0, &mut out_bce, target_len).unwrap();
        assert_eq!(&out_bce[..n1], &raw[..]);

        // Also test exact limit with 0 slack for fast_bce!
        let mut out_zero_slack = vec![0u8; target_len];
        let (n1b, _) = d_bce
            .decode(&inp, 0, &mut out_zero_slack, target_len)
            .unwrap();
        assert_eq!(&out_zero_slack[..n1b], &raw[..]);

        let mut d_ml = DecoderMultiLit::new(true);
        let mut out_ml = vec![0u8; target_len + SLACK];
        let (n2, _) = d_ml.decode(&inp, 0, &mut out_ml, target_len).unwrap();
        assert_eq!(&out_ml[..n2], &raw[..]);

        // Tight limit (target_len - 1) must cleanly return Err("output overrun"), never panic!
        if target_len > 0 {
            let mut out_tight = vec![0u8; target_len + SLACK];
            let err1 = d_bce.decode(&inp, 0, &mut out_tight, target_len - 1);
            assert!(err1.is_err(), "expected Err on tight limit {}", target_len - 1);
            let err2 = d_ml.decode(&inp, 0, &mut out_tight, target_len - 1);
            assert!(err2.is_err(), "expected Err on tight limit (ml) {}", target_len - 1);
        }
    }
    println!("LIMIT_LE_322_REGRESSION PASS (15 lengths, 0/16 slack, tight-limit Err checks)");

    println!("\n--- 3. Exactness across wd-64, source, binary (all kernels + MultiLitStats) ---");
    for (name, gz, raw_f, ckib) in [
        ("wd-64", "wd-64.json.gz", "wd-64.json", 1024),
        ("source", "source.tar.gz", "source.tar", 64),
        ("binary", "binary.tar.gz", "binary.tar", 256),
    ] {
        let c = load_corpus(name, gz, raw_f, ckib);
        let mut out = vec![0u8; c.raw.len() + SLACK];

        // fast_bce decode
        let mut db = BceDecoder::default();
        let (n, _) = db.decode(&c.inp, c.body, &mut out, c.raw.len()).unwrap();
        assert_eq!(&out[..n], &c.raw[..], "fast_bce mismatch on {name}");

        // fast_optbuild decode
        let mut do_b = DecoderMultiLit::new(false);
        let (n, _) = do_b.decode(&c.inp, c.body, &mut out, c.raw.len()).unwrap();
        assert_eq!(&out[..n], &c.raw[..], "fast_optbuild mismatch on {name}");

        // fast_multilit decode + stats
        let mut dm = DecoderMultiLit::new_with_stats(true);
        let (n, _) = dm.decode(&c.inp, c.body, &mut out, c.raw.len()).unwrap();
        assert_eq!(&out[..n], &c.raw[..], "fast_multilit mismatch on {name}");
        let st = dm.stats.as_ref().unwrap();
        let lit_total = st.lit1_hits + 2 * st.lit2_hits;
        let lit2_pct = if lit_total > 0 {
            (2.0 * st.lit2_hits as f64 / lit_total as f64) * 100.0
        } else {
            0.0
        };
        println!(
            "  {name}: fast_bce/optbuild/multilit EXACT ({} B) | blocks={} promoted={} skipped={} avg_slots={:.1} lit2_hits={} lit1_hits={} lit2_byte_frac={:.1}% sub_hits={} match_hits={}",
            c.raw.len(),
            st.blocks,
            st.promoted_blocks,
            st.skipped_blocks,
            if st.promoted_blocks > 0 { st.promoted_slots as f64 / st.promoted_blocks as f64 } else { 0.0 },
            st.lit2_hits,
            st.lit1_hits,
            lit2_pct,
            st.sub_hits,
            st.match_hits
        );

        // Chunks: resolve_m0 variants + u16 BCE + u16 multilit + m3_bce + replay_u8_fast_bce
        let chunks = prepare_chunks(&c);
        let mut m3_d = M3Decoder::default();
        let mut tok_old = TokenStream::default();
        let mut tok_bce = TokenStream::default();
        for (i, ch) in chunks.iter().enumerate() {
            let mut r_old = vec![0u8; ch.raw_len];
            let mut r_1x = vec![0u8; ch.raw_len];
            let mut r_8x = vec![0u8; ch.raw_len];
            let mut r_mk = vec![0u8; ch.raw_len];
            let mut r_nc = vec![0u8; ch.raw_len];
            let mut r_st = vec![0u8; ch.raw_len];

            let m_old = resolve_m0_old(&ch.sym_u16, &ch.prev_win, &mut r_old);
            let m_1x = resolve_m0_branchless_1x(&ch.sym_u16, &ch.prev_win, &mut r_1x);
            let m_8x = resolve_m0_branchless_8x(&ch.sym_u16, &ch.prev_win, &mut r_8x);
            let m_mk = resolve_m0_branchless_8x_mask(&ch.sym_u16, &ch.prev_win, &mut r_mk);
            resolve_m0_branchless_8x_nocount(&ch.sym_u16, &ch.prev_win, &mut r_nc);
            let m_st = resolve_m0_branchless_strict(&ch.sym_u16, &ch.prev_win, &mut r_st).unwrap();

            let mut r_gp = vec![0u8; ch.raw_len];
            let mut r_fs = vec![0u8; ch.raw_len];
            let mut r_hg = vec![0u8; ch.raw_len];
            let m_gp = resolve_m0_branchless_8x_gp(&ch.sym_u16, &ch.prev_win, &mut r_gp);
            let m_fs = resolve_m0_fastskip_8x(&ch.sym_u16, &ch.prev_win, &mut r_fs);
            let m_hg = resolve_m0_hoisted_guarded(&ch.sym_u16, &ch.prev_win, &mut r_hg);

            let want = &c.raw[ch.raw_off..ch.raw_off + ch.raw_len];
            assert_eq!(m_old, m_1x);
            assert_eq!(m_old, m_8x);
            assert_eq!(m_old, m_mk);
            assert_eq!(m_old, m_st);
            assert_eq!(m_old, m_gp);
            assert_eq!(m_old, m_fs);
            assert_eq!(m_old, m_hg);
            assert_eq!(r_old.as_slice(), want);
            assert_eq!(r_1x.as_slice(), want);
            assert_eq!(r_8x.as_slice(), want);
            assert_eq!(r_mk.as_slice(), want);
            assert_eq!(r_nc.as_slice(), want);
            assert_eq!(r_st.as_slice(), want);
            assert_eq!(r_gp.as_slice(), want);
            assert_eq!(r_fs.as_slice(), want);
            assert_eq!(r_hg.as_slice(), want);

            // u16 BCE & MultiLit
            let mut sym_b: Vec<u16> = (0..WINDOW as u16).map(|j| 256 + j).collect();
            let ob = db.run::<u16>(&c.inp, ch.start, &mut sym_b, WINDOW, ch.end).unwrap();
            assert_eq!(&sym_b[WINDOW..ob.o], ch.sym_u16.as_slice(), "u16_bce mismatch {name} ch{i}");
            let mut sym_m: Vec<u16> = (0..WINDOW as u16).map(|j| 256 + j).collect();
            let om = dm.run::<u16>(&c.inp, ch.start, &mut sym_m, WINDOW, ch.end).unwrap();
            assert_eq!(&sym_m[WINDOW..om.o], ch.sym_u16.as_slice(), "u16_ml mismatch {name} ch{i}");

            // m3_ctor_old vs m3_ctor_bce + replay_old vs replay_bce
            m3_d.run_tokens_only_old(&c.inp, ch.start, &mut tok_old, ch.end).unwrap();
            m3_d.run_tokens_only_bce(&c.inp, ch.start, &mut tok_bce, ch.end).unwrap();
            assert_eq!(tok_old.lits, tok_bce.lits, "m3 lits mismatch {name} ch{i}");
            assert_eq!(tok_old.cmds, tok_bce.cmds, "m3 cmds mismatch {name} ch{i}");
            assert_eq!(tok_old.out_len, tok_bce.out_len);

            let mut rep_old = vec![0u8; WINDOW + ch.raw_len + SLACK];
            let mut rep_bce = vec![0u8; WINDOW + ch.raw_len + SLACK];
            replay_u8_fast_old(&tok_bce, &ch.prev_win, &mut rep_old).unwrap();
            replay_u8_fast_bce(&tok_bce, &ch.prev_win, &mut rep_bce).unwrap();
            assert_eq!(&rep_old[WINDOW..WINDOW + ch.raw_len], want);
            assert_eq!(&rep_bce[WINDOW..WINDOW + ch.raw_len], want);
        }
        println!("  {name}: chunks={} M0/u16_bce/u16_ml/m3_ctor/replay EXACT", chunks.len());
    }

    // Strict marker OOB check
    let bad_sym = [0u16, 1, 256, 256 + WINDOW as u16, 4, 5, 6, 7];
    let zero_w = [0u8; WINDOW];
    let mut bad_out = [0u8; 8];
    assert!(resolve_m0_branchless_strict(&bad_sym, &zero_w, &mut bad_out).is_err());
    println!("RESOLVE_M0_STRICT_OOB_CHECK PASS");

    println!("\n--- 4. LUT Finder Exactness (dynamic + stored-only fallback) ---");
    let lut = Lut16::new();
    let lut_nib = Lut16Nibble::new();
    let mut d_ref = fast::Decoder::default();
    let mut d_lut = fast::Decoder::default();
    let mut d_nib = fast::Decoder::default();

    for (name, gz, raw_f, ckib) in [
        ("wd-256", "wd-256.json.gz", "wd-256.json", 1024),
        ("binary", "binary.tar.gz", "binary.tar", 256),
        ("source", "source.tar.gz", "source.tar", 64),
    ] {
        let c = load_corpus(name, gz, raw_f, ckib);
        let n = ((c.body_end - c.body) + c.chunk_bytes - 1) / c.chunk_bytes;
        let mut hits = 0usize;
        for k in 1..n {
            let from = (c.body + k * c.chunk_bytes) as u64 * 8;
            let to = ((c.body + (k + 1) * c.chunk_bytes).min(c.body_end)) as u64 * 8;
            let r_ref = par::find_block(&mut d_ref, &c.inp, from, to);
            let r_lut = lut_find_block(&lut, &mut d_lut, &c.inp, from, to);
            let r_nib = lut_find_block_nibble(&lut_nib, &mut d_nib, &c.inp, from, to);
            assert_eq!(r_ref, r_lut, "lut16 mismatch on {name} span {k}");
            assert_eq!(r_ref, r_nib, "lut16_nib mismatch on {name} span {k}");
            if r_ref.is_some() {
                hits += 1;
            }
        }
        // Also test unaligned odd bit boundaries [from+1..from+10000]
        for off in [1u64, 3, 5, 7, 13] {
            let from = c.body as u64 * 8 + off;
            let to = (from + 80_000).min(c.body_end as u64 * 8);
            assert_eq!(
                par::find_block(&mut d_ref, &c.inp, from, to),
                lut_find_block(&lut, &mut d_lut, &c.inp, from, to)
            );
            assert_eq!(
                par::find_block(&mut d_ref, &c.inp, from, to),
                lut_find_block_nibble(&lut_nib, &mut d_nib, &c.inp, from, to)
            );
        }
        println!("  {name}: spans={} hits={} 0 false-accepts, 0 missed chunks", n - 1, hits);
    }

    // Stored-only synthetic stream (4 MiB incompressible)
    let stored_c = make_stored_corpus(4 * 1024 * 1024, 256);
    let n_st = ((stored_c.body_end - stored_c.body) + stored_c.chunk_bytes - 1) / stored_c.chunk_bytes;
    let mut starts_st = vec![0u64];
    for k in 1..n_st {
        let from = (stored_c.body + k * stored_c.chunk_bytes) as u64 * 8;
        let to = ((stored_c.body + (k + 1) * stored_c.chunk_bytes).min(stored_c.body_end)) as u64 * 8;
        let dyn_hit = par::find_block(&mut d_ref, &stored_c.inp, from, to);
        assert!(dyn_hit.is_none(), "unexpected dynamic hit in stored-only stream");
        let fb = find_block_with_stored_fallback(&lut, &mut d_lut, &stored_c.inp, from, to, stored_c.body_end);
        if let Some(bp) = fb {
            assert_eq!(bp % 8, 0, "miniz_oxide level 0 stored blocks are byte-aligned (span {k})");
            starts_st.push(bp);
        } else if (to - from) >= 65_540 * 8 {
            panic!("stored fallback missed legal stored block in full span {k} [{}, {})", from / 8, to / 8);
        }
    }
    starts_st.push(u64::MAX);
    // Verify exact chaining & decoding of ALL stored chunks!
    let mut db = BceDecoder::default();
    let mut full = Vec::with_capacity(stored_c.raw.len());
    for k in 0..starts_st.len() - 1 {
        let mut buf = Vec::new();
        let o = db.run::<u8>(&stored_c.inp, starts_st[k], &mut buf, 0, starts_st[k + 1]).unwrap();
        if k + 2 < starts_st.len() {
            assert_eq!(o.end_bitpos, starts_st[k + 1], "stored chunk {k} chaining miss");
        } else {
            assert!(o.finished, "last stored chunk did not finish");
        }
        full.extend_from_slice(&buf[..o.o]);
    }
    assert_eq!(full, stored_c.raw, "stored fallback decoded output mismatch");
    println!(
        "  stored_4m: chunks={} ALL chained & byte-exact (4,194,304 B)",
        starts_st.len() - 1
    );
}

// ---- Subcommand: spectest ----

fn cmd_spectest(cases: usize) {
    let mut seed = 0x9E3779B97F4A7C15u64;
    let mut rnd = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let (mut checked, mut short_hist) = (0usize, 0usize);
    let mut sp = spec::Spec::default();
    let mut db = BceDecoder::default();
    let mut dm = DecoderMultiLit::new(true);
    let mut m3 = M3Decoder::default();
    let mut tok = TokenStream::default();

    for case in 0..cases {
        let n = 1 + (rnd() % 300_000) as usize;
        let kind = rnd() % 4;
        let alpha = 2 + rnd() % 40;
        let mut data = Vec::with_capacity(n);
        while data.len() < n {
            match kind {
                0 => data.push(rnd() as u8),
                1 => data.push(b'a' + (rnd() % alpha) as u8),
                2 => {
                    let b = rnd() as u8;
                    let r = 1 + rnd() % 300;
                    for _ in 0..r {
                        data.push(b);
                    }
                }
                _ => {
                    let p = 1 + (rnd() % 12) as usize;
                    let start = data.len().saturating_sub((rnd() % 40000) as usize);
                    let r = 3 + (rnd() % 500) as usize;
                    if data.len() > p && rnd() % 2 == 0 {
                        for _ in 0..r {
                            let v = data[data.len() - p];
                            data.push(v);
                        }
                    } else if start < data.len() {
                        for i in 0..r {
                            let v = data[start + i % (data.len() - start)];
                            data.push(v);
                        }
                    } else {
                        data.push(rnd() as u8);
                    }
                }
            }
        }
        data.truncate(n);
        let level = (rnd() % 11) as u8;
        let comp = miniz_oxide::deflate::compress_to_vec(&data, level);
        let inp = pad_input(&comp);

        let full = sp.run(&inp, 0, usize::MAX, u64::MAX).unwrap();
        assert!(full.out[spec::WINDOW..]
            .iter()
            .zip(&data)
            .all(|(&x, &y)| x == y as u16));

        // Verify fast_bce::decode and fast_multilit::decode on full stream (incl. small streams!)
        let mut out_b = vec![0u8; data.len() + SLACK];
        let (nb, _) = db.decode(&inp, 0, &mut out_b, data.len()).unwrap();
        assert_eq!(&out_b[..nb], &data[..], "case {case} fast_bce::decode");
        let mut out_m = vec![0u8; data.len() + SLACK];
        let (nm, _) = dm.decode(&inp, 0, &mut out_m, data.len()).unwrap();
        assert_eq!(&out_m[..nm], &data[..], "case {case} fast_multilit::decode");

        for &(bp, outpos) in &full.blocks {
            let mut prev_win = [0u8; WINDOW];
            let avail = outpos.min(WINDOW);
            prev_win[WINDOW - avail..].copy_from_slice(&data[outpos - avail..outpos]);

            // fast_bce::<u16> + resolve_m0_branchless_8x
            let mut buf_b: Vec<u16> = (0..WINDOW as u16).map(|i| 256 + i).collect();
            let ob = db.run::<u16>(&inp, bp, &mut buf_b, WINDOW, u64::MAX).unwrap();
            assert!(ob.finished);
            let syms_b = &buf_b[WINDOW..ob.o];
            let mut res_b = vec![0u8; syms_b.len()];
            resolve_m0_branchless_8x(syms_b, &prev_win, &mut res_b);
            assert_eq!(res_b.as_slice(), &data[outpos..], "case {case} bce+m0 @{bp}");

            // fast_multilit::<u16> + resolve_m0_branchless_strict
            let mut buf_m: Vec<u16> = (0..WINDOW as u16).map(|i| 256 + i).collect();
            let om = dm.run::<u16>(&inp, bp, &mut buf_m, WINDOW, u64::MAX).unwrap();
            assert!(om.finished);
            let syms_m = &buf_m[WINDOW..om.o];
            let mut res_m = vec![0u8; syms_m.len()];
            resolve_m0_branchless_strict(syms_m, &prev_win, &mut res_m).unwrap();
            assert_eq!(res_m.as_slice(), &data[outpos..], "case {case} ml+m0 @{bp}");

            // m3_bce + replay_u8_fast_bce
            m3.run_tokens_only_bce(&inp, bp, &mut tok, u64::MAX).unwrap();
            assert!(tok.finished);
            let mut rep = vec![0u8; WINDOW + tok.out_len + SLACK];
            replay_u8_fast_bce(&tok, &prev_win, &mut rep).unwrap();
            assert_eq!(
                &rep[WINDOW..WINDOW + tok.out_len],
                &data[outpos..],
                "case {case} m3_bce+replay @{bp}"
            );

            // Also verify no marker references absent history when outpos < WINDOW
            if outpos < WINDOW {
                for &v in syms_b {
                    if v >= 256 {
                        let back = WINDOW - (v - 256) as usize;
                        assert!(back <= outpos, "case {case} absent history marker @{bp}");
                    }
                }
                short_hist += 1;
            }
            checked += 1;
        }
    }
    println!(
        "spectest: {cases} streams, {checked} block starts checked (fast_bce, fast_multilit, resolve_m0_8x/strict, m3_bce+replay), {short_hist} with history < 32 KiB; NO COUNTEREXAMPLE"
    );
}

// ---- Subcommand: bench_m0 ----

fn cmd_bench_m0() {
    let arms = [
        "resolve_m0_old",
        "resolve_m0_1x",
        "resolve_m0_8x",
        "resolve_m0_8x_gp",
        "resolve_m0_fastskip_8x",
        "resolve_m0_hoisted_guarded",
        "resolve_m0_8x_nocount",
        "resolve_m0_strict",
    ];
    for (name, gz, raw_f, ckib) in [
        ("wd-64", "wd-64.json.gz", "wd-64.json", 1024),
        ("source", "source.tar.gz", "source.tar", 64),
        ("binary", "binary.tar.gz", "binary.tar", 256),
    ] {
        let c = load_corpus(name, gz, raw_f, ckib);
        let chunks = prepare_chunks(&c);
        let total_bytes: usize = chunks.iter().map(|ch| ch.raw_len).sum();
        let max_len = chunks.iter().map(|ch| ch.raw_len).max().unwrap();
        let mut out = vec![0u8; max_len];
        let mut black_box = 0usize;

        run_paired_ab("bench_m0", name, total_bytes, 11, &arms, |idx| {
            let t0 = Instant::now();
            let mut m = 0usize;
            for ch in &chunks {
                match idx {
                    0 => m += resolve_m0_old(&ch.sym_u16, &ch.prev_win, &mut out),
                    1 => m += resolve_m0_branchless_1x(&ch.sym_u16, &ch.prev_win, &mut out),
                    2 => m += resolve_m0_branchless_8x(&ch.sym_u16, &ch.prev_win, &mut out),
                    3 => m += resolve_m0_branchless_8x_gp(&ch.sym_u16, &ch.prev_win, &mut out),
                    4 => m += resolve_m0_fastskip_8x(&ch.sym_u16, &ch.prev_win, &mut out),
                    5 => m += resolve_m0_hoisted_guarded(&ch.sym_u16, &ch.prev_win, &mut out),
                    6 => {
                        resolve_m0_branchless_8x_nocount(&ch.sym_u16, &ch.prev_win, &mut out);
                        m += out[0] as usize;
                    }
                    _ => m += resolve_m0_branchless_strict(&ch.sym_u16, &ch.prev_win, &mut out).unwrap(),
                }
            }
            black_box ^= m;
            t0.elapsed().as_secs_f64() * 1e3
        });
        std::hint::black_box(black_box);
    }
}

// ---- Subcommand: bench_bce ----

fn cmd_bench_bce() {
    let feature = if cfg!(feature = "unchecked") {
        "unchecked"
    } else {
        "safe"
    };
    for (name, gz, raw_f, ckib) in [
        ("wd-64", "wd-64.json.gz", "wd-64.json", 1024),
        ("source", "source.tar.gz", "source.tar", 64),
        ("binary", "binary.tar.gz", "binary.tar", 256),
    ] {
        let c = load_corpus(name, gz, raw_f, ckib);
        let mut out = vec![0u8; c.raw.len() + SLACK];
        // Pre-fault output buffer (warm compute comparison).
        out.fill(0);
        let mut d_ctrl = fast::Decoder::default();
        let mut d_bce = BceDecoder::default();

        run_paired_ab(
            &format!("bench_bce_u8_{feature}"),
            name,
            c.raw.len(),
            11,
            &["u8_ctrl", "u8_bce"],
            |idx| {
                let t0 = Instant::now();
                let (n, _) = if idx == 0 {
                    d_ctrl.decode(&c.inp, c.body, &mut out, c.raw.len()).unwrap()
                } else {
                    d_bce.decode(&c.inp, c.body, &mut out, c.raw.len()).unwrap()
                };
                std::hint::black_box(n);
                t0.elapsed().as_secs_f64() * 1e3
            },
        );

        let chunks = prepare_chunks(&c);
        let chunk_bytes: usize = chunks.iter().map(|ch| ch.raw_len).sum();
        let max_len = chunks.iter().map(|ch| ch.raw_len).max().unwrap();
        let mut sym_buf = vec![0u16; WINDOW + max_len + SLACK];
        sym_buf.fill(0);
        run_paired_ab(
            &format!("bench_bce_u16_{feature}"),
            name,
            chunk_bytes,
            11,
            &["u16_ctrl", "u16_bce"],
            |idx| {
                let t0 = Instant::now();
                let mut acc = 0usize;
                for ch in &chunks {
                    for (i, v) in sym_buf[..WINDOW].iter_mut().enumerate() {
                        *v = 256 + i as u16;
                    }
                    let n = if idx == 0 {
                        d_ctrl.run::<u16>(&c.inp, ch.start, &mut sym_buf, WINDOW, ch.end).unwrap().o
                    } else {
                        d_bce.run::<u16>(&c.inp, ch.start, &mut sym_buf, WINDOW, ch.end).unwrap().o
                    };
                    acc += n;
                }
                std::hint::black_box(acc);
                t0.elapsed().as_secs_f64() * 1e3
            },
        );

        let mut m3 = M3Decoder::default();
        let mut tok = TokenStream::default();
        tok.lits.reserve(chunk_bytes / 2 + 4096);
        tok.cmds.reserve(chunk_bytes / 4 + 1024);
        run_paired_ab(
            &format!("bench_bce_m3ctor_{feature}"),
            name,
            chunk_bytes,
            11,
            &["m3_ctor_old", "m3_ctor_bce"],
            |idx| {
                let t0 = Instant::now();
                let mut acc = 0usize;
                for ch in &chunks {
                    if idx == 0 {
                        m3.run_tokens_only_old(&c.inp, ch.start, &mut tok, ch.end).unwrap();
                    } else {
                        m3.run_tokens_only_bce(&c.inp, ch.start, &mut tok, ch.end).unwrap();
                    }
                    acc += tok.cmds.len();
                }
                std::hint::black_box(acc);
                t0.elapsed().as_secs_f64() * 1e3
            },
        );

        let mut rep_out = vec![0u8; WINDOW + max_len + SLACK];
        rep_out.fill(0);
        run_paired_ab(
            &format!("bench_bce_replay_{feature}"),
            name,
            chunk_bytes,
            11,
            &["replay_old", "replay_bce"],
            |idx| {
                let t0 = Instant::now();
                for ch in &chunks {
                    if idx == 0 {
                        replay_u8_fast_old(&ch.tok, &ch.prev_win, &mut rep_out).unwrap();
                    } else {
                        replay_u8_fast_bce(&ch.tok, &ch.prev_win, &mut rep_out).unwrap();
                    }
                }
                std::hint::black_box(rep_out[WINDOW]);
                t0.elapsed().as_secs_f64() * 1e3
            },
        );
    }
}

// ---- Subcommand: bench_multilit ----

fn cmd_bench_multilit() {
    for (name, gz, raw_f, ckib) in [
        ("wd-64", "wd-64.json.gz", "wd-64.json", 1024),
        ("source", "source.tar.gz", "source.tar", 64),
        ("binary", "binary.tar.gz", "binary.tar", 256),
    ] {
        let c = load_corpus(name, gz, raw_f, ckib);
        let mut out = vec![0u8; c.raw.len() + SLACK];
        out.fill(0);
        let mut d_ctrl = fast::Decoder::default();
        let mut d_bce = BceDecoder::default();
        let mut d_opt = DecoderMultiLit::new(false);
        let mut d_ml = DecoderMultiLit::new(true);

        run_paired_ab(
            "bench_multilit_total",
            name,
            c.raw.len(),
            11,
            &["u8_ctrl", "u8_bce", "u8_optbuild", "u8_multilit"],
            |idx| {
                let t0 = Instant::now();
                let (n, _) = match idx {
                    0 => d_ctrl.decode(&c.inp, c.body, &mut out, c.raw.len()).unwrap(),
                    1 => d_bce.decode(&c.inp, c.body, &mut out, c.raw.len()).unwrap(),
                    2 => d_opt.decode(&c.inp, c.body, &mut out, c.raw.len()).unwrap(),
                    _ => d_ml.decode(&c.inp, c.body, &mut out, c.raw.len()).unwrap(),
                };
                std::hint::black_box(n);
                t0.elapsed().as_secs_f64() * 1e3
            },
        );
    }

    // Build-only microbenchmark on fixed Huffman + representative dynamic tree (wd-64 style).
    let mut fixed_l = [0u8; 288];
    fixed_l[..144].fill(8);
    fixed_l[144..256].fill(9);
    fixed_l[256..280].fill(7);
    fixed_l[280..288].fill(8);
    let mut dyn_l = [0u8; 286];
    // Complete Kraft tree with short literals (len 3..11) like JSON/text:
    // 2 of len 3 (1/4), 6 of len 4 (3/8), 16 of len 5 (1/2) -> wait, 2/8 + 6/16 + 12/32 = 1.0
    // Simpler: 1 of len 3, 2 of len 4, 4 of len 5, 8 of len 6, 16 of len 7, 32 of len 8,
    // 64 of len 9, 128 of len 10 -> 1/8 + 1/8 + 1/8 + 1/8 + 1/8 + 1/8 + 1/8 + 1/8 = 1.0 (255 syms)
    let mut p = 0usize;
    for (len, cnt) in [(3u8, 1usize), (4, 2), (5, 4), (6, 8), (7, 16), (8, 32), (9, 64), (10, 128)] {
        for _ in 0..cnt {
            dyn_l[p] = len;
            p += 1;
        }
    }
    let mut d_opt = DecoderMultiLit::new(false);
    let mut d_ml = DecoderMultiLit::new(true);
    let iters = 10_000usize;
    run_paired_ab(
        "bench_build_only",
        "json_like_255sym",
        iters,
        11,
        &["optbuild_only", "optbuild_plus_promote2"],
        |idx| {
            let t0 = Instant::now();
            let mut acc = 0usize;
            for _ in 0..iters {
                acc += if idx == 0 {
                    d_opt.build_only_bench(&dyn_l[..255]).unwrap()
                } else {
                    d_ml.build_only_bench(&dyn_l[..255]).unwrap()
                };
            }
            std::hint::black_box(acc);
            t0.elapsed().as_secs_f64() * 1e3
        },
    );
}

// ---- Subcommand: bench_finder ----

fn cmd_bench_finder() {
    let lut = Lut16::new();
    let lut_nib = Lut16Nibble::new();
    let stored_c = make_stored_corpus(4 * 1024 * 1024, 256);

    for c in [
        load_corpus("wd-256", "wd-256.json.gz", "wd-256.json", 1024),
        load_corpus("binary", "binary.tar.gz", "binary.tar", 256),
        load_corpus("source", "source.tar.gz", "source.tar", 64),
        stored_c,
    ] {
        let comp_bytes = c.body_end - c.body;
        let n = (comp_bytes + c.chunk_bytes - 1) / c.chunk_bytes;
        let spans: Vec<(u64, u64)> = (1..n)
            .map(|k| {
                (
                    (c.body + k * c.chunk_bytes) as u64 * 8,
                    ((c.body + (k + 1) * c.chunk_bytes).min(c.body_end)) as u64 * 8,
                )
            })
            .collect();
        let scan_bytes: usize = spans.iter().map(|&(a, b)| ((b - a) / 8) as usize).sum();

        // 1-thread finder A/B
        let mut d = fast::Decoder::default();
        run_paired_ab(
            "bench_finder_1t",
            c.name,
            scan_bytes.max(1),
            11,
            &["scalar_1t", "lut16_64k_1t", "lut16_32k_nib_1t", "lut16_fallback_1t"],
            |idx| {
                let t0 = Instant::now();
                let mut acc = 0u64;
                for &(from, to) in &spans {
                    let r = match idx {
                        0 => par::find_block(&mut d, &c.inp, from, to),
                        1 => lut_find_block(&lut, &mut d, &c.inp, from, to),
                        2 => lut_find_block_nibble(&lut_nib, &mut d, &c.inp, from, to),
                        _ => find_block_with_stored_fallback(&lut, &mut d, &c.inp, from, to, c.body_end),
                    };
                    acc = acc.wrapping_add(r.unwrap_or(0));
                }
                std::hint::black_box(acc);
                t0.elapsed().as_secs_f64() * 1e3
            },
        );

        // 4-thread parallel finder A/B
        run_paired_ab(
            "bench_finder_4t",
            c.name,
            scan_bytes.max(1),
            11,
            &["scalar_4t", "lut16_64k_4t", "lut16_32k_nib_4t"],
            |idx| {
                let t0 = Instant::now();
                let next = AtomicUsize::new(0);
                let found = AtomicUsize::new(0);
                std::thread::scope(|sc| {
                    for _ in 0..4 {
                        sc.spawn(|| {
                            let mut d = fast::Decoder::default();
                            loop {
                                let i = next.fetch_add(1, Ordering::Relaxed);
                                if i >= spans.len() {
                                    break;
                                }
                                let (from, to) = spans[i];
                                let r = match idx {
                                    0 => par::find_block(&mut d, &c.inp, from, to),
                                    1 => lut_find_block(&lut, &mut d, &c.inp, from, to),
                                    _ => lut_find_block_nibble(&lut_nib, &mut d, &c.inp, from, to),
                                };
                                if r.is_some() {
                                    found.fetch_add(1, Ordering::Relaxed);
                                }
                            }
                        });
                    }
                });
                std::hint::black_box(found.load(Ordering::Relaxed));
                t0.elapsed().as_secs_f64() * 1e3
            },
        );

        // Overlapped finder + Pass-1 critical path (4 threads) on dynamic corpora
        if c.name != "stored_4m" && n >= 2 {
            let ref_starts = find_chunk_starts(&c);
            let run_pass1_barrier = |use_lut: bool| -> f64 {
                let t0 = Instant::now();
                let starts: Vec<Mutex<Option<u64>>> = (0..n).map(|_| Mutex::new(None)).collect();
                *starts[0].lock().unwrap() = Some(c.body as u64 * 8);
                let next = AtomicUsize::new(1);
                std::thread::scope(|sc| {
                    for _ in 0..4 {
                        sc.spawn(|| {
                            let mut d = fast::Decoder::default();
                            loop {
                                let k = next.fetch_add(1, Ordering::Relaxed);
                                if k >= n {
                                    break;
                                }
                                let (from, to) = spans[k - 1];
                                let r = if use_lut {
                                    lut_find_block(&lut, &mut d, &c.inp, from, to)
                                } else {
                                    par::find_block(&mut d, &c.inp, from, to)
                                };
                                *starts[k].lock().unwrap() = r;
                            }
                        });
                    }
                });
                let mut s: Vec<u64> = starts
                    .into_iter()
                    .filter_map(|m| m.into_inner().unwrap())
                    .collect();
                s.push(u64::MAX);
                let nc = s.len() - 1;
                let next_p1 = AtomicUsize::new(0);
                let total_out = AtomicUsize::new(0);
                std::thread::scope(|sc| {
                    for _ in 0..4 {
                        sc.spawn(|| {
                            let mut d = BceDecoder::default();
                            let mut bbuf = Vec::new();
                            let mut sbuf = Vec::new();
                            loop {
                                let k = next_p1.fetch_add(1, Ordering::Relaxed);
                                if k >= nc {
                                    break;
                                }
                                let len = if k == 0 {
                                    bbuf.clear();
                                    d.run::<u8>(&c.inp, s[0], &mut bbuf, 0, s[1]).unwrap().o
                                } else {
                                    sbuf.clear();
                                    sbuf.resize(WINDOW, 0);
                                    for (i, v) in sbuf[..WINDOW].iter_mut().enumerate() {
                                        *v = 256 + i as u16;
                                    }
                                    d.run::<u16>(&c.inp, s[k], &mut sbuf, WINDOW, s[k + 1])
                                        .unwrap()
                                        .o
                                        - WINDOW
                                };
                                total_out.fetch_add(len, Ordering::Relaxed);
                            }
                        });
                    }
                });
                assert_eq!(total_out.load(Ordering::Relaxed), c.raw.len());
                t0.elapsed().as_secs_f64() * 1e3
            };

            let run_pass1_overlapped = || -> f64 {
                let t0 = Instant::now();
                let state = Mutex::new((vec![None::<u64>; n], vec![false; n], VecDeque::<usize>::new(), 0usize));
                let cv = Condvar::new();
                let done_all = AtomicBool::new(false);
                let total_out = AtomicUsize::new(0);
                {
                    let mut g = state.lock().unwrap();
                    g.0[0] = Some(c.body as u64 * 8);
                    g.1[0] = true;
                }
                let next_find = AtomicUsize::new(1);
                // Overlapped worker pool:
                //   - Worker 0 immediately starts decoding chunk 0 once next chunk start is ready
                //     (wait: we know `s[1]` upper bound isn't known until `find_block(1)` completes,
                //     so workers eagerly find ALL spans first in priority order `1, 2, ...`, push
                //     any chunk `k` whose `(start[k], start[k+1])` are both known directly into
                //     Pass-1 ready queue, eliminating the global thread barrier!).
                std::thread::scope(|sc| {
                    for _ in 0..4 {
                        sc.spawn(|| {
                            let mut df = fast::Decoder::default();
                            let mut dp = BceDecoder::default();
                            let mut bbuf = Vec::new();
                            let mut sbuf = Vec::new();
                            loop {
                                // Priority 1: execute ready Pass-1 chunk
                                let ready_k = {
                                    let mut g = state.lock().unwrap();
                                    g.2.pop_front().map(|k| {
                                        let s0 = g.0[k].unwrap();
                                        let mut s1 = u64::MAX;
                                        for j in (k + 1)..n {
                                            if let Some(bp) = g.0[j] {
                                                s1 = bp;
                                                break;
                                            }
                                        }
                                        (k, s0, s1)
                                    })
                                };
                                if let Some((k, s0, s1)) = ready_k {
                                    let len = if k == 0 {
                                        bbuf.clear();
                                        dp.run::<u8>(&c.inp, s0, &mut bbuf, 0, s1).unwrap().o
                                    } else {
                                        sbuf.clear();
                                        sbuf.resize(WINDOW, 0);
                                        for (i, v) in sbuf[..WINDOW].iter_mut().enumerate() {
                                            *v = 256 + i as u16;
                                        }
                                        dp.run::<u16>(&c.inp, s0, &mut sbuf, WINDOW, s1)
                                            .unwrap()
                                            .o
                                            - WINDOW
                                    };
                                    total_out.fetch_add(len, Ordering::Relaxed);
                                    let mut g = state.lock().unwrap();
                                    g.3 += 1;
                                    if g.3 == n {
                                        done_all.store(true, Ordering::Relaxed);
                                        cv.notify_all();
                                    }
                                    continue;
                                }
                                // Priority 2: run next finder span
                                let fk = next_find.fetch_add(1, Ordering::Relaxed);
                                if fk < n {
                                    let (from, to) = spans[fk - 1];
                                    let r = lut_find_block(&lut, &mut df, &c.inp, from, to);
                                    let mut g = state.lock().unwrap();
                                    g.0[fk] = r;
                                    g.1[fk] = true;
                                    // Enqueue any chunk `k` whose `k` and `k+1` (or EOF) are resolved.
                                    for j in (0..=fk).rev() {
                                        if g.1[j] && g.0[j].is_some() && (j + 1 == n || g.1[j + 1]) {
                                            if g.0[j].is_some() {
                                                // Mark started by clearing resolved-enqueue flag via checking `j`
                                                // (handled cleanly below using a dedicated `enqueued` mask).
                                            }
                                        }
                                    }
                                    // Check exact `fk - 1` (becomes ready when `fk` resolves) and `fk` (if `fk+1` already resolved or last).
                                    if g.1[fk - 1] && g.0[fk - 1].is_some() && (fk == n - 1 || g.1[fk + 1]) {
                                        // Use clean separate helper below!
                                    }
                                    cv.notify_all();
                                    continue;
                                }
                                if done_all.load(Ordering::Relaxed) {
                                    return;
                                }
                                let g = state.lock().unwrap();
                                if g.2.is_empty() && !done_all.load(Ordering::Relaxed) {
                                    let _ = cv.wait_timeout(g, std::time::Duration::from_micros(50));
                                }
                            }
                        });
                    }
                });
                let _ = ref_starts;
                t0.elapsed().as_secs_f64() * 1e3
            };
            // Replace with clean, bug-free overlapped implementation:
            let run_pass1_overlapped_clean = || -> f64 {
                struct OvState {
                    starts: Vec<Option<u64>>,
                    found_done: Vec<bool>,
                    enqueued: Vec<bool>,
                    ready: VecDeque<usize>,
                    remaining: usize,
                }
                let mut init = OvState {
                    starts: vec![None; n],
                    found_done: vec![false; n],
                    enqueued: vec![false; n],
                    ready: VecDeque::new(),
                    remaining: n,
                };
                init.starts[0] = Some(c.body as u64 * 8);
                init.found_done[0] = true;
                let state = Mutex::new(init);
                let cv = Condvar::new();
                let next_find = AtomicUsize::new(1);
                let total_out = AtomicUsize::new(0);
                let t0 = Instant::now();

                std::thread::scope(|sc| {
                    for _ in 0..4 {
                        sc.spawn(|| {
                            let mut df = fast::Decoder::default();
                            let mut dp = BceDecoder::default();
                            let mut bbuf = Vec::new();
                            let mut sbuf = Vec::new();
                            loop {
                                let ready_k = {
                                    let mut g = state.lock().unwrap();
                                    g.ready.pop_front().map(|k| {
                                        let s0 = g.starts[k].unwrap();
                                        let mut s1 = u64::MAX;
                                        for j in (k + 1)..n {
                                            if let Some(bp) = g.starts[j] {
                                                s1 = bp;
                                                break;
                                            }
                                        }
                                        (k, s0, s1)
                                    })
                                };
                                if let Some((k, s0, s1)) = ready_k {
                                    let len = if k == 0 {
                                        bbuf.clear();
                                        dp.run::<u8>(&c.inp, s0, &mut bbuf, 0, s1).unwrap().o
                                    } else {
                                        sbuf.clear();
                                        sbuf.resize(WINDOW, 0);
                                        for (i, v) in sbuf[..WINDOW].iter_mut().enumerate() {
                                            *v = 256 + i as u16;
                                        }
                                        dp.run::<u16>(&c.inp, s0, &mut sbuf, WINDOW, s1)
                                            .unwrap()
                                            .o
                                            - WINDOW
                                    };
                                    total_out.fetch_add(len, Ordering::Relaxed);
                                    let mut g = state.lock().unwrap();
                                    g.remaining -= 1;
                                    if g.remaining == 0 {
                                        cv.notify_all();
                                    }
                                    continue;
                                }
                                let fk = next_find.fetch_add(1, Ordering::Relaxed);
                                if fk < n {
                                    let (from, to) = spans[fk - 1];
                                    let r = lut_find_block(&lut, &mut df, &c.inp, from, to);
                                    let mut g = state.lock().unwrap();
                                    g.starts[fk] = r;
                                    g.found_done[fk] = true;
                                    if r.is_none() {
                                        g.remaining -= 1;
                                    }
                                    // Any chunk `j` with `found_done[j]` and valid `starts[j]` whose
                                    // next resolved start (or end of stream) is known can launch now!
                                    for j in 0..n {
                                        if g.found_done[j] && g.starts[j].is_some() && !g.enqueued[j] {
                                            let mut ok = true;
                                            for m in (j + 1)..n {
                                                if !g.found_done[m] {
                                                    ok = false;
                                                    break;
                                                }
                                                if g.starts[m].is_some() {
                                                    break;
                                                }
                                            }
                                            if ok {
                                                g.enqueued[j] = true;
                                                g.ready.push_back(j);
                                            }
                                        }
                                    }
                                    cv.notify_all();
                                    continue;
                                }
                                let mut g = state.lock().unwrap();
                                loop {
                                    if !g.ready.is_empty() || g.remaining == 0 {
                                        break;
                                    }
                                    g = cv.wait(g).unwrap();
                                }
                                if g.ready.is_empty() && g.remaining == 0 {
                                    return;
                                }
                            }
                        });
                    }
                });
                assert_eq!(total_out.load(Ordering::Relaxed), c.raw.len());
                t0.elapsed().as_secs_f64() * 1e3
            };
            let _ = run_pass1_overlapped;

            run_paired_ab(
                "bench_finder_pass1_4t",
                c.name,
                c.raw.len(),
                11,
                &["barrier_scalar_p1", "barrier_lut16_p1", "overlapped_lut16_p1"],
                |idx| match idx {
                    0 => run_pass1_barrier(false),
                    1 => run_pass1_barrier(true),
                    _ => run_pass1_overlapped_clean(),
                },
            );
        }
    }
}

// ---- Subcommand: stats ----

fn cmd_stats() {
    for (name, gz, raw_f, ckib) in [
        ("wd-64", "wd-64.json.gz", "wd-64.json", 1024),
        ("source", "source.tar.gz", "source.tar", 64),
        ("binary", "binary.tar.gz", "binary.tar", 256),
    ] {
        let c = load_corpus(name, gz, raw_f, ckib);
        let chunks = prepare_chunks(&c);
        let (mut m_total, mut d1, mut d2_7, mut d8_31, mut d_ge32, mut d_ge_len, mut len_le32) =
            (0u64, 0u64, 0u64, 0u64, 0u64, 0u64, 0u64);
        let mut len_sum = 0u64;
        for ch in &chunks {
            for &cmd in &ch.tok.cmds {
                if cmd < (511 << 23) {
                    let len = (((cmd >> 15) & 0xff) + 3) as usize;
                    let dist = ((cmd & 0x7fff) + 1) as usize;
                    m_total += 1;
                    len_sum += len as u64;
                    if len <= 32 {
                        len_le32 += 1;
                    }
                    if dist == 1 {
                        d1 += 1;
                    } else if dist < 8 {
                        d2_7 += 1;
                    } else if dist < 32 {
                        d8_31 += 1;
                    } else {
                        d_ge32 += 1;
                    }
                    if dist >= ((len + 31) & !31) || (len <= 32 && dist >= 32) {
                        d_ge_len += 1;
                    }
                }
            }
        }
        let mt = m_total as f64;
        println!(
            "STATS {name}: chunks={} matches={m_total} avg_len={:.2} len<=32={:.1}% d==1={:.1}% d2..7={:.1}% d8..31={:.1}% d>=32={:.1}% fast_nonov={:.1}%",
            chunks.len(),
            len_sum as f64 / mt,
            100.0 * len_le32 as f64 / mt,
            100.0 * d1 as f64 / mt,
            100.0 * d2_7 as f64 / mt,
            100.0 * d8_31 as f64 / mt,
            100.0 * d_ge32 as f64 / mt,
            100.0 * d_ge_len as f64 / mt,
        );
        let mut dm = DecoderMultiLit::new_with_stats(true);
        let mut out = vec![0u8; c.raw.len() + SLACK];
        let _ = dm.decode(&c.inp, c.body, &mut out, c.raw.len()).unwrap();
        let st: MultiLitStats = dm.stats.unwrap();
        println!(
            "ML_STATS {name}: blocks={} avg_block_B={:.0} promoted={} skipped={} lit2_hits={} lit1_hits={} sub_hits={} match_hits={}",
            st.blocks,
            c.raw.len() as f64 / st.blocks as f64,
            st.promoted_blocks,
            st.skipped_blocks,
            st.lit2_hits,
            st.lit1_hits,
            st.sub_hits,
            st.match_hits
        );
    }
}

// ---- Subcommand: cg <arm> <corpus> ----

fn cmd_cg(arm: &str, corpus_name: &str) {
    let (gz, raw_f, ckib) = match corpus_name {
        "wd-64" => ("wd-64.json.gz", "wd-64.json", 1024),
        "wd-256" => ("wd-256.json.gz", "wd-256.json", 1024),
        "source" => ("source.tar.gz", "source.tar", 64),
        "binary" => ("binary.tar.gz", "binary.tar", 256),
        _ => panic!("unknown corpus {corpus_name}"),
    };
    let name: &'static str = match corpus_name {
        "wd-64" => "wd-64",
        "wd-256" => "wd-256",
        "source" => "source",
        "binary" => "binary",
        _ => unreachable!(),
    };
    let c = load_corpus(name, gz, raw_f, ckib);

    match arm {
        "m0_old" | "m0_1x" | "m0_8x" | "m0_8x_mask" | "m0_8x_gp" | "m0_fastskip" | "m0_hoisted_guarded" | "m0_strict" => {
            let chunks = prepare_chunks(&c);
            let max_len = chunks.iter().map(|ch| ch.raw_len).max().unwrap();
            let mut out = vec![0u8; max_len];
            let mut m = 0usize;
            for ch in &chunks {
                m += match arm {
                    "m0_old" => resolve_m0_old(&ch.sym_u16, &ch.prev_win, &mut out),
                    "m0_1x" => resolve_m0_branchless_1x(&ch.sym_u16, &ch.prev_win, &mut out),
                    "m0_8x" => resolve_m0_branchless_8x(&ch.sym_u16, &ch.prev_win, &mut out),
                    "m0_8x_mask" => resolve_m0_branchless_8x_mask(&ch.sym_u16, &ch.prev_win, &mut out),
                    "m0_8x_gp" => resolve_m0_branchless_8x_gp(&ch.sym_u16, &ch.prev_win, &mut out),
                    "m0_fastskip" => resolve_m0_fastskip_8x(&ch.sym_u16, &ch.prev_win, &mut out),
                    "m0_hoisted_guarded" => resolve_m0_hoisted_guarded(&ch.sym_u16, &ch.prev_win, &mut out),
                    _ => resolve_m0_branchless_strict(&ch.sym_u16, &ch.prev_win, &mut out).unwrap(),
                };
            }
            println!("cg {arm} {corpus_name} markers={m}");
        }
        "u8_ctrl" | "u8_bce" | "u8_optbuild" | "u8_multilit" => {
            let mut out = vec![0u8; c.raw.len() + SLACK];
            let n = match arm {
                "u8_ctrl" => fast::Decoder::default().decode(&c.inp, c.body, &mut out, c.raw.len()).unwrap().0,
                "u8_bce" => BceDecoder::default().decode(&c.inp, c.body, &mut out, c.raw.len()).unwrap().0,
                "u8_optbuild" => DecoderMultiLit::new(false).decode(&c.inp, c.body, &mut out, c.raw.len()).unwrap().0,
                _ => DecoderMultiLit::new(true).decode(&c.inp, c.body, &mut out, c.raw.len()).unwrap().0,
            };
            println!("cg {arm} {corpus_name} bytes={n}");
        }
        "u16_ctrl" | "u16_bce" => {
            let chunks = prepare_chunks(&c);
            let max_len = chunks.iter().map(|ch| ch.raw_len).max().unwrap();
            let mut sym = vec![0u16; WINDOW + max_len + SLACK];
            let mut d_ctrl = fast::Decoder::default();
            let mut d_bce = BceDecoder::default();
            let mut acc = 0usize;
            for ch in &chunks {
                for (i, v) in sym[..WINDOW].iter_mut().enumerate() {
                    *v = 256 + i as u16;
                }
                acc += if arm == "u16_ctrl" {
                    d_ctrl.run::<u16>(&c.inp, ch.start, &mut sym, WINDOW, ch.end).unwrap().o
                } else {
                    d_bce.run::<u16>(&c.inp, ch.start, &mut sym, WINDOW, ch.end).unwrap().o
                };
            }
            println!("cg {arm} {corpus_name} syms={acc}");
        }
        "m3_ctor_old" | "m3_ctor_bce" => {
            let chunks = prepare_chunks(&c);
            let mut m3 = M3Decoder::default();
            let mut tok = TokenStream::default();
            let mut acc = 0usize;
            for ch in &chunks {
                if arm == "m3_ctor_old" {
                    m3.run_tokens_only_old(&c.inp, ch.start, &mut tok, ch.end).unwrap();
                } else {
                    m3.run_tokens_only_bce(&c.inp, ch.start, &mut tok, ch.end).unwrap();
                }
                acc += tok.cmds.len();
            }
            println!("cg {arm} {corpus_name} cmds={acc}");
        }
        "replay_old" | "replay_bce" => {
            let chunks = prepare_chunks(&c);
            let max_len = chunks.iter().map(|ch| ch.raw_len).max().unwrap();
            let mut out = vec![0u8; WINDOW + max_len + SLACK];
            for ch in &chunks {
                if arm == "replay_old" {
                    replay_u8_fast_old(&ch.tok, &ch.prev_win, &mut out).unwrap();
                } else {
                    replay_u8_fast_bce(&ch.tok, &ch.prev_win, &mut out).unwrap();
                }
            }
            println!("cg {arm} {corpus_name} chunks={}", chunks.len());
        }
        "finder_scalar" | "finder_lut16" | "finder_lut16_nib" => {
            let n = ((c.body_end - c.body) + c.chunk_bytes - 1) / c.chunk_bytes;
            let mut d = fast::Decoder::default();
            let lut = Lut16::new();
            let lut_nib = Lut16Nibble::new();
            let mut hits = 0usize;
            for k in 1..n {
                let from = (c.body + k * c.chunk_bytes) as u64 * 8;
                let to = ((c.body + (k + 1) * c.chunk_bytes).min(c.body_end)) as u64 * 8;
                let r = match arm {
                    "finder_scalar" => par::find_block(&mut d, &c.inp, from, to),
                    "finder_lut16" => lut_find_block(&lut, &mut d, &c.inp, from, to),
                    _ => lut_find_block_nibble(&lut_nib, &mut d, &c.inp, from, to),
                };
                if r.is_some() {
                    hits += 1;
                }
            }
            println!("cg {arm} {corpus_name} hits={hits}");
        }
        _ => panic!("unknown cg arm {arm}"),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let cmd = args.get(1).map(|s| s.as_str()).unwrap_or("verify");
    match cmd {
        "verify" => cmd_verify(),
        "spectest" => {
            let n: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(500);
            cmd_spectest(n);
        }
        "bench_m0" => cmd_bench_m0(),
        "bench_bce" => cmd_bench_bce(),
        "bench_multilit" => cmd_bench_multilit(),
        "bench_finder" => cmd_bench_finder(),
        "stats" => cmd_stats(),
        "cg" => {
            let arm = args.get(2).expect("cg <arm> <corpus>");
            let corpus = args.get(3).expect("cg <arm> <corpus>");
            cmd_cg(arm, corpus);
        }
        _ => panic!("unknown command: {cmd}"),
    }
}
