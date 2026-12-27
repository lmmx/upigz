//! Exhaustive randomized and targeted verifier for the Lean 4 theorems in
//! `Upigz.Speculative` and `Upigz.Composition`.

use semantics_check::deflate::{
    decode_gzip_concat, wrap_gzip_member, write_dynamic_block, write_fixed_block,
    write_stored_block, BitWriter, DeflateDecoder, DEFLATE_WINDOW,
};
use semantics_check::{
    all_true_boundaries, apply_opt_slice, boundary_at, decode_until_stop, dists_within_lz77,
    extract_window, init_window, non_empty_refs, resolve_lz77, resolve_sym, run_chunked,
    separate_window_maps, short_hist_fn, short_init_window, tail_all_bytes, win_fn, BlockType,
    LZ77Symbol, WindowMap, WindowSym,
};

/// Deterministic xorshift64* PRNG for reproducible test counts.
struct Rng(u64);

impl Rng {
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

fn rand_window_map(rng: &mut Rng, n: usize, allow_bot: bool) -> WindowMap {
    let slots = (0..n)
        .map(|_| match rng.range(if allow_bot { 4 } else { 3 }) {
            0 => WindowSym::Byte(rng.byte()),
            1 | 2 => WindowSym::Ref(rng.range(n)),
            _ => WindowSym::Bot,
        })
        .collect();
    WindowMap { slots }
}

fn rand_syms(
    rng: &mut Rng,
    count: usize,
    max_dist: usize,
    allow_overlap: bool,
    allow_eob: bool,
    allow_zero_dist: bool,
    allow_zero_len: bool,
) -> Vec<LZ77Symbol> {
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let kind = rng.range(100);
        if allow_eob && kind == 0 {
            out.push(LZ77Symbol::EndOfBlock);
            continue;
        }
        if kind < 55 {
            out.push(LZ77Symbol::Literal(rng.byte()));
        } else {
            let dist = if allow_zero_dist && rng.range(12) == 0 {
                0
            } else if allow_overlap && rng.bool() {
                1 + rng.range(12.min(max_dist.max(1)))
            } else {
                1 + rng.range(max_dist.max(1))
            };
            let len = if allow_zero_len && rng.range(15) == 0 {
                0
            } else if allow_overlap && dist <= 12 {
                3 + rng.range(64)
            } else {
                3 + rng.range(24)
            };
            out.push(LZ77Symbol::Reference { len, dist });
        }
    }
    out
}

#[derive(Default, Debug)]
struct Report {
    monoid_cases: usize,
    monoid_bot_cases: usize,
    suffix_window_cases: usize,
    suffix_window_overlap_cases: usize,
    suffix_window_invalid_dist_cases: usize,
    boundary_sufficiency_cases: usize,
    active_dom_cases: usize,
    minimality_cases: usize,
    dead_marker_cases: usize,
    dead_marker_bot_rejected: usize,
    short_history_cases: usize,
    short_history_malformed_cases: usize,
    short_history_len0_counterexamples: usize,
    chaining_cert_cases: usize,
    chaining_fp_rejected: usize,
    fallback_merge_cases: usize,
    block_types_seen: [usize; 3],
    multi_member_cases: usize,
}

fn verify_monoid(rng: &mut Rng, rep: &mut Report) {
    let sizes = [1usize, 4, 8, 16, 64, 256];
    for &n in &sizes {
        for trial in 0..100usize {
            let allow_bot = trial % 2 == 0;
            let chi = rand_window_map(rng, n, allow_bot);
            let psi = rand_window_map(rng, n, allow_bot);
            let phi = rand_window_map(rng, n, allow_bot);
            let id = WindowMap::id(n);

            // comp_assoc, id_comp, comp_id
            assert_eq!(chi.comp(&psi).comp(&phi), chi.comp(&psi.comp(&phi)));
            assert_eq!(id.comp(&phi), phi);
            assert_eq!(phi.comp(&id), phi);

            // applyFn_id, applyFn_comp (unconditional, even with Bot and None)
            let h: Vec<Option<u8>> = (0..n)
                .map(|_| if allow_bot && rng.range(5) == 0 { None } else { Some(rng.byte()) })
                .collect();
            assert_eq!(id.apply_fn(&h), h);
            assert_eq!(psi.comp(&phi).apply_fn(&h), psi.apply_fn(&phi.apply_fn(&h)));

            // apply_comp_of_valid
            if let Some(w_mid) = phi.apply(&h) {
                assert_eq!(psi.apply(&win_fn(n, &w_mid)), psi.comp(&phi).apply(&h));
            } else {
                rep.monoid_bot_cases += 1;
            }

            // apply_comp on concrete n-byte window when phi is bot-free
            let w: Vec<u8> = (0..n).map(|_| rng.byte()).collect();
            if phi.is_bot_free() {
                let lhs = phi.apply_list(&w).and_then(|wm| psi.apply_list(&wm));
                let rhs = psi.comp(&phi).apply_list(&w);
                assert_eq!(lhs, rhs);
            }
            rep.monoid_cases += 1;
        }
    }
}

fn verify_suffix_window(rng: &mut Rng, rep: &mut Report) {
    // Small and medium windows plus explicit overlap dist=1..12
    for &(n, plen) in &[(16usize, 0usize), (16, 7), (32, 33), (128, 256), (512, 1024)] {
        for _ in 0..200usize {
            let p: Vec<u8> = (0..plen).map(|_| rng.byte()).collect();
            let w: Vec<u8> = (0..n).map(|_| rng.byte()).collect();
            let mut pw = p.clone();
            pw.extend_from_slice(&w);
            let syms = rand_syms(rng, 25, n, true, true, true, false);
            assert!(dists_within_lz77(n, &syms));
            let lhs = resolve_lz77(&syms, &pw);
            let rhs = resolve_lz77(&syms, &w).map(|mut r| {
                let mut full = p.clone();
                full.append(&mut r);
                full
            });
            assert_eq!(lhs, rhs);
            rep.suffix_window_cases += 1;
        }
    }

    // Explicit exhaustive overlap sweep: dist = 1..=12, len = 3..=258 (sampled)
    for dist in 1..=12usize {
        for len in [3usize, dist, dist + 1, dist * 2 + 1, 31, 128, 258] {
            let p: Vec<u8> = (0..23).map(|i| (i * 17) as u8).collect();
            let w: Vec<u8> = (0..16).map(|i| (i * 31 + 5) as u8).collect();
            let mut pw = p.clone();
            pw.extend_from_slice(&w);
            let syms = [LZ77Symbol::Reference { len, dist }];
            let lhs = resolve_lz77(&syms, &pw).unwrap();
            let mut rhs = p.clone();
            rhs.extend_from_slice(&resolve_lz77(&syms, &w).unwrap());
            assert_eq!(lhs, rhs);
            rep.suffix_window_overlap_cases += 1;
        }
    }

    // Counterexample generator: when dist > W.len() and dist <= P.len() + W.len(), suffix stripping fails
    for extra in [1usize, 2, 5, 16] {
        let p = vec![0xAAu8; 32];
        let w = vec![0xBBu8; 16];
        let mut pw = p.clone();
        pw.extend_from_slice(&w);
        let syms = [LZ77Symbol::Reference {
            len: 4,
            dist: w.len() + extra,
        }];
        assert!(resolve_lz77(&syms, &pw).is_some());
        assert!(resolve_lz77(&syms, &w).is_none());
        rep.suffix_window_invalid_dist_cases += 1;
    }

    // Full 32 KiB DEFLATE window check
    let p = vec![0x11u8; 4096];
    let w: Vec<u8> = (0..DEFLATE_WINDOW).map(|i| (i % 251) as u8).collect();
    let mut pw = p.clone();
    pw.extend_from_slice(&w);
    for dist in [1usize, 2, 3, 7, 12, 257, 16384, DEFLATE_WINDOW] {
        let syms = [
            LZ77Symbol::Reference { len: 258, dist },
            LZ77Symbol::Literal(0x42),
            LZ77Symbol::Reference { len: 12, dist: 5 },
        ];
        let lhs = resolve_lz77(&syms, &pw).unwrap();
        let mut rhs = p.clone();
        rhs.extend_from_slice(&resolve_lz77(&syms, &w).unwrap());
        assert_eq!(lhs, rhs);
        rep.suffix_window_cases += 1;
    }
}

fn verify_boundary_active_dom_minimal(rng: &mut Rng, rep: &mut Report) {
    // 1. Sufficiency + resolve_compose_extractWindow
    for &n in &[8usize, 32, 128] {
        for _ in 0..200usize {
            let len1 = if rng.bool() { n / 2 } else { n * 2 };
            let len2 = if rng.bool() { 5 } else { n * 2 };
            let syms1 = rand_syms(rng, len1, n, true, false, false, false);
            let syms2 = rand_syms(rng, len2, n, true, false, false, false);
            let out1 = resolve_sym(&syms1, &init_window(n)).unwrap();
            let phi = extract_window(n, &out1);
            let out2 = resolve_sym(&syms2, &init_window(n)).unwrap();
            let psi = extract_window(n, &out2);

            // continuation_depends_only_on_windowMap
            let full12 = resolve_sym(&syms2, &out1).unwrap();
            let mut stripped = out1[..out1.len() - n].to_vec();
            stripped.extend_from_slice(&resolve_sym(&syms2, &phi.slots).unwrap());
            assert_eq!(full12, stripped);

            // resolve_compose_windowMap & extractWindow
            let composed_out = resolve_sym(&syms2, &phi.slots).unwrap();
            let subst_out: Vec<WindowSym> = out2.iter().map(|&s| s.subst(&phi)).collect();
            assert_eq!(composed_out, subst_out);
            assert_eq!(extract_window(n, &composed_out), psi.comp(&phi));

            // speculative_resolve equivalence against sequential resolve_lz77
            let w: Vec<u8> = (0..n).map(|_| rng.byte()).collect();
            let h = win_fn(n, &w);
            let seq1 = resolve_lz77(&syms1, &w).unwrap();
            assert_eq!(apply_opt_slice(&h, &out1).unwrap(), seq1);
            let seq12 = resolve_lz77(&syms2, &seq1).unwrap();
            assert_eq!(apply_opt_slice(&h, &full12).unwrap(), seq12);

            rep.boundary_sufficiency_cases += 1;
        }
    }

    // 2. activeDom sufficiency & necessity
    for &n in &[8usize, 32, 64] {
        for _ in 0..200usize {
            let phi = rand_window_map(rng, n, true);
            let h1: Vec<Option<u8>> = (0..n)
                .map(|_| if rng.range(8) == 0 { None } else { Some(rng.byte()) })
                .collect();
            let mut h2 = h1.clone();
            let mut flipped_active = None;
            for w in 0..n {
                if !phi.in_active_dom(w) {
                    // Corrupt inactive slot arbitrarily
                    h2[w] = match h1[w] {
                        Some(b) => if rng.bool() { None } else { Some(b.wrapping_add(13)) },
                        None => Some(0xEE),
                    };
                } else if flipped_active.is_none() {
                    flipped_active = Some(w);
                }
            }
            assert_eq!(phi.apply_fn(&h1), phi.apply_fn(&h2));
            assert_eq!(phi.apply(&h1), phi.apply(&h2));

            let syms2 = rand_syms(rng, 16, n, true, true, true, false);
            let r1 = resolve_sym(&syms2, &phi.slots).and_then(|o| apply_opt_slice(&h1, &o));
            let r2 = resolve_sym(&syms2, &phi.slots).and_then(|o| apply_opt_slice(&h2, &o));
            assert_eq!(r1, r2);

            if let Some(aw) = flipped_active {
                let mut h3 = h1.clone();
                h3[aw] = match h1[aw] {
                    Some(b) => Some(b.wrapping_add(1)),
                    None => Some(0),
                };
                assert_ne!(phi.apply_fn(&h1), phi.apply_fn(&h3));
            }
            rep.active_dom_cases += 1;
        }
    }

    // 3. Minimality witness verification
    for &n in &[4usize, 16, 64] {
        for _ in 0..300usize {
            let phi = rand_window_map(rng, n, true);
            let mut psi = rand_window_map(rng, n, true);
            if phi == psi {
                let j = rng.range(n);
                psi.slots[j] = match phi.slots[j] {
                    WindowSym::Bot => WindowSym::Byte(0),
                    WindowSym::Byte(b) => WindowSym::Byte(b.wrapping_add(1)),
                    WindowSym::Ref(w) => WindowSym::Byte((w & 0xff) as u8),
                };
            }
            let (syms2, h) = separate_window_maps(&phi, &psi).unwrap();
            assert!(dists_within_lz77(n, &syms2));
            assert!(non_empty_refs(&syms2));
            let out_phi = resolve_sym(&syms2, &phi.slots)
                .and_then(|o| apply_opt_slice(&h, &o[n..]));
            let out_psi = resolve_sym(&syms2, &psi.slots)
                .and_then(|o| apply_opt_slice(&h, &o[n..]));
            assert_ne!(out_phi, out_psi);
            rep.minimality_cases += 1;
        }
    }
}

fn verify_dead_marker(rng: &mut Rng, rep: &mut Report) {
    for &n in &[8usize, 32, 128] {
        for _ in 0..250usize {
            // Prefix may contain Bot/Ref, but last n slots are strictly Byte
            let mut acc: Vec<WindowSym> = (0..n / 2)
                .map(|_| if rng.bool() { WindowSym::Bot } else { WindowSym::Ref(rng.range(n)) })
                .collect();
            for _ in 0..n {
                acc.push(WindowSym::Byte(rng.byte()));
            }
            assert!(tail_all_bytes(n, &acc));

            let syms = rand_syms(rng, 40, n, true, true, false, false);
            assert!(dists_within_lz77(n, &syms));
            let out = resolve_sym(&syms, &acc).unwrap();
            assert!(out.len() >= n);
            assert!(out[acc.len()..].iter().all(|s| s.is_byte()));
            assert!(tail_all_bytes(n, &out));

            let phi = extract_window(n, &out);
            assert!(phi.all_bytes());
            assert!(phi.active_dom().is_empty());

            // Composing with any bot-free psi keeps allBytes
            let psi = rand_window_map(rng, n, false);
            assert!(psi.comp(&phi).all_bytes());

            // Check negative case: a psi containing Bot breaks allBytes even after dead markers
            let mut psi_bot = psi;
            psi_bot.slots[rng.range(n)] = WindowSym::Bot;
            assert!(!psi_bot.comp(&phi).all_bytes());
            rep.dead_marker_bot_rejected += 1;
            rep.dead_marker_cases += 1;
        }
    }
}

fn verify_short_history(rng: &mut Rng, rep: &mut Report) {
    for &n in &[8usize, 16, 64] {
        for k in 0..=n {
            if n > 16 && k % 4 != 0 && k != n {
                continue;
            }
            for _ in 0..25usize {
                let w: Vec<u8> = (0..k).map(|_| rng.byte()).collect();
                let h = short_hist_fn(n, &w);
                let syms = rand_syms(rng, 20, n + 4, true, true, true, false);
                assert!(non_empty_refs(&syms));

                let seq = resolve_lz77(&syms, &w);
                let spec_short = resolve_sym(&syms, &short_init_window(n, k))
                    .and_then(|out| apply_opt_slice(&h, &out[n - k..]));
                let spec_full = resolve_sym(&syms, &init_window(n))
                    .and_then(|out| apply_opt_slice(&h, &out[n - k..]));
                assert_eq!(spec_short, seq);
                assert_eq!(spec_full, seq);
                if seq.is_none() {
                    rep.short_history_malformed_cases += 1;
                }
                rep.short_history_cases += 1;
            }
        }
    }

    // Verify exact Lean counterexample: short_history_len_zero_counterexample
    let syms = [LZ77Symbol::Reference { len: 0, dist: 2 }];
    let w = [42u8];
    let h = short_hist_fn(2, &w);
    let spec = resolve_sym(&syms, &short_init_window(2, 1))
        .and_then(|out| apply_opt_slice(&h, &out[1..]));
    assert_eq!(spec, Some(vec![42]));
    assert_eq!(resolve_lz77(&syms, &w), None);
    rep.short_history_len0_counterexamples += 1;

    // Additional len=0 counterexamples across k < dist <= n
    for &(n, k, dist) in &[(8usize, 3usize, 5usize), (32, 0, 1), (32, 10, 32)] {
        let w: Vec<u8> = (0..k).map(|i| (i * 7 + 3) as u8).collect();
        let h = short_hist_fn(n, &w);
        let syms = [LZ77Symbol::Reference { len: 0, dist }];
        let spec = resolve_sym(&syms, &short_init_window(n, k))
            .and_then(|out| apply_opt_slice(&h, &out[n - k..]));
        assert_eq!(spec, Some(w.clone()));
        assert_eq!(resolve_lz77(&syms, &w), None);
        rep.short_history_len0_counterexamples += 1;
    }
}

fn build_mixed_deflate_stream(rng: &mut Rng, nblocks: usize, rep: &mut Report) -> (Vec<u8>, Vec<u8>, Vec<usize>) {
    let mut bw = BitWriter::default();
    let mut expected_out = Vec::new();
    let mut block_starts = Vec::new();
    for b in 0..nblocks {
        let bfinal = b + 1 == nblocks;
        block_starts.push(bw.bitpos());
        let btype = match rng.range(3) {
            0 => BlockType::Stored,
            1 => BlockType::Fixed,
            _ => BlockType::Dynamic,
        };
        match btype {
            BlockType::Stored => {
                rep.block_types_seen[0] += 1;
                let len = rng.range(128);
                let raw: Vec<u8> = (0..len).map(|_| rng.byte()).collect();
                write_stored_block(&mut bw, bfinal, &raw);
                expected_out.extend_from_slice(&raw);
            }
            BlockType::Fixed | BlockType::Dynamic => {
                if btype == BlockType::Fixed {
                    rep.block_types_seen[1] += 1;
                } else {
                    rep.block_types_seen[2] += 1;
                }
                let mut syms = Vec::new();
                let mut cur = expected_out.clone();
                let nsyms = 1 + rng.range(48);
                for _ in 0..nsyms {
                    let avail = cur.len().min(DEFLATE_WINDOW);
                    if avail > 0 && rng.bool() {
                        let dist = if rng.bool() {
                            1 + rng.range(12.min(avail))
                        } else {
                            1 + rng.range(avail)
                        };
                        let len = 3 + rng.range(40);
                        let s = LZ77Symbol::Reference { len, dist };
                        cur = resolve_lz77(&[s], &cur).unwrap();
                        syms.push(s);
                    } else {
                        let byte = rng.byte();
                        cur.push(byte);
                        syms.push(LZ77Symbol::Literal(byte));
                    }
                }
                if btype == BlockType::Fixed {
                    write_fixed_block(&mut bw, bfinal, &syms);
                } else {
                    write_dynamic_block(&mut bw, bfinal, &syms);
                }
                expected_out = cur;
            }
        }
    }
    (bw.finish(), expected_out, block_starts)
}

fn verify_chaining_and_fallback(rng: &mut Rng, rep: &mut Report) {
    for _ in 0..60usize {
        let nblocks = 4 + rng.range(10);
        let (stream, expected_out, block_starts) = build_mixed_deflate_stream(rng, nblocks, rep);
        let dec = DeflateDecoder { data: &stream };
        let true_bounds = all_true_boundaries(&dec, 0);
        assert_eq!(true_bounds, block_starts);

        for (idx, &b) in true_bounds.iter().enumerate() {
            assert_eq!(boundary_at(&dec, 0, idx), Some(b));
        }

        // Mix true boundaries and injected false-positive interior bit offsets
        let mut cands = Vec::new();
        for &b in &true_bounds[1..] {
            if b > 2 && rng.bool() {
                cands.push(b - 1 - rng.range(3.min(b - 1)));
            }
            if rng.bool() {
                cands.push(b);
            }
        }
        cands.sort_unstable();
        cands.dedup();
        // Also append past-the-end stop to force decoding through bfinal
        cands.push(stream.len() * 8 + 100);

        let (end_final, fin, chunked_syms, accepted, rejected) =
            run_chunked(&dec, 0, &cands).unwrap();
        assert!(fin);
        for &acc_b in &accepted {
            assert!(true_bounds.contains(&acc_b));
            rep.chaining_cert_cases += 1;
        }
        for &rej_b in &rejected {
            assert!(!true_bounds.contains(&rej_b));
            rep.chaining_fp_rejected += 1;
        }
        // Full sequential decode equivalence
        let (_, seq_fin, seq_syms) = decode_until_stop(&dec, 0, stream.len() * 8 + 100).unwrap();
        assert!(seq_fin);
        assert_eq!(chunked_syms, seq_syms);
        assert_eq!(resolve_lz77(&chunked_syms, &[]).unwrap(), expected_out);
        assert_eq!(resolve_lz77(&seq_syms, &[]).unwrap(), expected_out);
        let _ = end_final;

        // Direct fallback_merge_exact check across every interior false positive
        if true_bounds.len() >= 3 {
            let p = true_bounds[0];
            let s_fp = true_bounds[1] + 1;
            if s_fp < true_bounds[2] {
                let (end1, fin1, syms1) = decode_until_stop(&dec, p, s_fp).unwrap();
                assert!(!fin1);
                assert_ne!(end1, s_fp);
                assert!(!true_bounds.contains(&s_fp));
                let s2 = *true_bounds.last().unwrap();
                let (end2, fin2, syms2) = decode_until_stop(&dec, end1, s2).unwrap();
                let (end_direct, fin_direct, syms_direct) = decode_until_stop(&dec, p, s2).unwrap();
                let mut merged = syms1.clone();
                merged.extend_from_slice(&syms2);
                assert_eq!((end2, fin2, merged), (end_direct, fin_direct, syms_direct));
                rep.fallback_merge_cases += 1;
            }
        }
    }

    // Multi-member gzip concatenation including a 2-byte leading member ("[\n", as in Wikidata dumps)
    for trial in 0..20usize {
        let mut concat = Vec::new();
        let mut expected = Vec::new();
        let member_count = if trial == 0 { 2 } else { 2 + rng.range(4) };
        for m in 0..member_count {
            let (raw, plain) = if m == 0 {
                let lead = b"[\n".to_vec();
                let mut bw = BitWriter::default();
                write_stored_block(&mut bw, true, &lead);
                (bw.finish(), lead)
            } else if m == 1 && trial == 0 {
                // Empty member edge case
                let mut bw = BitWriter::default();
                write_fixed_block(&mut bw, true, &[]);
                (bw.finish(), Vec::new())
            } else {
                let nb = 2 + rng.range(4);
                let (r, p, _) = build_mixed_deflate_stream(rng, nb, rep);
                (r, p)
            };
            concat.extend_from_slice(&wrap_gzip_member(&raw, &plain));
            expected.extend_from_slice(&plain);
        }
        let (decoded, count) = decode_gzip_concat(&concat).unwrap();
        assert_eq!(count, member_count);
        assert_eq!(decoded, expected);

        // Truncated multi-member stream must fail cleanly (never silently accept)
        let cut = (concat.len() / 2).max(1);
        assert!(decode_gzip_concat(&concat[..cut]).is_none());
        rep.multi_member_cases += 1;
    }
}

fn run_all() -> Report {
    let mut rng = Rng(0x5eed_cafe_1234_5678);
    let mut rep = Report::default();
    verify_monoid(&mut rng, &mut rep);
    verify_suffix_window(&mut rng, &mut rep);
    verify_boundary_active_dom_minimal(&mut rng, &mut rep);
    verify_dead_marker(&mut rng, &mut rep);
    verify_short_history(&mut rng, &mut rep);
    verify_chaining_and_fallback(&mut rng, &mut rep);
    rep
}

fn main() {
    let rep = run_all();
    println!("semantics_check: ALL CHECKS PASSED");
    println!("monoid_cases={}", rep.monoid_cases);
    println!("monoid_bot_cases={}", rep.monoid_bot_cases);
    println!("suffix_window_cases={}", rep.suffix_window_cases);
    println!("suffix_window_overlap_cases={}", rep.suffix_window_overlap_cases);
    println!("suffix_window_invalid_dist_cases={}", rep.suffix_window_invalid_dist_cases);
    println!("boundary_sufficiency_cases={}", rep.boundary_sufficiency_cases);
    println!("active_dom_cases={}", rep.active_dom_cases);
    println!("minimality_cases={}", rep.minimality_cases);
    println!("dead_marker_cases={}", rep.dead_marker_cases);
    println!("dead_marker_bot_rejected={}", rep.dead_marker_bot_rejected);
    println!("short_history_cases={}", rep.short_history_cases);
    println!("short_history_malformed_cases={}", rep.short_history_malformed_cases);
    println!("short_history_len0_counterexamples={}", rep.short_history_len0_counterexamples);
    println!("chaining_cert_cases={}", rep.chaining_cert_cases);
    println!("chaining_fp_rejected={}", rep.chaining_fp_rejected);
    println!("fallback_merge_cases={}", rep.fallback_merge_cases);
    println!(
        "block_types_seen=stored:{},fixed:{},dynamic:{}",
        rep.block_types_seen[0], rep.block_types_seen[1], rep.block_types_seen[2]
    );
    println!("multi_member_cases={}", rep.multi_member_cases);
    let w2 = semantics_check::w2::run_all_w2();
    println!("--- wave2 ---");
    println!("w2_pack_roundtrip_cases={}", w2.pack_roundtrip_cases);
    println!("w2_pack_reject_cases={}", w2.pack_reject_cases);
    println!("w2_pack_word_bijection_cases={}", w2.pack_word_bijection_cases);
    println!("w2_sentinel_cases={}", w2.sentinel_cases);
    println!("w2_replay_overlap_cases={}", w2.replay_overlap_cases);
    println!("w2_replay_stored_cases={}", w2.replay_stored_cases);
    println!("w2_replay_invalid_dist_cases={}", w2.replay_invalid_dist_cases);
    println!("w2_replay_truncation_cases={}", w2.replay_truncation_cases);
    println!("w2_replay_random_cases={}", w2.replay_random_cases);
    println!("w2_replay_spec_nat_cases={}", w2.replay_spec_nat_cases);
    println!("w2_ring_160k_cases={}", w2.ring_160k_cases);
    println!("w2_ring_192k_cases={}", w2.ring_192k_cases);
    println!("w2_ring_rewind_events={}", w2.ring_rewind_events);
    println!("w2_ring_short_chunk_cases={}", w2.ring_short_chunk_cases);
    println!("w2_ring_invalid_dist_cases={}", w2.ring_invalid_dist_cases);
    println!("w2_ring_small_fuzz_cases={}", w2.ring_small_fuzz_cases);
    println!("w2_phi_full_checkpoint_cases={}", w2.phi_full_checkpoint_cases);
    println!("w2_phi_overlap_cases={}", w2.phi_overlap_cases);
    println!("w2_phi_stored_cases={}", w2.phi_stored_cases);
    println!("w2_phi_short_history_cases={}", w2.phi_short_history_cases);
    println!("w2_phi_remap_strict_checks={}", w2.phi_remap_strict_checks);
    println!("w2_phi_random_cases={}", w2.phi_random_cases);
    println!("w2_crc_combine_cases={}", w2.crc_combine_cases);
    println!("w2_crc_assoc_cases={}", w2.crc_assoc_cases);
    println!("w2_crc_fold_cases={}", w2.crc_fold_cases);
    println!("w2_isize_wrap_cases={}", w2.isize_wrap_cases);
    println!("w2_trailer_cases={}", w2.trailer_cases);
    println!("w2_concat_valid_cases={}", w2.concat_valid_cases);
    println!("w2_concat_garbage_rejected={}", w2.concat_garbage_rejected);
    println!("w2_concat_trunc_rejected={}", w2.concat_trunc_rejected);
    println!("w2_concat_corrupt_rejected={}", w2.concat_corrupt_rejected);
    let st = semantics_check::strengthened::verify_all();
    println!("--- strengthened ---");
    println!("w5_direct_after_death_cases={}", st.w5_direct_after_death_cases);
    println!("w5_window_indep_cases={}", st.w5_window_indep_cases);
    println!("w5_crc_combine_cases={}", st.w5_crc_combine_cases);
    println!("w5_split_direct_cases={}", st.w5_split_direct_cases);
    println!("w5_l2_copy_sweep_cases={}", st.w5_l2_copy_sweep_cases);
    println!("w5_l2_copy_random_cases={}", st.w5_l2_copy_random_cases);
    println!("w5_zero_pad_cases={}", st.w5_zero_pad_cases);
    println!("ring_tight_bound_cases={}", st.ring_tight_bound_cases);
    println!("ring_len_bound_cases={}", st.ring_len_bound_cases);
    println!("ring_items_large_cases={}", st.ring_items_large_cases);
    println!("ring_items_fuzz_cases={}", st.ring_items_fuzz_cases);
    println!("phi_checkpoint_search_cases={}", st.phi_checkpoint_search_cases);
    println!("phi_checked_valid_cases={}", st.phi_checked_valid_cases);
    println!("phi_checked_bot_cases={}", st.phi_checked_bot_cases);
    println!("phi_checked_invalid_dist_cases={}", st.phi_checked_invalid_dist_cases);
    println!("phi_checked_oob_cases={}", st.phi_checked_oob_cases);
    println!("tr_canonical_cases={}", st.tr_canonical_cases);
    println!("tr_lit0_noop_cases={}", st.tr_lit0_noop_cases);
    println!("tr_exact_lit_need_cases={}", st.tr_exact_lit_need_cases);
    println!("tr_exact_reject_cases={}", st.tr_exact_reject_cases);
    println!("tr_decode_roundtrip_cases={}", st.tr_decode_roundtrip_cases);
    println!("comp_pipeline_cases={}", st.comp_pipeline_cases);
    println!("comp_window_map_cases={}", st.comp_window_map_cases);
    println!("si_u32_le_cases={}", st.si_u32_le_cases);
    println!("si_trailer_cases={}", st.si_trailer_cases);
    println!("bd_diff_cases={}", st.bd_diff_cases);
    println!("bd_reserved_reject_cases={}", st.bd_reserved_reject_cases);
    println!("bd_vector_checks={}", st.bd_vector_checks);
    println!("bd_rfc1952_header_cases={}", st.bd_rfc1952_header_cases);
    println!("bd_rfc1952_reject_cases={}", st.bd_rfc1952_reject_cases);
    println!("strengthened: ALL CHECKS PASSED");
    let dr = semantics_check::dynamic_rfc::verify_all();
    println!("--- dynamic_rfc ---");
    println!("huff_valid_cases={}", dr.huff_valid_cases);
    println!("huff_reject_cases={}", dr.huff_reject_cases);
    println!("huff_roundtrip_entries={}", dr.huff_roundtrip_entries);
    println!("dyn_writer_cases={}", dr.dyn_writer_cases);
    println!("dyn_overlap_cases={}", dr.dyn_overlap_cases);
    println!("dyn_handcrafted_cases={}", dr.dyn_handcrafted_cases);
    println!("lean_vector_cases={}", dr.lean_vector_cases);
    println!("rfc1952_header_cases={}", dr.rfc1952_header_cases);
    println!("malformed_reject_cases={}", dr.malformed_reject_cases);
    println!("lean_negative_vector_cases={}", dr.lean_negative_vector_cases);
    println!("dispatch_select_cases={}", dr.dispatch_select_cases);
    println!("dispatch_valid_parity_cases={}", dr.dispatch_valid_parity_cases);
    println!("dispatch_malformed_parity_cases={}", dr.dispatch_malformed_parity_cases);
    println!("dispatch_rewind_events={}", dr.dispatch_rewind_events);
    println!("dynamic_rfc: ALL CHECKS PASSED");
    let cp = semantics_check::compositional::verify_all();
    println!("--- compositional ---");
    println!("bd_stored_probe_cases={}", cp.bd_stored_probe_cases);
    println!("bd_dynamic_prefilter_cases={}", cp.bd_dynamic_prefilter_cases);
    println!("bd_bounded_retry_cases={}", cp.bd_bounded_retry_cases);
    println!("bd_bounded_retry_max_used={}", cp.bd_bounded_retry_max_used);
    println!("bd_counterexample_cases={}", cp.bd_counterexample_cases);
    println!("bd_suffix_indep_cases={}", cp.bd_suffix_indep_cases);
    println!("bd_cursor_exact_cases={}", cp.bd_cursor_exact_cases);
    println!("mm_embedded_lean_cases={}", cp.mm_embedded_lean_cases);
    println!("mm_embedded_stored_cases={}", cp.mm_embedded_stored_cases);
    println!("mm_embedded_dynamic_cases={}", cp.mm_embedded_dynamic_cases);
    println!("mm_plan_stream_cases={}", cp.mm_plan_stream_cases);
    println!("mm_prefix_inv_cases={}", cp.mm_prefix_inv_cases);
    println!("mm_malformed_reject_cases={}", cp.mm_malformed_reject_cases);
    println!("cp_stream_cases={}", cp.cp_stream_cases);
    println!("cp_total_checkpoints={}", cp.cp_total_checkpoints);
    println!("cp_max_gap_seen={}", cp.cp_max_gap_seen);
    println!("cp_lookup_checks={}", cp.cp_lookup_checks);
    println!("cp_short_history_bot_checks={}", cp.cp_short_history_bot_checks);
    println!("cp_window_extract_checks={}", cp.cp_window_extract_checks);
    println!("rr_stream_cases={}", cp.rr_stream_cases);
    println!("rr_max_stream_bytes={}", cp.rr_max_stream_bytes);
    println!("rr_w3_rewinds={}", cp.rr_w3_rewinds);
    println!("rr_w5ht_rewinds={}", cp.rr_w5ht_rewinds);
    println!("rr_zero_pad_checks={}", cp.rr_zero_pad_checks);
    println!("rr_invalid_dist_checks={}", cp.rr_invalid_dist_checks);
    println!("ps_valid_runs={}", cp.ps_valid_runs);
    println!("ps_malformed_runs={}", cp.ps_malformed_runs);
    println!("ps_total_steps={}", cp.ps_total_steps);
    println!("ps_deadlock_counterexample_checks={}", cp.ps_deadlock_counterexample_checks);
    println!("ps_split_2t_cases={}", cp.ps_split_2t_cases);
    println!("gc_extinction_67k_cases={}", cp.gc_extinction_67k_cases);
    println!("gc_in_window_fake_hdr_cases={}", cp.gc_in_window_fake_hdr_cases);
    println!("gc_scheduled_member_cases={}", cp.gc_scheduled_member_cases);
    println!("gc_scheduled_malformed_cases={}", cp.gc_scheduled_malformed_cases);
    println!("compositional: ALL CHECKS PASSED");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_window_map_monoid() {
        let mut rng = Rng(0x1111_2222_3333_4444);
        let mut rep = Report::default();
        verify_monoid(&mut rng, &mut rep);
        assert_eq!(rep.monoid_cases, 600);
        assert!(rep.monoid_bot_cases > 0);
    }

    #[test]
    fn test_resolve_suffix_window() {
        let mut rng = Rng(0x2222_3333_4444_5555);
        let mut rep = Report::default();
        verify_suffix_window(&mut rng, &mut rep);
        assert_eq!(rep.suffix_window_cases, 1008);
        assert_eq!(rep.suffix_window_overlap_cases, 84);
        assert_eq!(rep.suffix_window_invalid_dist_cases, 4);
    }

    #[test]
    fn test_boundary_active_dom_and_minimality() {
        let mut rng = Rng(0x3333_4444_5555_6666);
        let mut rep = Report::default();
        verify_boundary_active_dom_minimal(&mut rng, &mut rep);
        assert_eq!(rep.boundary_sufficiency_cases, 600);
        assert_eq!(rep.active_dom_cases, 600);
        assert_eq!(rep.minimality_cases, 900);
    }

    #[test]
    fn test_dead_marker_absorption() {
        let mut rng = Rng(0x4444_5555_6666_7777);
        let mut rep = Report::default();
        verify_dead_marker(&mut rng, &mut rep);
        assert_eq!(rep.dead_marker_cases, 750);
        assert_eq!(rep.dead_marker_bot_rejected, 750);
    }

    #[test]
    fn test_short_history_and_malformed_distance() {
        let mut rng = Rng(0x5555_6666_7777_8888);
        let mut rep = Report::default();
        verify_short_history(&mut rng, &mut rep);
        assert!(rep.short_history_cases > 1000);
        assert!(rep.short_history_malformed_cases > 100);
        assert_eq!(rep.short_history_len0_counterexamples, 4);
    }

    #[test]
    fn test_chaining_fallback_and_multi_member() {
        let mut rng = Rng(0x6666_7777_8888_9999);
        let mut rep = Report::default();
        verify_chaining_and_fallback(&mut rng, &mut rep);
        assert!(rep.chaining_cert_cases > 100);
        assert!(rep.chaining_fp_rejected > 50);
        assert!(rep.fallback_merge_cases > 30);
        assert!(rep.block_types_seen[0] > 0);
        assert!(rep.block_types_seen[1] > 0);
        assert!(rep.block_types_seen[2] > 0);
        assert_eq!(rep.multi_member_cases, 20);
    }

    #[test]
    fn test_short_chunk_under_32k_and_exact_short_history_32k() {
        // Real 32 KiB DEFLATE window with a short chunk (< 32 KiB) and overlap copy dist=1..12
        let n = DEFLATE_WINDOW;
        let k = 100;
        let w: Vec<u8> = (0..k).map(|i| (i * 13 + 7) as u8).collect();
        let h = short_hist_fn(n, &w);
        let mut syms = Vec::new();
        for dist in 1..=12usize {
            syms.push(LZ77Symbol::Reference { len: 37, dist });
        }
        let out_sym = resolve_sym(&syms, &init_window(n)).unwrap();
        let phi = extract_window(n, &out_sym);
        // Short chunk: only 444 bytes produced, so most slots still reference incoming window
        assert!(phi.active_dom().len() > n - 1000);
        let applied = apply_opt_slice(&h, &out_sym[n - k..]).unwrap();
        assert_eq!(applied, resolve_lz77(&syms, &w).unwrap());

        // Malformed reference exceeding short history k=100 (but <= 32768)
        let bad = [LZ77Symbol::Reference { len: 3, dist: 101 }];
        assert!(resolve_lz77(&bad, &w).is_none());
        let bad_sym = resolve_sym(&bad, &short_init_window(n, k))
            .and_then(|o| apply_opt_slice(&h, &o[n - k..]));
        assert!(bad_sym.is_none());
    }

    #[test]
    fn test_w2_token_replay() {
        let mut rng = semantics_check::w2::W2Rng(0xA111_B222_C333_D444);
        let mut rep = semantics_check::w2::W2Report::default();
        semantics_check::w2::verify_token_replay(&mut rng, &mut rep);
        assert_eq!(rep.pack_roundtrip_cases, 159);
        assert_eq!(rep.pack_reject_cases, 6);
        assert_eq!(rep.pack_word_bijection_cases, 50_012);
        assert_eq!(rep.sentinel_cases, 12);
        assert_eq!(rep.replay_overlap_cases, 72);
        assert_eq!(rep.replay_stored_cases, 5);
        assert_eq!(rep.replay_invalid_dist_cases, 5);
        assert_eq!(rep.replay_truncation_cases, 6);
        assert_eq!(rep.replay_random_cases, 500);
        assert!(rep.replay_spec_nat_cases > 450);
    }

    #[test]
    fn test_w2_ring_linear() {
        let mut rng = semantics_check::w2::W2Rng(0xB111_C222_D333_E444);
        let mut rep = semantics_check::w2::W2Report::default();
        semantics_check::w2::verify_ring_linear(&mut rng, &mut rep);
        assert_eq!(rep.ring_160k_cases, 8);
        assert_eq!(rep.ring_192k_cases, 8);
        assert!(rep.ring_rewind_events >= 100);
        assert_eq!(rep.ring_short_chunk_cases, 5);
        assert_eq!(rep.ring_invalid_dist_cases, 2);
        assert_eq!(rep.ring_small_fuzz_cases, 200);
    }

    #[test]
    fn test_w2_backward_phi() {
        let mut rng = semantics_check::w2::W2Rng(0xC111_D222_E333_F444);
        let mut rep = semantics_check::w2::W2Report::default();
        semantics_check::w2::verify_backward_phi(&mut rng, &mut rep);
        assert_eq!(rep.phi_full_checkpoint_cases, 4);
        assert_eq!(rep.phi_overlap_cases, 12);
        assert_eq!(rep.phi_stored_cases, 3);
        assert_eq!(rep.phi_short_history_cases, 5);
        assert!(rep.phi_remap_strict_checks > 10_000);
        assert_eq!(rep.phi_random_cases, 300);
    }

    #[test]
    fn test_w2_stream_integrity() {
        let mut rng = semantics_check::w2::W2Rng(0xD111_E222_F333_0444);
        let mut rep = semantics_check::w2::W2Report::default();
        semantics_check::w2::verify_stream_integrity(&mut rng, &mut rep);
        assert_eq!(rep.crc_combine_cases, 400);
        assert_eq!(rep.crc_assoc_cases, 500);
        assert_eq!(rep.crc_fold_cases, 33);
        assert_eq!(rep.isize_wrap_cases, 6);
        assert_eq!(rep.trailer_cases, 200);
        assert_eq!(rep.concat_valid_cases, 3);
        assert_eq!(rep.concat_garbage_rejected, 12);
        assert!(rep.concat_trunc_rejected > 150);
        assert_eq!(rep.concat_corrupt_rejected, 24);
    }

    #[test]
    fn test_strengthened_wave5_composition() {
        let mut rng = semantics_check::strengthened::StRng(0xE111_F222_0333_1444);
        let mut rep = semantics_check::strengthened::StrengthenedReport::default();
        semantics_check::strengthened::verify_wave5_composition(&mut rng, &mut rep);
        assert_eq!(rep.w5_direct_after_death_cases, 300);
        assert_eq!(rep.w5_window_indep_cases, 300);
        assert_eq!(rep.w5_crc_combine_cases, 300);
        assert_eq!(rep.w5_split_direct_cases, 200);
        assert_eq!(rep.w5_l2_copy_sweep_cases, 32 * 256);
        assert_eq!(rep.w5_l2_copy_random_cases, 300);
        assert!(rep.w5_zero_pad_cases > 1000);
    }

    #[test]
    fn test_strengthened_ring_linear() {
        let mut rng = semantics_check::strengthened::StRng(0xE222_F333_0444_1555);
        let mut rep = semantics_check::strengthened::StrengthenedReport::default();
        semantics_check::strengthened::verify_ring_linear(&mut rng, &mut rep);
        assert!(rep.ring_tight_bound_cases > 500);
        assert_eq!(rep.ring_len_bound_cases, 250);
        assert_eq!(rep.ring_items_large_cases, 4);
        assert_eq!(rep.ring_items_fuzz_cases, 13 * 20);
    }

    #[test]
    fn test_strengthened_backward_phi() {
        let mut rng = semantics_check::strengthened::StRng(0xE333_F444_0555_1666);
        let mut rep = semantics_check::strengthened::StrengthenedReport::default();
        semantics_check::strengthened::verify_backward_phi(&mut rng, &mut rep);
        assert_eq!(rep.phi_checkpoint_search_cases, 150);
        assert!(rep.phi_checked_valid_cases > 10_000);
        assert!(rep.phi_checked_bot_cases > 80);
        assert_eq!(rep.phi_checked_invalid_dist_cases, 4);
        assert_eq!(rep.phi_checked_oob_cases, 600);
    }

    #[test]
    fn test_strengthened_token_replay() {
        let mut rng = semantics_check::strengthened::StRng(0xE444_F555_0666_1777);
        let mut rep = semantics_check::strengthened::StrengthenedReport::default();
        semantics_check::strengthened::verify_token_replay(&mut rng, &mut rep);
        assert_eq!(rep.tr_canonical_cases, 408);
        assert_eq!(rep.tr_lit0_noop_cases, 50);
        assert_eq!(rep.tr_exact_lit_need_cases, 408);
        assert_eq!(rep.tr_exact_reject_cases, 400);
        assert_eq!(rep.tr_decode_roundtrip_cases, 400);
    }

    #[test]
    fn test_strengthened_composition_stream_and_bitdecoder() {
        let mut rng = semantics_check::strengthened::StRng(0xE555_F666_0777_1888);
        let mut rep = semantics_check::strengthened::StrengthenedReport::default();
        semantics_check::strengthened::verify_composition_stream_and_bitdecoder(
            &mut rng,
            &mut rep,
        );
        assert_eq!(rep.comp_pipeline_cases, 80);
        assert_eq!(rep.comp_window_map_cases, 240);
        assert_eq!(rep.si_u32_le_cases, 10);
        assert_eq!(rep.si_trailer_cases, 200);
        assert_eq!(rep.bd_diff_cases, 81);
        assert_eq!(rep.bd_reserved_reject_cases, 6);
        assert_eq!(rep.bd_vector_checks, 3);
        assert_eq!(rep.bd_rfc1952_header_cases, 17);
        assert!(rep.bd_rfc1952_reject_cases > 25);
    }

    #[test]
    fn test_dynamic_rfc_huffman_twin() {
        let mut rep = semantics_check::dynamic_rfc::DynamicRfcReport::default();
        semantics_check::dynamic_rfc::verify_huffman_twin(&mut rep);
        assert_eq!(rep.huff_valid_cases, 9);
        assert_eq!(rep.huff_reject_cases, 21);
        assert!(rep.huff_roundtrip_entries > 300);
    }

    #[test]
    fn test_dynamic_rfc_valid_streams_and_vectors() {
        let mut rng = semantics_check::dynamic_rfc::DynRng(0xF111_2222_3333_4444);
        let mut rep = semantics_check::dynamic_rfc::DynamicRfcReport::default();
        semantics_check::dynamic_rfc::verify_dynamic_valid_suite(&mut rng, &mut rep);
        assert_eq!(rep.dyn_writer_cases, 66);
        assert_eq!(rep.dyn_overlap_cases, 32);
        assert_eq!(rep.dyn_handcrafted_cases, 7);
        assert_eq!(rep.lean_vector_cases, 4);
        assert_eq!(rep.rfc1952_header_cases, 4);
    }

    #[test]
    fn test_dynamic_rfc_malformed_rejection() {
        let mut rep = semantics_check::dynamic_rfc::DynamicRfcReport::default();
        semantics_check::dynamic_rfc::verify_malformed_suite(&mut rep);
        assert_eq!(rep.lean_negative_vector_cases, 5);
        assert_eq!(rep.malformed_reject_cases, 42);
    }

    #[test]
    fn test_dynamic_rfc_w5_dispatch_parity() {
        let mut rng = semantics_check::dynamic_rfc::DynRng(0xF222_3333_4444_5555);
        let mut rep = semantics_check::dynamic_rfc::DynamicRfcReport::default();
        semantics_check::dynamic_rfc::verify_w5_dispatch_parity(&mut rng, &mut rep);
        assert_eq!(rep.dispatch_select_cases, 8);
        assert_eq!(rep.dispatch_valid_parity_cases, 180);
        assert_eq!(rep.dispatch_malformed_parity_cases, 60);
        assert!(rep.dispatch_rewind_events > 0);
    }
}
