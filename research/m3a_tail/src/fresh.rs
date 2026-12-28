//! M3a's fresh output (`decode_fresh` in the qualified crate's `m3a/pipeline.rs`): pass 1 over all of a
//! stretch's chunks, chaining, one allocation of the exact size, then replay and CRC in parallel.

use crate::sched::{Kind, Probe};
use crate::tokens::{RingLinear, TokenDecoder};
use crate::{members, Carry, Err, Repairs, Stats, RING};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use upigz_integration_candidate::m3a::tokens::{
    replay_u8_fast_bce_direct_crc_stripe, TokenStream, WINDOW,
};

struct Chunk {
    tok: TokenStream,
    phi: Box<[u16; WINDOW]>,
    /// Kept only if the chunk ran past the next start, and so may have to go on
    ring: Option<RingLinear>,
}

/// Pass 1's reused state, one for each worker
struct Pass1 {
    dec: TokenDecoder,
    ring: RingLinear,
}

impl Pass1 {
    fn new(strict: bool) -> Self {
        Self {
            dec: TokenDecoder::new(strict),
            ring: RingLinear::new(RING),
        }
    }

    fn chunk(&mut self, padded: &[u8], s: &[u64], k: usize) -> Result<Chunk, Err> {
        let mut tok = TokenStream::default();
        let mut phi: Box<[u16; WINDOW]> = vec![0u16; WINDOW].try_into().unwrap();
        self.dec.run_tokens_fused_lin_start_bce(
            padded,
            s[k],
            s[k + 1],
            &mut tok,
            &mut self.ring,
            &mut phi,
        )?;
        let on = !tok.finished && tok.end_bitpos != s[k + 1] && k + 2 < s.len();
        let ring = on.then(|| std::mem::replace(&mut self.ring, RingLinear::new(RING)));
        Ok(Chunk { tok, phi, ring })
    }
}

/// Decode `padded[..len]` (see [`crate::pad_input`]) into one new buffer.
pub fn decode_fresh(
    padded: &[u8],
    len: usize,
    threads: usize,
    chunk: usize,
    repairs: Repairs,
    probe: Option<&Probe>,
) -> Result<(Vec<u8>, Stats), Err> {
    let threads = threads.max(1);
    let mut out = Vec::new();
    let mut one = None;
    let stats = members(padded, len, threads, chunk, repairs, |s, carry, stats| {
        stretch(
            padded, s, threads, repairs, &mut one, &mut out, carry, stats, probe,
        )
    })?;
    Ok((out, stats))
}

/// Pass 1 over the chunks from `first` on. With `to_end`, it takes no more of them once one has come to
/// the end of a member: those after it are most likely another member's.
#[allow(clippy::too_many_arguments)]
fn pass1(
    padded: &[u8],
    s: &[u64],
    first: usize,
    threads: usize,
    repairs: Repairs,
    to_end: bool,
    one: &mut Option<Pass1>,
    results: &mut [Option<Result<Chunk, Err>>],
    probe: Option<&Probe>,
) {
    let n = results.len();
    let ends = |c: &Result<Chunk, Err>| to_end && c.as_ref().is_ok_and(|c| c.tok.finished);
    if threads == 1 || n - first == 1 {
        let p = one.get_or_insert_with(|| Pass1::new(repairs.strict_codes));
        for k in first..n {
            let c = p.chunk(padded, s, k);
            let over = ends(&c);
            results[k] = Some(c);
            if over {
                break;
            }
        }
        return;
    }
    let next = AtomicUsize::new(first);
    let over = AtomicBool::new(false);
    let slots: Vec<Mutex<&mut Option<Result<Chunk, Err>>>> =
        results.iter_mut().map(Mutex::new).collect();
    let ids = AtomicUsize::new(0);
    crate::on_threads(threads.min(n - first), || {
        let id = ids.fetch_add(1, Ordering::Relaxed);
        let mut p = Pass1::new(repairs.strict_codes);
        // (chunks are taken in order, so all before the one that ended are taken too)
        while !over.load(Ordering::Relaxed) {
            let k = next.fetch_add(1, Ordering::Relaxed);
            if k >= n {
                break;
            }
            let t0 = probe.map(|p| p.now());
            let c = p.chunk(padded, s, k);
            Probe::end(probe, Kind::Pass1, k as u64, id, t0);
            if ends(&c) {
                over.store(true, Ordering::Relaxed);
            }
            **slots[k].lock().unwrap() = Some(c);
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn stretch(
    padded: &[u8],
    s: &[u64],
    threads: usize,
    repairs: Repairs,
    one: &mut Option<Pass1>,
    out: &mut Vec<u8>,
    carry: &mut Carry,
    stats: &mut Stats,
    probe: Option<&Probe>,
) -> Result<(), Err> {
    Probe::phase(probe, "find");
    let n = s.len() - 1;
    // 1. Pass 1. An error in a chunk after the first counts only if chaining lands on its start.
    let mut results: Vec<Option<Result<Chunk, Err>>> = (0..n).map(|_| None).collect();
    pass1(
        padded,
        s,
        0,
        threads,
        repairs,
        repairs.member_horizon,
        one,
        &mut results,
        probe,
    );
    Probe::phase(probe, "pass1");

    // 2. Chain the chunks: each must end where the next starts. One that doesn't is decoded further,
    // past every start that its data shows to be false.
    let stop = s[n];
    let mut kept: Vec<Chunk> = Vec::with_capacity(n);
    let mut dec: Option<TokenDecoder> = None;
    let mut k = 0;
    loop {
        if results[k].is_none() {
            // (the member didn't end where it seemed to)
            pass1(
                padded,
                s,
                k,
                threads,
                repairs,
                false,
                one,
                &mut results,
                probe,
            );
        }
        let mut cur = results[k]
            .take()
            .expect("pass 1 decodes every chunk it is asked for")?;
        let mut j = k + 1;
        let next = loop {
            if cur.tok.finished {
                break None;
            }
            while j < n && s[j] < cur.tok.end_bitpos {
                results[j] = None;
                stats.fp_recoveries += 1;
                j += 1;
            }
            if j < n && cur.tok.end_bitpos == s[j] {
                break Some(j);
            }
            if j == n && cur.tok.end_bitpos >= stop {
                break None;
            }
            let before = cur.tok.end_bitpos;
            let dec = dec.get_or_insert_with(|| TokenDecoder::new(repairs.strict_codes));
            let ring = cur.ring.as_mut().ok_or("missing continuation ring")?;
            dec.run_tokens_fused_lin_continue_bce(padded, s[j], &mut cur.tok, ring, &mut cur.phi)?;
            if !cur.tok.finished && cur.tok.end_bitpos <= before {
                return Err("chunk chaining made no progress");
            }
        };
        cur.tok.finalize_cmds();
        cur.ring = None;
        kept.push(cur);
        match next {
            Some(j) => k = j,
            None => break,
        }
    }
    drop(results);
    stats.chunks_kept += kept.len();
    let last = &kept[kept.len() - 1].tok;
    carry.at = last.end_bitpos;
    carry.finished = last.finished;

    // 3. One allocation of the exact size, for the usual file of one stretch
    let mut total = 0usize;
    for c in &kept {
        total = total
            .checked_add(c.tok.out_len)
            .ok_or("output size overflow")?;
    }
    let base = out.len();
    if base == 0 {
        *out = vec![0u8; total];
    } else {
        out.resize(base.checked_add(total).ok_or("output size overflow")?, 0);
    }

    // 4. The windows, in order, then replay and CRC in parallel into disjoint slices
    let mut windows = Vec::with_capacity(kept.len());
    for c in &kept {
        windows.push(carry.pass(&c.phi, &c.tok));
    }
    let mut rest = &mut out[base..];
    let mut jobs = Vec::with_capacity(kept.len());
    for (c, w) in kept.iter().zip(&windows) {
        let (dst, tail) = rest.split_at_mut(c.tok.out_len);
        jobs.push((&c.tok, w, dst));
        rest = tail;
    }
    Probe::phase(probe, "chain");
    let mut crcs: Vec<Result<u32, Err>> = vec![Ok(0); kept.len()];
    if threads == 1 || kept.len() == 1 {
        for ((tok, (window, hist), dst), crc) in jobs.into_iter().zip(&mut crcs) {
            *crc = replay_u8_fast_bce_direct_crc_stripe(tok, window, *hist, dst);
        }
    } else {
        let next = AtomicUsize::new(0);
        let failed = AtomicBool::new(false);
        let count = jobs.len();
        let slots: Vec<_> = jobs.into_iter().zip(&mut crcs).map(Mutex::new).collect();
        let ids = AtomicUsize::new(0);
        crate::on_threads(threads.min(count), || loop {
            let m = next.fetch_add(1, Ordering::Relaxed);
            if m >= count || failed.load(Ordering::Relaxed) {
                break;
            }
            let t0 = probe.map(|p| p.now());
            let mut slot = slots[m].lock().unwrap();
            let ((tok, (window, hist), dst), crc) = &mut *slot;
            **crc = replay_u8_fast_bce_direct_crc_stripe(tok, window, *hist, dst);
            Probe::end(
                probe,
                Kind::Replay,
                m as u64,
                ids.fetch_add(1, Ordering::Relaxed),
                t0,
            );
            if crc.is_err() {
                failed.store(true, Ordering::Relaxed);
            }
        });
    }
    Probe::phase(probe, "replay");
    for (crc, c) in crcs.into_iter().zip(&kept) {
        carry.checksum(crc?, c.tok.out_len);
    }
    Ok(())
}
