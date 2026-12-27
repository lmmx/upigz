//! Isolated, hot stage service on allowlisted calibration bytes, or untimed semantics.
//! No CLI for taking end-to-end timings. Built by python3 -m v5.build.
#![forbid(unsafe_code)]
#[allow(dead_code)]
mod fast;
#[allow(dead_code)]
mod sha256;
use std::hint::black_box;
use std::io::{self, Write};
use std::time::Instant;
use upigz_integration_candidate as w3;
use upigz_w5_candidate as w5;
use upigz_w6_retained as w6;
use w3::{fast_bce::Decoder, lut_finder as original, m3a::tokens as m3};
use w5::{highthread::tokens as h5, lowthread::direct_1t::*, repairs::repaired_finder as fixed};
use w6::{swar_finder as swar, tokens as h6, w3_tokens as fresh6};

mod m0 {
    use super::w3::{
        m0_e2e::ResolveMode,
        m3a::Err,
        resolve_m0::{resolve_m0_fastskip_8x, resolve_m0_old},
    };
    use crc32fast::Hasher;
    const WINDOW: usize = 32768;
    const BOT: u16 = 0xffff;
    const CRC_STRIPE: usize = 65536;
    // Exact functions extracted by build.py, including the BOT branch of the private resolver.
    include!("m0_parts.rs");
    use super::*;
    pub(super) fn probe(input: &Input, job: &Job, out: &[u8], win: &[u8; WINDOW], hist: usize) {
        let mut dec = Decoder::default();
        let mut sym = vec![];
        let n = out.len();
        let result = input.sample(job.id, "m0_p1", || {
            seed_markers(&mut sym);
            dec.run::<u16>(&input.data, job.start, &mut sym, WINDOW, job.stop)
                .unwrap()
        });
        assert_eq!(result.o, n + WINDOW);
        let phi = extract_phi(&sym, n);
        let mut slots = Box::new([BOT; WINDOW]);
        for j in WINDOW - hist..WINDOW {
            slots[j] = win[j] as u16;
        }
        let mut next = Box::new([0; WINDOW]);
        let mut bytes = Box::new([0; WINDOW]);
        input.sample(job.id, "m0_win", || {
            advance_window(&slots, win, hist < WINDOW, &phi, &mut next, &mut bytes)
        });
        let mut target = vec![0; n];
        let crc = input.sample(job.id, "m0_resolve", || {
            resolve_and_crc(
                ResolveMode::BranchlessComposed,
                &sym[WINDOW..WINDOW + n],
                win,
                &slots,
                hist < WINDOW,
                &mut target,
            )
            .unwrap()
        });
        assert_eq!(target, out);
        assert_eq!(crc, crc32fast::hash(out));
        println!("m0 {} {} {}", job.id, 2 * sym.len(), 2 * sym.capacity());
    }
}

const W: usize = 32768;
type Win = [u8; W];
struct Input {
    data: Vec<u8>,
    len: usize,
    body: usize,
    n: usize,
    reps: usize,
    paired: bool,
    filter: Vec<String>,
    blocks: std::collections::BTreeSet<u64>,
}
struct Job {
    id: usize,
    start: u64,
    stop: u64,
}

impl Input {
    fn sample<T>(&self, id: usize, label: &str, mut f: impl FnMut() -> T) -> T {
        if self.reps == 0 || (!self.filter.is_empty() && !self.filter.iter().any(|s| s == label)) {
            return black_box(f());
        }
        // Warm a reusable buffer. Report every repeat and the repetition divisor.
        // Twin processes meet before each repeat, outside the bracket.
        let a = Instant::now();
        let mut value = black_box(f());
        let warm = a.elapsed().as_nanos().max(1);
        let span = if self.paired { 4_000_000 } else { 120_000 };
        let loops = (span / warm).clamp(1, 512);
        let mut v = Vec::with_capacity(self.reps);
        black_box(f());
        for rep in 0..self.reps {
            if self.paired {
                println!("wait {id} {label} {rep}");
                io::stdout().flush().unwrap();
                let mut line = String::new();
                io::stdin().read_line(&mut line).unwrap();
                assert_eq!(line, "go\n");
            }
            let t = Instant::now();
            for _ in 0..loops {
                value = black_box(f());
            }
            v.push(t.elapsed().as_nanos());
        }
        print!("ns {id} {label} {loops}");
        for x in v {
            print!(" {x}");
        }
        println!();
        value
    }

    fn common(&self, mode: &str) {
        let mut dec = Decoder::default();
        match mode {
            "w3" => {
                self.sample(0, "lut3", || Box::new(original::Lut16Nibble::new()));
            }
            "w5" | "split" => {
                self.sample(0, "lut5", || Box::new(fixed::Lut16Nibble::new()));
                let next = self.sample(0, "header5", || {
                    fixed::scan_next_member_header(
                        &mut dec,
                        &self.data,
                        self.len,
                        self.body,
                        self.len - 8,
                    )
                });
                assert_eq!(next, None, "member segmentation required");
            }
            "w6" => {
                let next = self.sample(0, "header6", || {
                    swar::scan_member_header_range(
                        &mut dec,
                        &self.data,
                        self.len,
                        self.body,
                        self.len - 8,
                        None,
                    )
                });
                assert_eq!(next, None, "member segmentation required");
            }
            "one" => {}
            _ => panic!("unknown route"),
        }
    }

    fn find(&self, mode: &str, id: usize, from: u64, to: u64) -> Option<u64> {
        let mut dec = Decoder::default();
        let b = self.len - 8;
        let cfg = fixed::FinderConfig::default();
        let hit = match mode {
            "w3" => self.sample(id, "find3", || {
                original::find_block_nibble_with_stored_fallback(
                    original::global_lut16_nib(),
                    &mut dec,
                    &self.data,
                    from,
                    to,
                    b,
                )
            }),
            "w5" | "split" => self.sample(id, "find5", || {
                fixed::find_block_repaired(
                    fixed::global_lut16_nib(),
                    &mut dec,
                    &self.data,
                    from,
                    to,
                    b,
                    cfg,
                )
            }),
            "w6" => self.sample(id, "find6", || {
                swar::find_block_swar(
                    fixed::global_lut16_nib(),
                    &mut dec,
                    &self.data,
                    from,
                    to,
                    b,
                    fixed::FinderConfig {
                        dyn_budget_bytes: 0,
                        ..cfg
                    },
                )
            }),
            _ => unreachable!(),
        };
        println!("scan {id} {from} {to} {}", hit.unwrap_or(0));
        hit
    }

    fn direct(&self, job: &Job, out: &[u8], win: &Win, hist: usize) {
        let mut roll = Vec::new();
        let mut decoder = DirectDecoder::new();
        let mut next = Box::new([0u8; W]);
        let mut count = 0;
        let stop = (job.stop != u64::MAX).then_some(job.stop);
        let r = self.sample(job.id, "direct", || {
            decoder
                .decode_stream_direct(
                    &self.data,
                    self.len,
                    job.start,
                    stop,
                    &mut roll,
                    win,
                    hist,
                    &mut next,
                    &mut count,
                    &mut io::sink(),
                    None,
                )
                .unwrap()
        });
        match r {
            DirectOutcome::Eof { out_len, crc32, .. }
            | DirectOutcome::Stopped { out_len, crc32, .. } => {
                assert_eq!(out.len(), out_len);
                assert_eq!(crc32fast::hash(out), crc32);
            }
            _ => unreachable!(),
        }
    }

    fn old_direct(&self, out: &[u8]) {
        let mut fast = fast::Decoder::default();
        let mut buf = vec![0; self.n + (1 << 17)];
        let r = self.sample(0, "master", || {
            fast.run::<u8>(&self.data, self.body as u64 * 8, &mut buf, 0, u64::MAX)
                .unwrap()
        });
        assert!(r.finished);
        assert_eq!(&buf[..r.o], out);
        let mut dec = Decoder::default();
        let (n, _) = self.sample(0, "bce", || {
            dec.decode(&self.data, self.body, &mut buf, self.n).unwrap()
        });
        assert_eq!(&buf[..n], out);
        let crc = self.sample(0, "crc", || crc32fast::hash(black_box(&buf[..n])));
        assert_eq!(crc, crc32fast::hash(out));
    }
}

// Decoder work units. These are exact counts, never cycles or predictions.
fn features(id: usize, tag: &str, cmds: &[u32], lit: usize, n: usize) {
    let (mut matches, mut copies, mut tiny, mut long, mut overlap, mut replayed, mut switches) =
        (0, 0, 0, 0, 0, 0, 0);
    let (mut far, mut cross, mut history, mut runs, mut singles, mut smallruns, mut lit_only) =
        (0, 0, 0, 0, 0, 0, 0);
    let mut prior = None;
    let mut plain = 0;
    for &c in cmds {
        if c >= m3::LIT_ONLY_TAG {
            let x = (c & m3::MAX_LIT_ONLY) as usize;
            plain += x;
            lit_only += x;
            replayed += x;
            continue;
        }
        let r = (c >> 23) as usize;
        plain += r;
        runs += usize::from(r > 0);
        singles += usize::from(r == 1);
        smallruns += usize::from((1..=8).contains(&r));
        let d = (c as usize & 32767) + 1;
        let l = (((c >> 15) & 255) + 3) as usize;
        replayed += r;
        matches += 1;
        copies += l;
        tiny += usize::from(l <= 8);
        long += usize::from(l > 32);
        overlap += usize::from(d < l);
        far += usize::from(d > 16384);
        cross += usize::from(d > replayed);
        if d > replayed {
            history += l.min(d - replayed);
        }
        if prior.is_some_and(|p| p != (r > 0)) {
            switches += 1;
        }
        prior = Some(r > 0);
        replayed += l;
    }
    assert_eq!((replayed, lit), (n, plain));
    println!("tokens {id} {tag} {n} {lit} {} {matches} {copies} {tiny} {long} {overlap} {far} {cross} {history} {runs} {singles} {smallruns} {lit_only} {switches}",cmds.len());
}

// W6 fresh retained a separate W3 source copy. Time the two implementations separately.
macro_rules! full_chunk {
    ($lib:ident,$input:expr,$job:expr,$win:expr,$hist:expr,$p1:literal,$p2:literal,$link:literal) => {{
        let input = $input;
        let j = $job;
        let mut tok = $lib::TokenStream::default();
        let mut ring = $lib::RingLinear::new($lib::RewindSize::R192K);
        let mut d = $lib::TokenDecoder::default();
        let mut phi = Box::new([0u16; W]);
        input.sample(j.id, $p1, || {
            d.run_tokens_fused_lin_start_bce(
                &input.data,
                j.start,
                j.stop,
                &mut tok,
                &mut ring,
                &mut phi,
            )
            .unwrap();
            tok.finalize_cmds();
        });
        assert_eq!(tok.finished, j.stop == u64::MAX);
        if !tok.finished {
            assert_eq!(tok.end_bitpos, j.stop, "speculative recovery required");
        }
        let mut bytes = vec![0u8; tok.out_len];
        let mut next = Box::new([0u8; W]);
        let hist = input.sample(j.id, $link, || {
            $lib::resolve_phi_valid(&phi, $win, $hist, tok.out_len, &mut next)
        });
        let crc = input.sample(j.id, $p2, || {
            $lib::replay_u8_fast_bce_direct_crc_stripe(&tok, $win, $hist, &mut bytes).unwrap()
        });
        assert_eq!(crc, crc32fast::hash(&bytes));
        (
            tok,
            bytes,
            next,
            hist,
            phi.iter().filter(|v| **v >= 256).count(),
        )
    }};
}

macro_rules! ht_chunk {
    ($lib:ident,$ring:expr,$ext:literal,$input:expr,$job:expr,$win:expr,$hist:expr,$bytes:expr,
        $p1:literal,$p2:literal,$link:literal,$tag:literal) => {{
        let input = $input;
        let j = $job;
        let mut tok = $lib::TokenStream::default();
        let mut ring = $ring;
        let mut d = $lib::TokenDecoder::default();
        let mut phi = Box::new([0u16; W]);
        input.sample(j.id, $p1, || {
            d.run_start::<$ext, true, false>(
                &input.data,
                input.len - 8,
                j.start,
                j.stop,
                &mut tok,
                &mut ring,
                &mut phi,
            )
            .unwrap();
            tok.finalize_cmds();
            if tok.tail_len > 0 {
                black_box(tok.finalize_tail_crc());
            }
        });
        assert_eq!(tok.out_len, $bytes.len());
        let mut prefix = vec![0u8; tok.prefix_len];
        let mut next = Box::new([0u8; W]);
        input.sample(j.id, $link, || {
            $lib::resolve_phi_valid(&phi, $win, $hist, tok.out_len, &mut next)
        });
        let crc = input.sample(j.id, $p2, || {
            $lib::replay_prefix_bce_crc_stripe::<true, true>(&tok, $win, $hist, &mut prefix)
                .unwrap()
        });
        assert_eq!(crc, crc32fast::hash(&prefix));
        assert_eq!(&prefix[..], &$bytes[..tok.prefix_len]);
        assert_eq!(tok.prefix_len + tok.tail_len, tok.out_len);
        if tok.tail_len > 0 {
            assert_eq!(tok.tail_bytes(), &$bytes[tok.prefix_len..]);
            assert_eq!(
                tok.finalize_tail_crc(),
                crc32fast::hash(&$bytes[tok.prefix_len..])
            );
        }
        features(j.id, $tag, &tok.cmds, tok.lits_len, tok.prefix_len);
        println!(
            "tail {} {} {} {} {}",
            j.id,
            $tag,
            tok.tail_len,
            tok.extinct as usize,
            tok.tail_buf.len()
        );
    }};
}

fn split_end(input: &Input, start: u64, until: u64) -> Option<u64> {
    let mut tok = m3::TokenStream::default();
    let mut ring = m3::RingLinear::new(m3::RewindSize::R192K);
    m3::TokenDecoder::default()
        .run_tokens_fused_lin_start_bce(
            &input.data,
            start,
            until,
            &mut tok,
            &mut ring,
            &mut Box::new([0; W]),
        )
        .unwrap();
    (!tok.finished).then_some(tok.end_bitpos)
}

fn plan(input: &Input, mode: &str, cb: usize) -> Vec<u64> {
    let mut starts = vec![input.body as u64 * 8];
    let end = (input.len - 8) as u64 * 8;
    if mode == "split" {
        // For stream use the exact superchunk size, for fresh use one split per member.
        let mut cur = starts[0];
        let mut id = 0;
        let cfg = w5::split_cfg(2);
        let width = cfg.super_chunk_gz as u64 * 8;
        while cur < end {
            let last = cb == 0 || (end - cur) / 8 <= width * 3 / 16;
            let stop = if last { end } else { cur + width };
            let from = (cur + ((stop - cur) as f64 * cfg.split_frac) as u64) / 8 * 8;
            let hit = input.find(mode, id, from, stop / 8 * 8);
            let mut tail = cur;
            if let Some(mid) = hit {
                assert!(input.blocks.contains(&mid), "split retry required");
                starts.push(mid);
                tail = mid;
                if let Some(b) = split_end(input, mid, mid + (stop - mid) / 2) {
                    if b < stop {
                        starts.push(b);
                        tail = b;
                    }
                }
            }
            println!("split {id} {cur} {stop} {tail}");
            if last {
                break;
            }
            let Some(next) = split_end(input, tail, stop) else {
                break;
            };
            assert!(next > cur);
            starts.push(next);
            cur = next;
            id += 1;
        }
    } else if mode != "one" {
        assert!(cb > 0);
        let n0 = (input.len - 8 - input.body).div_ceil(cb);
        for k in 1..n0 {
            let from = (input.body + k * cb) as u64 * 8;
            let to = std::cmp::min(from + cb as u64 * 8, end);
            if let Some(bp) = input.find(mode, k - 1, from, to) {
                if input.blocks.contains(&bp) {
                    starts.push(bp);
                } else {
                    // This candidate is squashed by the preceding chunk. Its work
                    // cannot be included in the byte-conserving replay. Record the
                    // speculative dispatch and merged chunk for separate pricing.
                    let next = input.blocks.range(bp..).next().copied().unwrap_or(end);
                    println!("squash {} {} {}", k - 1, bp, next);
                }
            }
        }
    }
    starts.push(u64::MAX);
    starts
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let [_, mode, chunk, file, raw, reps, oracle] = args.as_slice() else {
        panic!("MODE CHUNK_BYTES FILE RAW_BYTES REPS BLOCK_MAP")
    };
    let gz = std::fs::read(file).unwrap();
    let len = gz.len();
    let reps: usize = reps.parse().unwrap();
    if reps > 0 {
        let allowed = include!("train.rs");
        assert!(
            allowed.contains(&sha256::sha256_bytes(&gz).as_str()),
            "refuse timing outside calibration"
        );
    }
    let input = Input {
        body: w5::repairs::repaired_gzip::parse_header_bounded(&gz, 0, len).unwrap(),
        data: w6::pad_input(&gz),
        len,
        n: raw.parse().unwrap(),
        reps,
        blocks: std::fs::read_to_string(oracle)
            .unwrap()
            .lines()
            .map(|s| s.split_whitespace().next().unwrap().parse::<u64>().unwrap())
            .collect(),
        paired: std::env::var_os("CFAR_TWIN").is_some(),
        filter: std::env::var("CFAR_STAGES")
            .map(|s| s.split(',').map(String::from).collect())
            .unwrap_or_default(),
    };
    let mut history = Box::new([0u8; W]);
    let mut hist = 0;
    let mut total = 0;
    let mut digest = sha256::Sha256::new();
    let mode = mode.as_str();
    input.common(mode);
    let s = plan(&input, mode, chunk.parse().unwrap());
    for (id, pair) in s.windows(2).enumerate() {
        let job = Job {
            id,
            start: pair[0],
            stop: pair[1],
        };
        let win = &*history;
        let (tok, bytes, next, new_hist, markers) =
            full_chunk!(m3, &input, &job, win, hist, "m3_p1", "m3_replay", "m3_win");
        println!(
            "chunk {id} {} {} {} {} {} {hist} {markers}",
            job.start, tok.end_bitpos, total, tok.out_len, tok.blocks
        );
        features(id, "full", &tok.cmds, tok.lits.len(), tok.out_len);
        if mode == "w3" {
            m0::probe(&input, &job, &bytes, win, hist);
            let mut copy = [0u8; W];
            input.sample(id, "clone", || {
                black_box(&mut copy).copy_from_slice(black_box(win))
            });
            black_box(copy);
        }
        if mode == "one" {
            input.direct(&job, &bytes, win, hist);
            input.old_direct(&bytes);
        }
        if mode == "w5" || mode == "split" {
            ht_chunk!(
                h5,
                h5::RingLinear::new(h5::RewindSize::R192K),
                true,
                &input,
                &job,
                win,
                hist,
                bytes,
                "ht5_p1",
                "ht5_replay",
                "ht5_win",
                "ht5"
            );
            if mode == "w5" {
                ht_chunk!(
                    h5,
                    h5::RingLinear::new(h5::RewindSize::R192K),
                    false,
                    &input,
                    &job,
                    win,
                    hist,
                    bytes,
                    "f5_p1",
                    "f5_replay",
                    "f5_win",
                    "f5"
                );
            } else {
                input.direct(&job, &bytes, win, hist);
            }
        }
        if mode == "w6" {
            let (_, other, _, _, _) = full_chunk!(
                fresh6,
                &input,
                &job,
                win,
                hist,
                "f6_p1",
                "f6_replay",
                "f6_win"
            );
            assert_eq!(other, bytes);
            ht_chunk!(
                h6,
                h6::RingLinear::new(),
                true,
                &input,
                &job,
                win,
                hist,
                bytes,
                "ht6_p1",
                "ht6_replay",
                "ht6_win",
                "ht6"
            );
            input.direct(&job, &bytes, win, hist);
        }
        digest.update(&bytes);
        total += bytes.len();
        hist = new_hist;
        history = next;
    }
    assert_eq!(input.n, total);
    println!("digest {}", digest.finalize_hex());
}
