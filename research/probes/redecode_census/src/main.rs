mod census;
mod fast;
mod gz;
mod rand_test;
mod ring;

use census::{hist_stats, percentile_f64, percentile_usize, CensusDecoder, MATCH_LEN_LABELS};
use fast::Decoder;
use gz::{find_and_chain, load_gz, ChunkRange, FinderStats, GzMember, WINDOW};
use ring::RingDecoder;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::hint::black_box;
use std::time::Instant;

const CHUNK_SIZES: [usize; 4] = [256 * 1024, 512 * 1024, 1024 * 1024, 2 * 1024 * 1024];

const CORPORA: [(&str, &str); 4] = [
    ("wd-256", "wd-256.json.gz"),
    ("wd-64", "wd-64.json.gz"),
    ("source", "source.tar.gz"),
    ("binary", "binary.tar.gz"),
];

const CORPORA_RAW: [(&str, &str); 4] = [
    ("wd-256", "wd-256.json"),
    ("wd-64", "wd-64.json"),
    ("source", "source.tar"),
    ("binary", "binary.tar"),
];

fn verify_corpus_chunks(
    label: &str,
    gz: &GzMember,
    chunks: &[ChunkRange],
) -> Result<usize, String> {
    let mut full_dec = Decoder::default();
    let mut ring_dec = RingDecoder::default();
    let mut out_u16: Vec<u16> = Vec::with_capacity(WINDOW + (1 << 20));
    let mut phi_ring = [0u16; WINDOW];
    let mut checked = 0usize;

    for (k, c) in chunks.iter().enumerate().skip(1) {
        let stop = if c.finished { u64::MAX } else { c.end };
        out_u16.clear();
        out_u16.resize(WINDOW, 0);
        for (i, v) in out_u16[..WINDOW].iter_mut().enumerate() {
            *v = 256 + i as u16;
        }
        let r_full = full_dec
            .run::<u16>(&gz.data, c.start, &mut out_u16, WINDOW, stop)
            .map_err(|e| format!("{label} chunk {k}: full err: {e}"))?;
        let full_len = r_full.o - WINDOW;
        let full_phi = &out_u16[r_full.o - WINDOW..r_full.o];

        let r_ring = ring_dec
            .run(&gz.data, c.start, stop, &mut phi_ring)
            .map_err(|e| format!("{label} chunk {k}: ring err: {e}"))?;

        if r_ring.len != full_len
            || r_ring.end_bitpos != r_full.end_bitpos
            || r_ring.finished != r_full.finished
            || phi_ring[..] != *full_phi
        {
            return Err(format!(
                "{label} chunk {k}: mismatch (len {} vs {}, bp {} vs {}, fin {} vs {})",
                r_ring.len,
                full_len,
                r_ring.end_bitpos,
                r_full.end_bitpos,
                r_ring.finished,
                r_full.finished
            ));
        }
        checked += 1;
    }
    Ok(checked)
}

fn cmd_verify(corpora_dir: &str) -> Result<(), String> {
    let (checks, short_chunks, multi_slide) = rand_test::run_random_suite(500)?;
    println!(
        "random_suite: PASS ({checks} checks over 500 streams; {short_chunks} short <32KiB, {multi_slide} multi-slide)"
    );

    let mut total_corpus_chunks = 0usize;
    for &(name, file) in &CORPORA {
        let path = format!("{corpora_dir}/{file}");
        let gz = load_gz(&path)?;
        for &cs in &CHUNK_SIZES {
            let (chunks, fstats) = find_and_chain(&gz, cs).map_err(|e| e.to_string())?;
            let n = verify_corpus_chunks(&format!("{name}@{cs}"), &gz, &chunks)?;
            total_corpus_chunks += n;
            println!(
                "exact_check {name} cs={}KiB: PASS ({n} spec chunks, {} total, fp={})",
                cs / 1024,
                chunks.len(),
                fstats.false_positives
            );
        }
    }
    println!("ALL_EXACT_CHECKS_PASS total_spec_chunks={total_corpus_chunks}");
    Ok(())
}

fn json_finder(f: &FinderStats) -> String {
    let pre_rate = if f.bits_scanned > 0 {
        f.precheck_passes as f64 / f.bits_scanned as f64
    } else {
        0.0
    };
    let hok_of_pre = if f.precheck_passes > 0 {
        f.header_ok_passes as f64 / f.precheck_passes as f64
    } else {
        0.0
    };
    let hok_of_bits = if f.bits_scanned > 0 {
        f.header_ok_passes as f64 / f.bits_scanned as f64
    } else {
        0.0
    };
    let scan_bytes_per_range = if f.ranges_searched > 0 {
        (f.bits_scanned as f64 / 8.0) / f.ranges_searched as f64
    } else {
        0.0
    };
    format!(
        "{{\"ranges_searched\":{},\"candidates_found\":{},\"bits_scanned\":{},\"bytes_scanned_per_chunk\":{:.2},\"precheck_passes\":{},\"precheck_pass_rate\":{:.8e},\"header_ok_calls\":{},\"header_ok_passes\":{},\"header_ok_rate_of_precheck\":{:.6},\"header_ok_rate_of_bits\":{:.8e},\"false_positives\":{},\"skipped_after_fp\":{}}}",
        f.ranges_searched,
        f.candidates_found,
        f.bits_scanned,
        scan_bytes_per_range,
        f.precheck_passes,
        pre_rate,
        f.header_ok_calls,
        f.header_ok_passes,
        hok_of_pre,
        hok_of_bits,
        f.false_positives,
        f.skipped_after_fp
    )
}

fn cmd_census(corpora_dir: &str, out_json: &str) -> Result<(), String> {
    let mut cdec = CensusDecoder::default();
    let mut ring_dec = RingDecoder::default();
    let mut full_dec = Decoder::default();
    let mut out_u16: Vec<u16> = Vec::with_capacity(WINDOW + (1 << 20));
    let mut phi_ring = [0u16; WINDOW];

    let mut entries_json = Vec::new();

    for (idx, &(name, file)) in CORPORA.iter().enumerate() {
        let path = format!("{corpora_dir}/{file}");
        let gz = load_gz(&path)?;
        let raw_len = std::fs::metadata(format!("{corpora_dir}/{}", CORPORA_RAW[idx].1))
            .map(|m| m.len())
            .unwrap_or(gz.raw_len_mod32 as u64);

        for &cs in &CHUNK_SIZES {
            let (chunks, fstats) = find_and_chain(&gz, cs).map_err(|e| e.to_string())?;
            let mut spec_chunks = 0usize;
            let mut short_chunks = 0usize;

            let mut blocks_stored = 0u64;
            let mut blocks_fixed = 0u64;
            let mut blocks_dynamic = 0u64;
            let mut all_block_sizes: Vec<usize> = Vec::new();

            let mut total_bytes = 0u64;
            let mut total_pre_tail_bytes = 0u64;
            let mut total_literals = 0u64;
            let mut total_matches = 0u64;
            let mut total_match_bytes = 0u64;
            let mut match_len_hist = [0u64; 12];
            let mut dist_eq_1 = 0u64;
            let mut dist_lt_8 = 0u64;
            let mut dist_lt_len = 0u64;

            let mut total_markers = 0u64;
            let mut total_marker_matches = 0u64;
            let mut total_marker_runs = 0u64;
            let mut run_len_hist: BTreeMap<u32, u64> = BTreeMap::new();

            let mut body_win_refs_vec: Vec<usize> = Vec::new();
            let mut phi_active_dom_vec: Vec<usize> = Vec::new();
            let mut phi_marker_frac_vec: Vec<f64> = Vec::new();
            let mut chunk_marker_frac_vec: Vec<f64> = Vec::new();

            let mut dead_before_phi = 0usize;
            let mut dead_before_end = 0usize;
            let mut dead_phi_offsets: Vec<usize> = Vec::new();
            let mut dead_phi_fracs: Vec<f64> = Vec::new();
            let mut last_marker_fracs: Vec<f64> = Vec::new();

            let mut reach_bytes = 0u64;
            let mut reach_pre_tail_bytes = 0u64;
            let mut reach_tokens = 0u64;
            let mut reach_lit_tokens = 0u64;
            let mut reach_match_tokens = 0u64;
            let mut reach_byte_fracs: Vec<f64> = Vec::new();
            let mut reach_pre_tail_fracs: Vec<f64> = Vec::new();
            let mut reach_tok_fracs: Vec<f64> = Vec::new();

            // Also record chunk 0 blocks in a separate summary for completeness
            let mut c0_blocks_stored = 0u64;
            let mut c0_blocks_fixed = 0u64;
            let mut c0_blocks_dynamic = 0u64;

            for (k, c) in chunks.iter().enumerate() {
                let stop = if c.finished { u64::MAX } else { c.end };
                if k == 0 {
                    let cc = cdec
                        .run_chunk(&gz.data, c.start, stop)
                        .map_err(|e| format!("{name}@{cs} chunk 0: {e}"))?;
                    c0_blocks_stored = cc.blocks_stored;
                    c0_blocks_fixed = cc.blocks_fixed;
                    c0_blocks_dynamic = cc.blocks_dynamic;
                    continue;
                }

                let cc = cdec
                    .run_chunk(&gz.data, c.start, stop)
                    .map_err(|e| format!("{name}@{cs} chunk {k}: {e}"))?;

                // Exact-check ring and full u16 against census decoder on EVERY speculative chunk
                let r_ring = ring_dec
                    .run(&gz.data, c.start, stop, &mut phi_ring)
                    .map_err(|e| format!("{name}@{cs} chunk {k} ring: {e}"))?;
                out_u16.clear();
                out_u16.resize(WINDOW, 0);
                for (i, v) in out_u16[..WINDOW].iter_mut().enumerate() {
                    *v = 256 + i as u16;
                }
                let r_full = full_dec
                    .run::<u16>(&gz.data, c.start, &mut out_u16, WINDOW, stop)
                    .map_err(|e| format!("{name}@{cs} chunk {k} full: {e}"))?;

                let full_phi = &out_u16[r_full.o - WINDOW..r_full.o];
                if r_ring.len != cc.len
                    || r_full.o - WINDOW != cc.len
                    || r_ring.end_bitpos != cc.end_bitpos
                    || r_full.end_bitpos != cc.end_bitpos
                    || r_ring.finished != cc.finished
                    || r_full.finished != cc.finished
                    || phi_ring[..] != cc.phi[..]
                    || full_phi != &cc.phi[..]
                {
                    let ring_diff = phi_ring.iter().zip(cc.phi.iter()).position(|(a, b)| a != b);
                    let full_diff = full_phi.iter().zip(cc.phi.iter()).position(|(a, b)| a != b);
                    return Err(format!(
                        "EXACT MISMATCH on {name}@{cs} chunk {k}: len(r={},f={},c={}) bp(r={},f={},c={}) fin(r={},f={},c={}) slides={} ring_diff={:?} full_diff={:?}",
                        r_ring.len,
                        r_full.o - WINDOW,
                        cc.len,
                        r_ring.end_bitpos,
                        r_full.end_bitpos,
                        cc.end_bitpos,
                        r_ring.finished,
                        r_full.finished,
                        cc.finished,
                        r_ring.slides,
                        ring_diff.map(|i| (i, phi_ring[i], cc.phi[i])),
                        full_diff.map(|i| (i, full_phi[i], cc.phi[i])),
                    ));
                }

                spec_chunks += 1;
                if cc.len < WINDOW {
                    short_chunks += 1;
                }
                blocks_stored += cc.blocks_stored;
                blocks_fixed += cc.blocks_fixed;
                blocks_dynamic += cc.blocks_dynamic;
                all_block_sizes.extend_from_slice(&cc.block_sizes);

                total_bytes += cc.len as u64;
                total_pre_tail_bytes += cc.pre_tail_bytes;
                total_literals += cc.literals;
                total_matches += cc.matches;
                total_match_bytes += cc.match_bytes;
                for i in 0..12 {
                    match_len_hist[i] += cc.match_len_hist[i];
                }
                dist_eq_1 += cc.dist_eq_1;
                dist_lt_8 += cc.dist_lt_8;
                dist_lt_len += cc.dist_lt_len;

                total_markers += cc.markers;
                total_marker_matches += cc.marker_matches;
                total_marker_runs += cc.marker_runs;
                for (&rl, &cnt) in &cc.run_len_hist {
                    *run_len_hist.entry(rl).or_insert(0) += cnt;
                }

                body_win_refs_vec.push(cc.body_win_refs);
                phi_active_dom_vec.push(cc.phi_active_dom);
                phi_marker_frac_vec.push(cc.phi_markers as f64 / WINDOW as f64);
                if cc.len > 0 {
                    chunk_marker_frac_vec.push(cc.markers as f64 / cc.len as f64);
                }

                if cc.phi_markers == 0 {
                    dead_before_phi += 1;
                    if let Some(lm) = cc.last_marker {
                        dead_phi_offsets.push(lm);
                        if cc.len > 0 {
                            dead_phi_fracs.push(lm as f64 / cc.len as f64);
                        }
                    } else {
                        dead_phi_offsets.push(0);
                        dead_phi_fracs.push(0.0);
                    }
                }
                match cc.last_marker {
                    None => {
                        dead_before_end += 1;
                        last_marker_fracs.push(0.0);
                    }
                    Some(lm) => {
                        if lm + 1 < cc.len {
                            dead_before_end += 1;
                        }
                        if cc.len > 0 {
                            last_marker_fracs.push(lm as f64 / cc.len as f64);
                        }
                    }
                }

                reach_bytes += cc.reachable_bytes;
                reach_pre_tail_bytes += cc.reachable_pre_tail_bytes;
                reach_tokens += cc.reachable_tokens;
                reach_lit_tokens += cc.reachable_lit_tokens;
                reach_match_tokens += cc.reachable_match_tokens;
                if cc.len > 0 {
                    reach_byte_fracs.push(cc.reachable_bytes as f64 / cc.len as f64);
                }
                if cc.pre_tail_bytes > 0 {
                    reach_pre_tail_fracs
                        .push(cc.reachable_pre_tail_bytes as f64 / cc.pre_tail_bytes as f64);
                }
                let c_toks = cc.literals + cc.matches;
                if c_toks > 0 {
                    reach_tok_fracs.push(cc.reachable_tokens as f64 / c_toks as f64);
                }
            }

            all_block_sizes.sort_unstable();
            body_win_refs_vec.sort_unstable();
            phi_active_dom_vec.sort_unstable();
            phi_marker_frac_vec.sort_by(|a, b| a.partial_cmp(b).unwrap());
            chunk_marker_frac_vec.sort_by(|a, b| a.partial_cmp(b).unwrap());
            dead_phi_offsets.sort_unstable();
            dead_phi_fracs.sort_by(|a, b| a.partial_cmp(b).unwrap());
            last_marker_fracs.sort_by(|a, b| a.partial_cmp(b).unwrap());
            reach_byte_fracs.sort_by(|a, b| a.partial_cmp(b).unwrap());
            reach_pre_tail_fracs.sort_by(|a, b| a.partial_cmp(b).unwrap());
            reach_tok_fracs.sort_by(|a, b| a.partial_cmp(b).unwrap());

            let block_mean = if !all_block_sizes.is_empty() {
                all_block_sizes.iter().map(|&x| x as u128).sum::<u128>() as f64
                    / all_block_sizes.len() as f64
            } else {
                0.0
            };
            let (run_cnt, run_mean, run_p50, run_p90) = hist_stats(&run_len_hist);
            debug_assert_eq!(run_cnt, total_marker_runs);
            let total_tokens = total_literals + total_matches;
            let div = |a: u64, b: u64| if b > 0 { a as f64 / b as f64 } else { 0.0 };
            let mean_u = |v: &[usize]| {
                if v.is_empty() {
                    0.0
                } else {
                    v.iter().map(|&x| x as f64).sum::<f64>() / v.len() as f64
                }
            };
            let mean_f = |v: &[f64]| {
                if v.is_empty() {
                    0.0
                } else {
                    v.iter().sum::<f64>() / v.len() as f64
                }
            };

            let mut hist_json = String::from("{");
            for (i, label) in MATCH_LEN_LABELS.iter().enumerate() {
                if i > 0 {
                    hist_json.push(',');
                }
                let _ = write!(hist_json, "\"{label}\":{}", match_len_hist[i]);
            }
            hist_json.push('}');

            let entry = format!(
                concat!(
                    "{{\"corpus\":\"{}\",\"comp_bytes\":{},\"raw_bytes\":{},\"chunk_bytes\":{},",
                    "\"chunks_total\":{},\"chunks_speculative\":{},\"short_chunks_lt_32k\":{},",
                    "\"chunk0_blocks\":{{\"stored\":{},\"fixed\":{},\"dynamic\":{}}},",
                    "\"blocks\":{{\"stored\":{},\"fixed\":{},\"dynamic\":{},\"out_bytes_mean\":{:.1},\"out_bytes_p50\":{:.1},\"out_bytes_p90\":{:.1}}},",
                    "\"lz77\":{{\"out_bytes\":{},\"tokens\":{},\"literals\":{},\"matches\":{},\"match_bytes\":{},",
                    "\"symbols_per_byte\":{:.6},\"literal_byte_share\":{:.6},\"literal_token_share\":{:.6},",
                    "\"match_byte_share\":{:.6},\"match_token_share\":{:.6},",
                    "\"dist_eq_1\":{},\"dist_eq_1_frac\":{:.6},\"dist_lt_8\":{},\"dist_lt_8_frac\":{:.6},",
                    "\"dist_lt_len\":{},\"dist_lt_len_frac\":{:.6},\"match_len_hist\":{}}},",
                    "\"markers\":{{\"total_markers\":{},\"density\":{:.6},",
                    "\"chunk_density_mean\":{:.6},\"chunk_density_p50\":{:.6},\"chunk_density_p90\":{:.6},",
                    "\"marker_matches\":{},\"marker_match_frac\":{:.6},",
                    "\"runs\":{},\"run_len_mean\":{:.3},\"run_len_p50\":{:.1},\"run_len_p90\":{:.1},",
                    "\"body_win_refs_mean\":{:.1},\"body_win_refs_p50\":{:.1},\"body_win_refs_p90\":{:.1},",
                    "\"phi_active_dom_mean\":{:.1},\"phi_active_dom_p50\":{:.1},\"phi_active_dom_p90\":{:.1},",
                    "\"phi_marker_frac_mean\":{:.6},\"phi_marker_frac_p50\":{:.6},\"phi_marker_frac_p90\":{:.6},",
                    "\"dead_before_phi_chunks\":{},\"dead_before_phi_frac\":{:.6},",
                    "\"dead_before_end_chunks\":{},\"dead_before_end_frac\":{:.6},",
                    "\"dead_phi_offset_p50\":{:.1},\"dead_phi_offset_p90\":{:.1},",
                    "\"dead_phi_rel_p50\":{:.6},\"dead_phi_rel_p90\":{:.6},",
                    "\"last_marker_rel_p50\":{:.6},\"last_marker_rel_p90\":{:.6}}},",
                    "\"backward_reachability\":{{\"reachable_bytes\":{},\"reachable_byte_frac_pooled\":{:.6},",
                    "\"reachable_byte_frac_mean\":{:.6},\"reachable_byte_frac_p50\":{:.6},\"reachable_byte_frac_p90\":{:.6},",
                    "\"pre_tail_bytes\":{},\"reachable_pre_tail_bytes\":{},\"reachable_pre_tail_frac_pooled\":{:.6},",
                    "\"reachable_pre_tail_frac_mean\":{:.6},\"reachable_pre_tail_frac_p50\":{:.6},\"reachable_pre_tail_frac_p90\":{:.6},",
                    "\"reachable_tokens\":{},\"reachable_token_frac_pooled\":{:.6},",
                    "\"reachable_token_frac_mean\":{:.6},\"reachable_token_frac_p50\":{:.6},\"reachable_token_frac_p90\":{:.6},",
                    "\"reachable_lit_token_frac\":{:.6},\"reachable_match_token_frac\":{:.6}}},",
                    "\"finder\":{}}}"
                ),
                name,
                gz.body_end - gz.body,
                raw_len,
                cs,
                chunks.len(),
                spec_chunks,
                short_chunks,
                c0_blocks_stored,
                c0_blocks_fixed,
                c0_blocks_dynamic,
                blocks_stored,
                blocks_fixed,
                blocks_dynamic,
                block_mean,
                percentile_usize(&all_block_sizes, 0.5),
                percentile_usize(&all_block_sizes, 0.9),
                total_bytes,
                total_tokens,
                total_literals,
                total_matches,
                total_match_bytes,
                div(total_tokens, total_bytes),
                div(total_literals, total_bytes),
                div(total_literals, total_tokens),
                div(total_match_bytes, total_bytes),
                div(total_matches, total_tokens),
                dist_eq_1,
                div(dist_eq_1, total_matches),
                dist_lt_8,
                div(dist_lt_8, total_matches),
                dist_lt_len,
                div(dist_lt_len, total_matches),
                hist_json,
                total_markers,
                div(total_markers, total_bytes),
                mean_f(&chunk_marker_frac_vec),
                percentile_f64(&chunk_marker_frac_vec, 0.5),
                percentile_f64(&chunk_marker_frac_vec, 0.9),
                total_marker_matches,
                div(total_marker_matches, total_matches),
                run_cnt,
                run_mean,
                run_p50,
                run_p90,
                mean_u(&body_win_refs_vec),
                percentile_usize(&body_win_refs_vec, 0.5),
                percentile_usize(&body_win_refs_vec, 0.9),
                mean_u(&phi_active_dom_vec),
                percentile_usize(&phi_active_dom_vec, 0.5),
                percentile_usize(&phi_active_dom_vec, 0.9),
                mean_f(&phi_marker_frac_vec),
                percentile_f64(&phi_marker_frac_vec, 0.5),
                percentile_f64(&phi_marker_frac_vec, 0.9),
                dead_before_phi,
                if spec_chunks > 0 {
                    dead_before_phi as f64 / spec_chunks as f64
                } else {
                    0.0
                },
                dead_before_end,
                if spec_chunks > 0 {
                    dead_before_end as f64 / spec_chunks as f64
                } else {
                    0.0
                },
                percentile_usize(&dead_phi_offsets, 0.5),
                percentile_usize(&dead_phi_offsets, 0.9),
                percentile_f64(&dead_phi_fracs, 0.5),
                percentile_f64(&dead_phi_fracs, 0.9),
                percentile_f64(&last_marker_fracs, 0.5),
                percentile_f64(&last_marker_fracs, 0.9),
                reach_bytes,
                div(reach_bytes, total_bytes),
                mean_f(&reach_byte_fracs),
                percentile_f64(&reach_byte_fracs, 0.5),
                percentile_f64(&reach_byte_fracs, 0.9),
                total_pre_tail_bytes,
                reach_pre_tail_bytes,
                div(reach_pre_tail_bytes, total_pre_tail_bytes),
                mean_f(&reach_pre_tail_fracs),
                percentile_f64(&reach_pre_tail_fracs, 0.5),
                percentile_f64(&reach_pre_tail_fracs, 0.9),
                reach_tokens,
                div(reach_tokens, total_tokens),
                mean_f(&reach_tok_fracs),
                percentile_f64(&reach_tok_fracs, 0.5),
                percentile_f64(&reach_tok_fracs, 0.9),
                div(reach_lit_tokens, total_literals),
                div(reach_match_tokens, total_matches),
                json_finder(&fstats)
            );
            println!(
                "census {name} cs={}KiB: spec={spec_chunks} exact=OK markers={:.3} activeDom={:.0} deadPhi={}/{} reachB={:.3} reachPre={:.3} reachTok={:.3} fp={}",
                cs / 1024,
                div(total_markers, total_bytes),
                mean_u(&phi_active_dom_vec),
                dead_before_phi,
                spec_chunks,
                div(reach_bytes, total_bytes),
                div(reach_pre_tail_bytes, total_pre_tail_bytes),
                div(reach_tokens, total_tokens),
                fstats.false_positives
            );
            entries_json.push(entry);
        }
    }

    let json = format!("[\n{}\n]\n", entries_json.join(",\n"));
    std::fs::write(out_json, json).map_err(|e| format!("write {out_json}: {e}"))?;
    println!("wrote {out_json}");
    Ok(())
}

struct BenchSetup {
    gz: GzMember,
    spec_chunks: Vec<ChunkRange>,
    windows: Vec<[u8; WINDOW]>, // true known window before each spec_chunk
    total_spec_bytes: usize,
    max_chunk_bytes: usize,
}

fn prepare_bench(gz_path: &str, raw_path: &str, chunk_bytes: usize) -> Result<BenchSetup, String> {
    let gz = load_gz(gz_path)?;
    let raw = std::fs::read(raw_path).map_err(|e| format!("read {raw_path}: {e}"))?;
    let (chunks, fstats) = find_and_chain(&gz, chunk_bytes).map_err(|e| e.to_string())?;
    if chunks.len() < 2 {
        return Err(format!(
            "{gz_path} @ {chunk_bytes}: only {} chunk(s), need >= 2 for speculative bench",
            chunks.len()
        ));
    }
    let spec_chunks: Vec<ChunkRange> = chunks.into_iter().skip(1).collect();
    let mut windows = Vec::with_capacity(spec_chunks.len());
    let mut total_spec_bytes = 0usize;
    let mut max_chunk_bytes = 0usize;
    for c in &spec_chunks {
        let mut w = [0u8; WINDOW];
        if c.raw_start >= WINDOW {
            w.copy_from_slice(&raw[c.raw_start - WINDOW..c.raw_start]);
        } else {
            let have = c.raw_start;
            w[WINDOW - have..].copy_from_slice(&raw[..have]);
        }
        windows.push(w);
        total_spec_bytes += c.raw_len;
        max_chunk_bytes = max_chunk_bytes.max(c.raw_len);
    }

    // Pre-flight exact check against raw reference and between u16_full and u16_ring
    let mut dec = Decoder::default();
    let mut rdec = RingDecoder::default();
    let mut out_u8 = vec![0u8; WINDOW + max_chunk_bytes + (1 << 20) + 16];
    let mut out_u16 = vec![0u16; WINDOW + max_chunk_bytes + (1 << 20) + 16];
    let mut phi = [0u16; WINDOW];
    for (i, c) in spec_chunks.iter().enumerate() {
        let stop = if c.finished { u64::MAX } else { c.end };
        out_u8[..WINDOW].copy_from_slice(&windows[i]);
        let ru8 = dec
            .run::<u8>(&gz.data, c.start, &mut out_u8, WINDOW, stop)
            .map_err(|e| e.to_string())?;
        if ru8.o - WINDOW != c.raw_len
            || out_u8[WINDOW..ru8.o] != raw[c.raw_start..c.raw_start + c.raw_len]
        {
            return Err(format!("u8_direct mismatch on chunk {}", i + 1));
        }

        for (j, v) in out_u16[..WINDOW].iter_mut().enumerate() {
            *v = 256 + j as u16;
        }
        let ru16 = dec
            .run::<u16>(&gz.data, c.start, &mut out_u16, WINDOW, stop)
            .map_err(|e| e.to_string())?;
        let rr = rdec
            .run(&gz.data, c.start, stop, &mut phi)
            .map_err(|e| e.to_string())?;
        if rr.len != ru16.o - WINDOW
            || rr.end_bitpos != ru16.end_bitpos
            || rr.finished != ru16.finished
            || phi[..] != out_u16[ru16.o - WINDOW..ru16.o]
        {
            return Err(format!("u16_ring mismatch on chunk {}", i + 1));
        }
    }
    eprintln!(
        "preflight OK: {} spec chunks, {} bytes, fp={}, max_chunk={}",
        spec_chunks.len(),
        total_spec_bytes,
        fstats.false_positives,
        max_chunk_bytes
    );

    Ok(BenchSetup {
        gz,
        spec_chunks,
        windows,
        total_spec_bytes,
        max_chunk_bytes,
    })
}

fn run_arm(
    arm: &str,
    setup: &BenchSetup,
    dec: &mut Decoder,
    rdec: &mut RingDecoder,
    out_u8: &mut Vec<u8>,
    out_u16: &mut Vec<u16>,
    phi: &mut [u16; WINDOW],
) -> u64 {
    let mut chk = 0u64;
    match arm {
        "none" => {}
        "u8_direct" => {
            for (i, c) in setup.spec_chunks.iter().enumerate() {
                let stop = if c.finished { u64::MAX } else { c.end };
                out_u8[..WINDOW].copy_from_slice(&setup.windows[i]);
                let r = dec
                    .run::<u8>(&setup.gz.data, c.start, out_u8, WINDOW, stop)
                    .unwrap();
                chk = chk.wrapping_add(r.o as u64 ^ out_u8[r.o - 1] as u64);
            }
        }
        "u16_full" => {
            for c in &setup.spec_chunks {
                let stop = if c.finished { u64::MAX } else { c.end };
                for (j, v) in out_u16[..WINDOW].iter_mut().enumerate() {
                    *v = 256 + j as u16;
                }
                let r = dec
                    .run::<u16>(&setup.gz.data, c.start, out_u16, WINDOW, stop)
                    .unwrap();
                chk = chk.wrapping_add(r.o as u64 ^ out_u16[r.o - 1] as u64);
            }
        }
        "u16_ring" => {
            for c in &setup.spec_chunks {
                let stop = if c.finished { u64::MAX } else { c.end };
                let r = rdec.run(&setup.gz.data, c.start, stop, phi).unwrap();
                chk = chk.wrapping_add(r.len as u64 ^ phi[WINDOW - 1] as u64 ^ r.end_bitpos);
            }
        }
        "u16_ring_plus_u8" => {
            for (i, c) in setup.spec_chunks.iter().enumerate() {
                let stop = if c.finished { u64::MAX } else { c.end };
                let rr = rdec.run(&setup.gz.data, c.start, stop, phi).unwrap();
                out_u8[..WINDOW].copy_from_slice(&setup.windows[i]);
                let ru = dec
                    .run::<u8>(&setup.gz.data, c.start, out_u8, WINDOW, stop)
                    .unwrap();
                chk = chk.wrapping_add(
                    rr.len as u64 ^ phi[WINDOW - 1] as u64 ^ ru.o as u64 ^ out_u8[ru.o - 1] as u64,
                );
            }
        }
        other => panic!("unknown arm {other}"),
    }
    black_box(chk)
}

fn log_ratio_ci(num: &[f64], den: &[f64]) -> (f64, f64, f64) {
    assert_eq!(num.len(), den.len());
    let n = num.len() as f64;
    let logs: Vec<f64> = num.iter().zip(den.iter()).map(|(a, b)| (a / b).ln()).collect();
    let mean = logs.iter().sum::<f64>() / n;
    let var = logs.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / (n - 1.0);
    let se = (var / n).sqrt();
    // t_{0.975, df} for common small df
    let t = match num.len() - 1 {
        10 => 2.2281388519649385,
        9 => 2.2621571627409915,
        11 => 2.200985160082949,
        _ => 2.2281388519649385,
    };
    let half = t * se;
    (mean.exp(), (mean - half).exp(), (mean + half).exp())
}

fn cmd_bench(
    gz_path: &str,
    raw_path: &str,
    chunk_bytes: usize,
    timed_rounds: usize,
    out_csv: &str,
) -> Result<(), String> {
    let setup = prepare_bench(gz_path, raw_path, chunk_bytes)?;
    let mut dec = Decoder::default();
    let mut rdec = RingDecoder::default();
    let mut out_u8 = vec![0u8; WINDOW + setup.max_chunk_bytes + (1 << 20) + 16];
    let mut out_u16 = vec![0u16; WINDOW + setup.max_chunk_bytes + (1 << 20) + 16];
    let mut phi = [0u16; WINDOW];

    let arms = ["u8_direct", "u16_full", "u16_ring", "u16_ring_plus_u8"];
    let mut rng_state: u64 = 0x9E37_79B9_7F4A_7C15 ^ (chunk_bytes as u64);
    let mut csv = String::from("round,order_pos,arm,ns,bytes,gbps\n");
    let mut times: BTreeMap<&str, Vec<f64>> = arms.iter().map(|&a| (a, Vec::new())).collect();

    // round 0 = warmup (dropped from stats), rounds 1..=timed_rounds = measured
    for round in 0..=timed_rounds {
        let mut order = arms;
        for i in (1..order.len()).rev() {
            rng_state ^= rng_state << 13;
            rng_state ^= rng_state >> 7;
            rng_state ^= rng_state << 17;
            let j = (rng_state as usize) % (i + 1);
            order.swap(i, j);
        }
        for (pos, &arm) in order.iter().enumerate() {
            let t0 = Instant::now();
            let _ = run_arm(arm, &setup, &mut dec, &mut rdec, &mut out_u8, &mut out_u16, &mut phi);
            let ns = t0.elapsed().as_nanos() as u64;
            let gbps = setup.total_spec_bytes as f64 / ns as f64;
            let _ = writeln!(csv, "{round},{pos},{arm},{ns},{},{gbps:.4}", setup.total_spec_bytes);
            if round > 0 {
                times.get_mut(arm).unwrap().push(ns as f64);
            }
        }
    }

    std::fs::write(out_csv, csv).map_err(|e| format!("write {out_csv}: {e}"))?;

    let build_mode = if cfg!(feature = "unchecked") {
        "unchecked"
    } else {
        "safe"
    };
    println!(
        "=== BENCH ({build_mode}) {gz_path} cs={}KiB chunks={} bytes={} rounds=1..={timed_rounds} ===",
        chunk_bytes / 1024,
        setup.spec_chunks.len(),
        setup.total_spec_bytes
    );
    for &arm in &arms {
        let ts = &times[arm];
        let gbps_gm = (ts
            .iter()
            .map(|&ns| (setup.total_spec_bytes as f64 / ns).ln())
            .sum::<f64>()
            / ts.len() as f64)
            .exp();
        let ms_gm = (ts.iter().map(|&ns| (ns / 1e6).ln()).sum::<f64>() / ts.len() as f64).exp();
        println!("  {arm:18} {ms_gm:8.3} ms  {gbps_gm:6.3} GB/s");
    }
    for (num_a, den_a) in [
        ("u16_ring", "u8_direct"),
        ("u16_full", "u8_direct"),
        ("u16_ring", "u16_full"),
        ("u16_ring_plus_u8", "u8_direct"),
    ] {
        let (gm, lo, hi) = log_ratio_ci(&times[num_a], &times[den_a]);
        println!("  ratio {num_a} / {den_a:10}: {gm:.4}  (95% CI [{lo:.4}, {hi:.4}])");
    }
    Ok(())
}

fn cmd_cg(gz_path: &str, raw_path: &str, chunk_bytes: usize, arm: &str) -> Result<(), String> {
    let setup = prepare_bench(gz_path, raw_path, chunk_bytes)?;
    let mut dec = Decoder::default();
    let mut rdec = RingDecoder::default();
    let mut out_u8 = vec![0u8; WINDOW + setup.max_chunk_bytes + (1 << 20) + 16];
    let mut out_u16 = vec![0u16; WINDOW + setup.max_chunk_bytes + (1 << 20) + 16];
    let mut phi = [0u16; WINDOW];
    let chk = run_arm(arm, &setup, &mut dec, &mut rdec, &mut out_u8, &mut out_u16, &mut phi);
    println!("cg done arm={arm} bytes={} chk={chk}", setup.total_spec_bytes);
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: redecode_census <verify|census|bench|cg> ...");
        std::process::exit(2);
    }
    let res = match args[1].as_str() {
        "verify" => {
            let dir = args.get(2).map(|s| s.as_str()).unwrap_or("/home/antigravity/upigz-corpora");
            cmd_verify(dir)
        }
        "census" => {
            if args.len() < 4 {
                eprintln!("usage: redecode_census census <corpora_dir> <out_json>");
                std::process::exit(2);
            }
            cmd_census(&args[2], &args[3])
        }
        "bench" => {
            if args.len() < 7 {
                eprintln!("usage: redecode_census bench <gz> <raw> <chunk_bytes> <rounds> <out_csv>");
                std::process::exit(2);
            }
            cmd_bench(
                &args[2],
                &args[3],
                args[4].parse().unwrap(),
                args[5].parse().unwrap(),
                &args[6],
            )
        }
        "cg" => {
            if args.len() < 6 {
                eprintln!("usage: redecode_census cg <gz> <raw> <chunk_bytes> <arm>");
                std::process::exit(2);
            }
            cmd_cg(&args[2], &args[3], args[4].parse().unwrap(), &args[5])
        }
        other => Err(format!("unknown subcommand: {other}")),
    };
    if let Err(e) = res {
        eprintln!("ERROR: {e}");
        std::process::exit(1);
    }
}
