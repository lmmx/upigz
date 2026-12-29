//! Deterministic realistic and adversarial workloads for differential verification,
//! Cachegrind accounting, and full-lifetime local benchmarks.

use crate::tokens::{deflate_to_tokens, TokenStream, WINDOW};

pub struct Workload {
    pub name: &'static str,
    pub tok: TokenStream,
    pub window: Box<[u8; WINDOW]>,
    pub hist_len: usize,
    pub expected_bytes: Vec<u8>,
    pub expected_crc: u32,
}

fn xorshift64(state: &mut u64) -> u64 {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *state = x;
    x
}

/// Generate a Wikidata-like JSON payload (~2 MiB raw): repeating schemas, Q-IDs, labels,
/// and cross-record references that produce realistic mixed literal runs + LZ77 matches.
pub fn gen_wikidata_like(target_bytes: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(target_bytes + 512);
    let mut rng = 0x9E37_79B9_7F4A_7C15u64;
    let langs = ["en", "de", "fr", "es", "ja", "ru", "zh", "it", "pt", "nl"];
    let props = ["P31", "P279", "P17", "P131", "P625", "P569", "P570", "P106"];
    let mut q = 42u64;
    while out.len() < target_bytes {
        q += 1 + (xorshift64(&mut rng) & 15);
        let lang = langs[(xorshift64(&mut rng) as usize) % langs.len()];
        let prop = props[(xorshift64(&mut rng) as usize) % props.len()];
        let val = 1000 + (xorshift64(&mut rng) % 50_000);
        let line = format!(
            "{{\"type\":\"item\",\"id\":\"Q{q}\",\"labels\":{{\"{lang}\":{{\"language\":\"{lang}\",\"value\":\"Entity item Q{q} reference {val}\"}}}},\"claims\":{{\"{prop}\":[{{\"mainsnak\":{{\"snaktype\":\"value\",\"property\":\"{prop}\",\"datavalue\":{{\"value\":{{\"entity-type\":\"item\",\"numeric-id\":{val}}},\"type\":\"wikibase-entityid\"}}}}}}]}}}}\n"
        );
        out.extend_from_slice(line.as_bytes());
    }
    out.truncate(target_bytes);
    out
}

/// Generate a source-code-like payload (~2 MiB raw): Rust-like functions, doc comments,
/// identifiers, and moderate-length matches.
pub fn gen_source_like(target_bytes: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(target_bytes + 512);
    let mut rng = 0xD1B5_4A32_D192_ED03u64;
    let mut idx = 0u64;
    while out.len() < target_bytes {
        idx += 1;
        let a = xorshift64(&mut rng) % 97;
        let b = xorshift64(&mut rng) % 251;
        let snippet = format!(
            "/// Computes stage_{idx} checksum offset with stride {a} and guard {b}.\n\
             pub fn compute_stage_{idx}(buf: &[u8], limit: usize) -> usize {{\n\
                 let mut acc = {a}usize;\n\
                 for (i, &byte) in buf.iter().take(limit).enumerate() {{\n\
                     acc = acc.wrapping_add((byte as usize) ^ (i & {b}));\n\
                 }}\n\
                 acc\n\
             }}\n\n"
        );
        out.extend_from_slice(snippet.as_bytes());
    }
    out.truncate(target_bytes);
    out
}

/// Generate a literal-depleted / high-match payload (~2 MiB raw): exercises `lit_run == 0`,
/// `PAD_LITS`, long `len > 32` non-overlapping copies, and RLE/overlap copies.
pub fn gen_high_match(target_bytes: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(target_bytes + 512);
    let mut rng = 0xA24B_AED4_963E_E407u64;
    let mut block_id = 0usize;
    while out.len() < target_bytes {
        block_id += 1;
        match block_id % 4 {
            0 => {
                // RLE dist=1
                let b = (xorshift64(&mut rng) & 0xFF) as u8;
                out.extend(std::iter::repeat_n(b, 4096));
            }
            1 => {
                // Short periodic pattern (dist=3..7 overlap)
                let period = 3 + (xorshift64(&mut rng) as usize % 5);
                let pat: Vec<u8> = (0..period)
                    .map(|_| (xorshift64(&mut rng) & 0xFF) as u8)
                    .collect();
                for _ in 0..(4096 / period) {
                    out.extend_from_slice(&pat);
                }
            }
            2 => {
                // Medium periodic pattern (dist=8..31 tier-2)
                let period = 9 + (xorshift64(&mut rng) as usize % 20);
                let pat: Vec<u8> = (0..period)
                    .map(|_| (xorshift64(&mut rng) & 0xFF) as u8)
                    .collect();
                for _ in 0..(4096 / period) {
                    out.extend_from_slice(&pat);
                }
            }
            _ => {
                // Long non-overlapping template repeat (dist >= 32, len > 32)
                let tpl: Vec<u8> = (0..192)
                    .map(|_| (xorshift64(&mut rng) & 0xFF) as u8)
                    .collect();
                for _ in 0..24 {
                    out.extend_from_slice(&tpl);
                }
            }
        }
    }
    out.truncate(target_bytes);
    out
}

/// Generate a mixed incompressible / stored-heavy payload (~2 MiB raw): forces multi-sentinel
/// `litOnly` commands (`lit_run > 510`) interleaved with compressible islands.
pub fn gen_mixed_stored(target_bytes: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(target_bytes + 512);
    let mut rng = 0x517C_C1B7_2722_0A95u64;
    let mut phase = 0usize;
    while out.len() < target_bytes {
        phase += 1;
        if phase % 2 == 1 {
            // 16 KiB pseudo-random incompressible literals -> triggers litOnly sentinels
            for _ in 0..16_384 {
                out.push((xorshift64(&mut rng) & 0xFF) as u8);
            }
        } else {
            // 16 KiB structured records
            let chunk = gen_wikidata_like(16_384);
            out.extend_from_slice(&chunk);
        }
    }
    out.truncate(target_bytes);
    out
}

/// Build a finalized `Workload` by compressing `raw` with `miniz_oxide` (RFC 1951 raw
/// DEFLATE), checking exact decompression, and parsing into a split-lane `TokenStream`.
pub fn build_deflate_workload(name: &'static str, raw: Vec<u8>, level: u8) -> Workload {
    let compressed = miniz_oxide::deflate::compress_to_vec(&raw, level);
    let check = miniz_oxide::inflate::decompress_to_vec(&compressed)
        .expect("miniz_oxide roundtrip failed");
    assert_eq!(check, raw);
    let tok = deflate_to_tokens(&compressed).expect("deflate_to_tokens failed");
    assert_eq!(tok.prefix_len, raw.len());
    let expected_crc = crc32fast::hash(&raw);
    Workload {
        name,
        tok,
        window: Box::new([0u8; WINDOW]),
        hist_len: 0,
        expected_bytes: raw,
        expected_crc,
    }
}

/// Build a chunk with a real 32 KiB preceding window (mimicking a non-zero speculative
/// chunk `k > 0` whose Zone-1 matches straddle the incoming window!).
pub fn build_windowed_workload(name: &'static str, raw: Vec<u8>) -> Workload {
    let mut win = Box::new([0u8; WINDOW]);
    let mut rng = 0x1234_5678_9ABC_DEF0u64;
    for b in win.iter_mut() {
        *b = (xorshift64(&mut rng) & 0xFF) as u8;
    }
    let mut tok = TokenStream::new();
    let mut expected = Vec::with_capacity(raw.len() + 4096);

    // 1. Emit window-straddling matches at start of chunk (including wrap-around overlap!)
    //    `o = 0`, `dist = 5`, `len = 37` -> reads 5 bytes from window tail, wraps 32 bytes!
    tok.push_match(37, 5).unwrap();
    for i in 0..37 {
        let idx = WINDOW - 5 + (i % 5);
        expected.push(win[idx]);
    }
    // 2. `o = 37`, `dist = 40` (reads 3 bytes from window tail, then 37 from `out`, then wraps)
    tok.push_match(95, 40).unwrap();
    for _ in 0..95 {
        let pos = expected.len();
        let b = if 40 > pos {
            win[WINDOW - (40 - pos)]
        } else {
            expected[pos - 40]
        };
        expected.push(b);
    }
    // 3. `o = 132`, `dist = 32768` (far window boundary!)
    tok.push_match(258, WINDOW).unwrap();
    for _ in 0..258 {
        let pos = expected.len();
        let b = if WINDOW > pos {
            win[WINDOW - (WINDOW - pos)]
        } else {
            expected[pos - WINDOW]
        };
        expected.push(b);
    }
    // 4. Append a real DEFLATE-encoded body shifted cleanly into `expected`
    let compressed = miniz_oxide::deflate::compress_to_vec(&raw, 6);
    let body_tok = deflate_to_tokens(&compressed).unwrap();
    // Append body_tok's literals and commands (matches inside `body_tok` only reference
    // within `body_tok`, so they remain valid after `expected`!)
    tok.lits.extend_from_slice(body_tok.exact_lits());
    tok.cmds.extend_from_slice(&body_tok.cmds);
    tok.prefix_len += body_tok.prefix_len;
    tok.finalize_cmds();
    expected.extend_from_slice(&raw);

    let expected_crc = crc32fast::hash(&expected);
    Workload {
        name,
        tok,
        window: win,
        hist_len: WINDOW,
        expected_bytes: expected,
        expected_crc,
    }
}

pub fn standard_workloads(size_bytes: usize) -> Vec<Workload> {
    vec![
        build_deflate_workload("wikidata_like", gen_wikidata_like(size_bytes), 6),
        build_deflate_workload("source_like", gen_source_like(size_bytes), 6),
        build_deflate_workload("high_match", gen_high_match(size_bytes), 6),
        build_deflate_workload("mixed_stored", gen_mixed_stored(size_bytes), 6),
        build_windowed_workload("windowed_straddle", gen_wikidata_like(size_bytes)),
    ]
}
