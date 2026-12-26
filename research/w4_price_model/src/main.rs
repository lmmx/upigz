#![forbid(unsafe_code)]

use std::env;
use std::fs;
use upigz_integration_candidate::m3a::finder::pad_input;
use upigz_w4_price_model::census;
use upigz_w4_price_model::direct_u8::{self, DirectStreamScratch};
use upigz_w4_price_model::probes;
use upigz_w4_price_model::CountingSink;

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: upigz_w4_price_model <census|probe|bench-direct> ...");
        std::process::exit(2);
    }
    match args[1].as_str() {
        "census" => {
            if args.len() < 3 {
                eprintln!("usage: census <gz_path> [chunk_bytes]");
                std::process::exit(2);
            }
            let chunk_bytes: usize = args
                .get(3)
                .map(|s| s.parse().expect("bad chunk_bytes"))
                .unwrap_or(1024 * 1024);
            let raw = fs::read(&args[2]).expect("read gz");
            match census::analyze_gzip(&raw, chunk_bytes) {
                Ok(c) => println!("{}", c.to_json()),
                Err(e) => {
                    eprintln!("census error: {e}");
                    std::process::exit(1);
                }
            }
        }
        "probe" => {
            if args.len() < 4 {
                eprintln!("usage: probe <name> <none|direct_u8|m3a_p1|m3a_p1_p2>");
                std::process::exit(2);
            }
            match probes::run_probe(&args[2], &args[3]) {
                Ok(s) => println!("{s}"),
                Err(e) => {
                    eprintln!("probe error: {e}");
                    std::process::exit(1);
                }
            }
        }
        "bench-direct" => {
            if args.len() < 4 {
                eprintln!("usage: bench-direct <none|fresh|stream> <gz_path>");
                std::process::exit(2);
            }
            let mode = args[2].as_str();
            let raw = fs::read(&args[3]).expect("read gz");
            let padded = pad_input(&raw);
            match mode {
                "none" => {
                    println!("{{\"mode\":\"none\",\"gz_bytes\":{}}}", raw.len());
                }
                "fresh" => {
                    let (out, st) = direct_u8::decode_fresh_padded(&padded, raw.len()).expect("fresh");
                    println!(
                        "{{\"mode\":\"fresh\",\"out_bytes\":{},\"crc\":{},\"exact_hint\":{},\"fallback\":{}}}",
                        out.len(),
                        st.crc32_last,
                        st.exact_hint_used,
                        st.fallback_used
                    );
                }
                "stream" => {
                    let mut sc = DirectStreamScratch::default();
                    let mut sink = CountingSink(0);
                    let st = direct_u8::decode_stream_padded(&padded, raw.len(), &mut sink, &mut sc)
                        .expect("stream");
                    println!(
                        "{{\"mode\":\"stream\",\"out_bytes\":{},\"crc\":{},\"blocks\":{}}}",
                        st.out_bytes, st.crc32_last, st.blocks
                    );
                }
                _ => {
                    eprintln!("unknown mode: {mode}");
                    std::process::exit(2);
                }
            }
        }
        other => {
            eprintln!("unknown subcommand: {other}");
            std::process::exit(2);
        }
    }
}
