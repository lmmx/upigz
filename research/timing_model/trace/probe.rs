//! One chunk at a time on one thread: the work in it, and what each part of the work costs.
//!
//! The counts belong to the file and the chunk size, and no clock is involved in them. The times are
//! the least of `reps` runs of the whole kernel, and of the kernel with a part taken out. A processor
//! overlaps a kernel's parts, so the times of the parts don't add up to the whole. Both are reported.
#![allow(missing_docs)]

use super::direct::decode_direct_stretch;
use super::finder::{Horizon, Searches};
use super::replay::{
    replay, replay_no_crc, replay_no_match, resolve_phi_valid, TokenStream, LIT_ONLY_TAG, WINDOW,
};
use super::tokens::{RingLinear, TokenDecoder};
use super::{trace, Err, STORED_AFTER};

pub const FIELDS: &str = "in_bits out blocks lits cmds match_bytes long_matches near_matches far_matches runs stored \
    p1_ns tables_ns p1_huffman_ns p1_no_ring_ns p1_no_tokens_ns resolve_ns \
    replay_ns replay_no_crc_ns replay_no_match_ns crc_ns direct_ns direct_tables_ns direct_crc_ns";

type Run = fn(&mut TokenDecoder, &[u8], u64, u64, &mut TokenStream, &mut RingLinear, &mut [u16; WINDOW]) -> Result<(), Err>;

fn best(reps: usize, mut f: impl FnMut() -> Result<(), Err>) -> Result<(u64, [u64; 4]), Err> {
    let mut least = (u64::MAX, [0; 4]);
    for _ in 0..reps {
        trace::shares();
        let t = trace::now();
        f()?;
        let d = trace::now() - t;
        let shares = trace::shares();
        if d < least.0 {
            least = (d, shares);
        }
    }
    Ok(least)
}

/// How far a token stream had got
#[derive(Default)]
struct Mark {
    out: usize,
    blocks: usize,
    lits: usize,
    cmds: usize,
    stored: [u64; 2],
}

impl Mark {
    fn of(t: &TokenStream) -> Self {
        Self { out: t.out_len, blocks: t.blocks, lits: t.lits.len(), cmds: t.cmds.len(), stored: trace::stored() }
    }

    /// Before a stream is begun
    fn start() -> Self {
        Self { stored: trace::stored(), ..Self::default() }
    }
}

/// The work in a token stream since a mark: `out` to `stored` of [`FIELDS`]. Blocks and literals are those that were
/// coded: stored blocks have no tables.
fn work(tok: &TokenStream, since: &Mark) -> String {
    let (mut matches, mut long, mut near, mut far, mut bytes, mut runs) = (0u64, 0u64, 0u64, 0u64, 0u64, 0u64);
    for &c in &tok.cmds[since.cmds..] {
        if c >= LIT_ONLY_TAG {
            continue;
        }
        let (len, dist) = (((c >> 15) & 0xff) + 3, (c & 0x7fff) + 1);
        matches += 1;
        bytes += len as u64;
        long += u64::from(len > 32);
        near += u64::from(dist < 32);
        far += u64::from(dist > 8192);
        runs += u64::from(c >> 23 > 0);
    }
    let [all, all_blocks] = trace::stored();
    let (stored, whole) = (all - since.stored[0], all_blocks - since.stored[1]);
    format!(
        "{} {} {} {matches} {bytes} {long} {near} {far} {runs} {stored}",
        tok.out_len - since.out, ((tok.blocks - since.blocks) as u64).saturating_sub(whole), ((tok.lits.len() - since.lits) as u64).saturating_sub(stored)
    )
}

/// What each thread meets when it takes a start as the scheduler gives it: every start decoded up to the
/// next, false ones too, and each continuation of a true one. One line each: 0 for a start and 1 for a
/// continuation, the start, the stop, where the decode ended, how (0 at a block's end, 1 the member's
/// end, 2 an error), and its work.
fn segments(padded: &[u8], starts: &[u64]) -> Result<String, Err> {
    use std::fmt::Write;
    let mut s = String::new();
    let mut dec = TokenDecoder::try_new()?;
    let mut ring = RingLinear::try_new()?;
    let mut tok = TokenStream::default();
    let mut phi = super::try_alloc_zeroed_box_u16::<WINDOW>()?;
    let mut due = starts[0]; // where the true chain is
    for k in 0..starts.len() - 1 {
        let (from, mut stop) = (starts[k], starts[k + 1]);
        let real = from == due;
        let was = Mark::start();
        let r = dec.start(padded, from, stop, &mut tok, &mut ring, &mut phi);
        let how = if r.is_err() { 2 } else { u8::from(tok.finished) };
        // (an error leaves the counts where the last stripe did: its work is a little low)
        let end = if r.is_err() { from } else { tok.end_bitpos };
        if r.is_err() {
            tok.out_len = tok.out_len.max(ring.len());
        }
        let _ = writeln!(s, "0 {from} {stop} {end} {how} {}", work(&tok, &was));
        if !real {
            continue;
        }
        r?;
        let mut j = k + 1;
        loop {
            let end = tok.end_bitpos;
            while j < starts.len() - 1 && starts[j] < end {
                j += 1;
            }
            due = starts[j];
            if tok.finished || due == end {
                break;
            }
            let was = Mark::of(&tok);
            stop = due;
            dec.go_on(padded, stop, &mut tok, &mut ring, &mut phi)?;
            let _ = writeln!(s, "1 {from} {stop} {} {} {}", tok.end_bitpos, u8::from(tok.finished), work(&tok, &was));
        }
        if tok.finished {
            due = u64::MAX;
        }
    }
    Ok(s)
}

/// A file of one member: a line for the whole, a line with the bits searched in each interval, then
/// [`FIELDS`] for each chunk, and last its [`segments`] if nothing is timed. With no `reps` only the work is counted: nothing is timed, and each time
/// is 0.
pub fn run(padded: &[u8], len: usize, chunk: usize, reps: usize) -> Result<String, Err> {
    use std::fmt::Write;
    let raw = &padded[..len];
    let body = super::gzip::parse_header(raw, 0)?;
    let mut horizon = Horizon::new(chunk);
    horizon.member(raw, body);
    let (end, chunk) = horizon.stretch(body, len - 8, chunk);
    if end != len - 8 {
        return Err("the probe takes one stretch only");
    }
    let searches = Searches::new(padded, body as u64 * 8, end, len - 8, chunk, STORED_AFTER);
    let starts = searches.find_chunks(1, false)?.ok_or("several members")?;
    // (from 10 threads the decoder asks this first, and goes back to long chunks if the answer is yes)
    let several = searches.find_chunks(1, true)?.is_none();
    let mut s = String::new();
    let mut dec = TokenDecoder::try_new()?;
    let mut ring = RingLinear::try_new()?;
    let (mut tok, mut spare) = (TokenStream::default(), TokenStream::default());
    let mut phi = super::try_alloc_zeroed_box_u16::<WINDOW>()?;
    let mut window = super::try_alloc_zeroed_box_u8::<WINDOW>()?;
    let mut next = super::try_alloc_zeroed_box_u8::<WINDOW>()?;
    let (mut hist, mut at, mut total) = (0, starts[0], 0u64);
    // The whole output, touched before it is timed
    let mut out = vec![1u8; if reps == 0 { 0 } else { raw_size(raw) + 1024 }];
    let (mut base, mut direct, mut carry) = (0, None, super::Carry::try_new(body)?);
    let mut k = 1;
    let (mut kept, mut recovered) = (0, 0);
    loop {
        while k < starts.len() - 1 && starts[k] <= at {
            k += 1;
            recovered += 1;
        }
        // The end is the first start that the chain of blocks really reaches, as the decoder finds
        let (from, mut stop) = (at, starts[k]);
        let mut w;
        loop {
            let was = Mark::start();
            dec.start(padded, from, stop, &mut tok, &mut ring, &mut phi)?;
            w = work(&tok, &was);
            if tok.finished || tok.end_bitpos == stop {
                break;
            }
            let end = tok.end_bitpos;
            while k < starts.len() - 1 && starts[k] < end {
                k += 1;
                recovered += 1;
            }
            stop = starts[k];
            if stop == end {
                break;
            }
        }
        k += 1;
        let mut time = |run: Run| {
            if reps == 0 {
                return Ok((0, [0; 4]));
            }
            best(reps, || {
                spare.clear();
                ring.reset();
                run(&mut dec, padded, from, stop, &mut spare, &mut ring, &mut phi)
            })
        };
        let huffman = time(TokenDecoder::run_huffman)?.0;
        let no_ring = time(TokenDecoder::run_no_ring)?.0;
        let no_tokens = time(TokenDecoder::run_no_tokens)?.0;
        let (p1, shares) = time(TokenDecoder::run_full)?;
        let tables = shares[trace::A_TABLES];
        tok.finalize_cmds()?;
        let mut new_hist = hist;
        let resolve = best(reps.max(1), || {
            new_hist = resolve_phi_valid(&phi, &window, hist, tok.out_len, &mut next);
            Ok(())
        })?
        .0;
        let (mut no_match, mut no_crc, mut full, mut crc, mut one) = (0, 0, 0, 0, (0, [0; 4]));
        if reps > 0 {
            let o = &mut out[base..base + tok.out_len];
            no_match = best(reps, || replay_no_match(&tok, &window, hist, o).map(|_| ()))?.0;
            no_crc = best(reps, || replay_no_crc(&tok, &window, hist, o).map(|_| ()))?.0;
            let r = best(reps, || replay(&tok, &window, hist, o).map(|_| ()))?;
            (full, crc) = (r.0, r.1[trace::A_CRC]);
            // The same chunk by the one-pass decoder, with the real bytes before it
            one = best(reps, || {
                let mut o = base;
                let stop = if tok.finished { u64::MAX } else { stop };
                decode_direct_stretch(padded, len, from, stop, 0, &mut out, &mut o, &mut direct, &mut carry)
                    .map_err(|_| "the one-pass decoder failed")
            })?;
            base += tok.out_len;
        }
        let resolve = if reps == 0 { 0 } else { resolve };

        let _ = writeln!(
            s,
            "{} {w} {p1} {tables} {huffman} {no_ring} {no_tokens} {resolve} {full} {no_crc} {no_match} {crc} {} {} {}",
            tok.end_bitpos - from, one.0, one.1[trace::A_TABLES], one.1[trace::A_CRC]
        );
        kept += 1;
        total += tok.out_len as u64;
        at = tok.end_bitpos;
        if tok.finished {
            break;
        }
        std::mem::swap(&mut window, &mut next);
        hist = new_hist;
    }
    // The bits searched in each interval but the first, as the search itself would count them
    let (first, mut scans, mut found) = (body, String::new(), starts[1..starts.len() - 1].iter().peekable());
    for from in (first + chunk..end).step_by(chunk) {
        let (from, to) = (from as u64 * 8, (from + chunk).min(end) as u64 * 8);
        let hit = found.next_if(|&&s| s < to).copied().unwrap_or(to);
        let _ = write!(scans, "{} ", hit - from);
    }
    let segments = if reps == 0 { segments(padded, &starts)? } else { String::new() };
    Ok(format!("{chunk} {} {kept} {recovered} {total} {}\n{}\n{s}{segments}", starts.len() - 1, u8::from(several), scans.trim_end()))
}

/// The size that the file's last four bytes give
fn raw_size(raw: &[u8]) -> usize {
    raw.last_chunk().map_or(0, |b| u32::from_le_bytes(*b) as usize)
}
