#![forbid(unsafe_code)]
//! What was kept of W6, on W5's routes, and nothing else.
//!
//! [`Arm::W6Retained`] is the whole candidate. It takes W5's own path (`select_path`), and changes
//! two things, both at three threads or more on an input of two chunks or more:
//! - **streaming** is [`pipeline::decode_stream`], W6's fixed-chunk composition;
//! - **fresh output** is [`fresh::decode_fresh`], W3's decoder with the stored-block chunk finder.
//!
//! One thread, two threads and small inputs are W5's code, called unchanged. The adaptive chunk
//! sizes, the persistent pool, the cache affinity and the fresh schedules that W6 rejected are not
//! here: they and their evidence stay in `research/w6_candidate` at `08209bd1`.

pub mod fast_tables;
pub mod fresh;
pub mod l2_copy;
pub mod pipeline;
pub mod swar_finder;
pub mod tokens;
pub mod w3_tokens;

use std::io::Write;

use pipeline::{RunStats, StreamScratch};
use upigz_w5_candidate as w5;
pub use upigz_w5_candidate::{pad_input, select_path, SelectedPath};

pub type Err = &'static str;

/// A decoder to run: the candidate, or one of W5's and W3's by its name in the W5 crate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arm {
    W6Retained,
    Older(w5::Arm),
}

impl Arm {
    pub fn name(self) -> &'static str {
        match self {
            Arm::W6Retained => "w6_retained",
            Arm::Older(a) => a.name(),
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        if s == "w6_retained" {
            return Some(Arm::W6Retained);
        }
        w5::Arm::parse(s).map(Arm::Older)
    }
}

/// Buffers that streaming calls reuse.
#[derive(Default)]
pub struct Pools {
    pub older: w5::CandidatePools,
    pub ht: StreamScratch,
}

fn check_input(padded: &[u8], data_len: usize) -> Result<(), Err> {
    if data_len == 0 {
        return Err("empty gzip input");
    }
    if padded.len() < data_len.saturating_add(64) {
        return Err("input missing padding");
    }
    w5::repairs::repaired_gzip::parse_header_bounded(&padded[..data_len], 0, data_len).map(|_| ())
}

/// The W5 decoder, and its threads, behind each path the candidate leaves alone.
fn kept(path: SelectedPath) -> Option<(w5::Arm, usize)> {
    match path {
        SelectedPath::Direct1t => Some((w5::Arm::W5Direct1t, 1)),
        SelectedPath::SplitDirect2t => Some((w5::Arm::W5SplitDirect2t, 2)),
        SelectedPath::HighThread => None,
    }
}

/// Decodes `padded[..data_len]` into a new buffer. The counters are zero on W5's and W3's paths.
pub fn run_fresh(
    arm: Arm,
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
) -> Result<(Vec<u8>, u64, RunStats), Err> {
    let (older, threads) = match arm {
        Arm::Older(a) => (a, threads),
        Arm::W6Retained => {
            check_input(padded, data_len)?;
            let Some(x) = kept(select_path(threads, data_len, chunk_bytes)) else {
                let (out, st) = fresh::decode_fresh(padded, data_len, threads, chunk_bytes)?;
                let n = out.len() as u64;
                return Ok((out, n, st));
            };
            x
        }
    };
    let (out, n) = w5::run_fresh(older, padded, data_len, threads, chunk_bytes)?;
    Ok((out, n, RunStats::default()))
}

/// Decodes `padded[..data_len]` into `sink`, in order.
pub fn run_stream<W: Write + Send>(
    arm: Arm,
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    sink: &mut W,
    pools: &mut Pools,
) -> Result<(u64, RunStats), Err> {
    let (older, threads) = match arm {
        Arm::Older(a) => (a, threads),
        Arm::W6Retained => {
            check_input(padded, data_len)?;
            let Some(x) = kept(select_path(threads, data_len, chunk_bytes)) else {
                let cap = threads + 2;
                let st = pipeline::decode_stream(
                    padded, data_len, threads, chunk_bytes, cap, sink, &mut pools.ht,
                )?;
                return Ok((st.out_bytes, st));
            };
            x
        }
    };
    let n = w5::run_stream(older, padded, data_len, threads, chunk_bytes, sink, &mut pools.older)?;
    Ok((n, RunStats::default()))
}
