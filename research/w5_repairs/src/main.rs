#![forbid(unsafe_code)]
//! CLI harness for Wave 5 cross-cutting defect reproducers, repaired modules, verification,
//! and Valgrind Cachegrind measurements.

use std::env;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use upigz_integration_candidate::m3a::finder::pad_input;
use upigz_integration_candidate::m3a::gzip::parse_header;
use upigz_integration_candidate::m3a::tokens::{RingLinear, TokenDecoder, TokenStream, WINDOW};
use upigz_integration_candidate::m3a::{
    decode_fresh_padded_composed_stats, decode_stream_padded_composed_with_scratch,
    M3aStreamScratch, RewindSize,
};
use upigz_w5_repairs::pipeline_repaired::{decode_direct_repaired, decode_m3a_fresh_repaired};
use upigz_w5_repairs::probes::{
    baseline_finder_stats, build_match_probe, census_tables, lookup_match_probe,
    run_baseline_match_probe, MATCH_PROBES,
};
use upigz_w5_repairs::repaired_finder::FinderConfig;
use upigz_w5_repairs::repaired_replay::{
    replay_u8_repaired_direct_crc_stripe, replay_u8_repaired_direct_crc_stripe_skip0,
    RepairedTokenStream,
};
use upigz_w5_repairs::repaired_tables::{REFILL_BASE, REFILL_HOISTED, REFILL_UNCOND};
use upigz_w5_repairs::verify;

fn corpus_path(name: &str) -> PathBuf {
    let dir = env::var("UPIGZ_CORPORA").expect("set UPIGZ_CORPORA");
    PathBuf::from(dir).join(name)
}

fn usage() -> ! {
    eprintln!(
        "usage: upigz_w5_repairs <subcmd> ...\n\
         subcmds:\n\
           probe-base <probe_name> <none|direct|p1|p2>\n\
           probe-rep  <probe_name> <none|p1|p2_pad|p2_skip0>\n\
           cg-base    <file> <fresh|stream|none> <chunk_bytes>\n\
           cg-rep     <file> <none|rep|rep_skip0> <chunk_bytes> <dyn_budget> <member_aware:0|1>\n\
           cg-direct  <file> <none|base|hoisted|uncond>\n\
           finder-base <file> <chunk_bytes>\n\
           census     <file>...\n\
           verify     [spectest_streams]\n\
           emit-raw   <file> <direct_uncond|m3a_rep>"
    );
    std::process::exit(2);
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        usage();
    }
    match args[1].as_str() {
        "probe-base" => {
            if args.len() != 4 {
                usage();
            }
            let spec = lookup_match_probe(&args[2]).unwrap_or_else(|| {
                eprintln!(
                    "unknown probe '{}'; valid: {:?}",
                    args[2],
                    MATCH_PROBES.iter().map(|p| p.name).collect::<Vec<_>>()
                );
                std::process::exit(2);
            });
            let (n, crc) = run_baseline_match_probe(spec, &args[3]).expect("probe failed");
            println!(
                "PROBE {} phase={} out={} crc={:08x}",
                spec.name, args[3], n, crc
            );
        }
        "probe-rep" => {
            if args.len() != 4 {
                usage();
            }
            let spec = lookup_match_probe(&args[2]).expect("unknown probe");
            let phase = args[3].as_str();
            let (gz, raw, want_crc) = build_match_probe(spec);
            if phase == "none" {
                println!(
                    "PROBE_REP {} phase=none out={} crc={:08x}",
                    spec.name,
                    raw.len(),
                    want_crc
                );
                return;
            }
            let padded = pad_input(&gz);
            let body = parse_header(&gz, 0).expect("hdr");
            let mut dec = TokenDecoder::default();
            let mut tok = TokenStream::default();
            let mut ring = RingLinear::new(RewindSize::R192K);
            let mut phi: Box<[u16; WINDOW]> = vec![0u16; WINDOW].try_into().unwrap();
            dec.run_tokens_fused_lin_start_bce(
                &padded,
                body as u64 * 8,
                u64::MAX,
                &mut tok,
                &mut ring,
                &mut phi,
            )
            .expect("p1");
            tok.finalize_cmds();
            let rtok = RepairedTokenStream::from_token_stream(tok);
            if phase == "p1" {
                println!(
                    "PROBE_REP {} phase=p1 out={} crc={:08x}",
                    spec.name, rtok.out_len, want_crc
                );
                return;
            }
            let win = [0u8; WINDOW];
            let mut out = vec![0u8; rtok.out_len];
            let crc = match phase {
                "p2_pad" => replay_u8_repaired_direct_crc_stripe(&rtok, &win, 0, &mut out),
                "p2_skip0" => replay_u8_repaired_direct_crc_stripe_skip0(&rtok, &win, 0, &mut out),
                _ => usage(),
            }
            .expect("repaired replay");
            assert_eq!(out.len(), raw.len());
            assert_eq!(crc, want_crc);
            println!(
                "PROBE_REP {} phase={} out={} crc={:08x}",
                spec.name,
                phase,
                out.len(),
                crc
            );
        }
        "cg-base" => {
            if args.len() != 5 {
                usage();
            }
            let data = fs::read(corpus_path(&args[2])).expect("read corpus");
            let mode = args[3].as_str();
            let chunk_bytes: usize = args[4].parse().expect("chunk_bytes");
            let padded = pad_input(&data);
            if mode == "none" {
                println!("CG_BASE file={} mode=none bytes={}", args[2], padded.len());
                return;
            }
            if mode == "fresh" {
                let (out, st) = decode_fresh_padded_composed_stats(
                    &padded,
                    data.len(),
                    1,
                    chunk_bytes,
                    RewindSize::R192K,
                )
                .expect("decode fresh");
                println!(
                    "CG_BASE file={} mode=fresh chunk={} out={} members={} chunks={} fp_ret={} crc={:08x}",
                    args[2], chunk_bytes, out.len(), st.members, st.chunks_found, st.fp_recoveries, st.crc32_last
                );
            } else if mode == "stream" {
                let mut sink = Vec::new();
                let mut sc = M3aStreamScratch::default();
                let st = decode_stream_padded_composed_with_scratch(
                    &padded,
                    data.len(),
                    1,
                    chunk_bytes,
                    3,
                    RewindSize::R192K,
                    &mut sink,
                    &mut sc,
                )
                .expect("decode stream");
                println!(
                    "CG_BASE file={} mode=stream chunk={} out={} members={} chunks={} fp_ret={} crc={:08x}",
                    args[2], chunk_bytes, st.out_bytes, st.members, st.chunks_found, st.fp_recoveries, st.crc32_last
                );
            } else {
                usage();
            }
        }
        "cg-rep" => {
            if args.len() != 7 {
                usage();
            }
            let data = fs::read(corpus_path(&args[2])).expect("read corpus");
            let mode = args[3].as_str();
            let chunk_bytes: usize = args[4].parse().expect("chunk_bytes");
            let dyn_budget: usize = args[5].parse().expect("dyn_budget");
            let member_aware = args[6] != "0";
            let padded = pad_input(&data);
            if mode == "none" {
                println!("CG_REP file={} mode=none bytes={}", args[2], padded.len());
                return;
            }
            let skip0 = match mode {
                "rep" => false,
                "rep_skip0" => true,
                _ => usage(),
            };
            let cfg = FinderConfig {
                dyn_budget_bytes: dyn_budget,
                stored_probe_bytes: 65_544,
                member_aware,
            };
            let (out, st) = decode_m3a_fresh_repaired(
                &padded,
                data.len(),
                chunk_bytes,
                RewindSize::R192K,
                cfg,
                skip0,
            )
            .expect("decode repaired");
            println!(
                "CG_REP file={} mode={} chunk={} budget={} ma={} out={} members={} chunks={} kept={} fp_ret={} fake_skips={} crc={:08x}",
                args[2], mode, chunk_bytes, dyn_budget, member_aware as u8, out.len(),
                st.members, st.chunks_found, st.chunks_kept, st.fp_recoveries,
                st.fake_member_skips, st.crc32_last
            );
        }
        "cg-direct" => {
            if args.len() != 4 {
                usage();
            }
            let data = fs::read(corpus_path(&args[2])).expect("read corpus");
            let mode = args[3].as_str();
            let padded = pad_input(&data);
            if mode == "none" {
                println!("CG_DIRECT file={} mode=none bytes={}", args[2], padded.len());
                return;
            }
            let (out, st) = match mode {
                "base" => decode_direct_repaired::<REFILL_BASE>(&padded, data.len()),
                "hoisted" => decode_direct_repaired::<REFILL_HOISTED>(&padded, data.len()),
                "uncond" => decode_direct_repaired::<REFILL_UNCOND>(&padded, data.len()),
                _ => usage(),
            }
            .expect("decode direct");
            println!(
                "CG_DIRECT file={} mode={} out={} members={} slow_hits={} crc={:08x}",
                args[2],
                mode,
                out.len(),
                st.members,
                st.build_slow_hits,
                st.crc32_last
            );
        }
        "finder-base" => {
            if args.len() != 4 {
                usage();
            }
            let data = fs::read(corpus_path(&args[2])).expect("read corpus");
            let chunk_bytes: usize = args[3].parse().expect("chunk_bytes");
            let (_m, total, starts) = baseline_finder_stats(&data, chunk_bytes);
            println!(
                "FINDER_BASE file={} chunk={} gz_bytes={} starts={} first5={:?}",
                args[2],
                chunk_bytes,
                data.len(),
                total,
                &starts[..starts.len().min(5)]
            );
        }
        "census" => {
            if args.len() < 3 {
                usage();
            }
            for f in &args[2..] {
                let data = fs::read(corpus_path(f)).expect("read corpus");
                let c = census_tables(&data).expect("census");
                println!(
                    "CENSUS {} dyn={} lit_max>11={} lit_min>11={} lit_inc={} lit_fb={} dist_max>8={} dist_min>8={} dist_inc={} dist_empty={} dist_fb={}",
                    f, c.dyn_blocks, c.lit_max_gt_11, c.lit_min_gt_11, c.lit_incomplete,
                    c.build_opt_fallback_lit, c.dist_max_gt_8, c.dist_min_gt_8,
                    c.dist_incomplete, c.dist_empty, c.build_opt_fallback_dist
                );
            }
        }
        "verify" => {
            let streams: usize = args.get(2).map(|s| s.parse().expect("streams")).unwrap_or(1000);
            println!("{}", verify::test_build_opt_inline_min_len_gt_bits().expect("build_opt_inline"));
            println!("{}", verify::test_adversarial_545().expect("adversarial 545"));
            println!("{}", verify::test_invalid_stream_parity().expect("invalid parity"));
            println!("{}", verify::test_fake_1f8b08_in_payload().expect("fake 1f8b08"));
            println!("{}", verify::test_spectest(streams).expect("spectest"));
            println!("{}", verify::test_corpora_12().expect("corpora 12"));
        }
        "emit-raw" => {
            if args.len() != 4 {
                usage();
            }
            let data = fs::read(corpus_path(&args[2])).expect("read corpus");
            let padded = pad_input(&data);
            let (out, _) = match args[3].as_str() {
                "direct_uncond" => decode_direct_repaired::<REFILL_UNCOND>(&padded, data.len()),
                "m3a_rep" => decode_m3a_fresh_repaired(
                    &padded,
                    data.len(),
                    1048576,
                    RewindSize::R192K,
                    FinderConfig::default(),
                    false,
                ),
                _ => usage(),
            }
            .expect("emit-raw decode");
            let mut stdout = std::io::stdout().lock();
            stdout.write_all(&out).expect("write stdout");
        }
        _ => usage(),
    }
}
