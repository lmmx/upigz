//! M3a's fresh output (`decode_fresh` in the qualified crate's `m3a/pipeline.rs`): pass 1 over all of a
//! stretch's chunks, chaining, one allocation of the exact size, then replay and CRC in parallel.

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
    /// Continued past one false guess before chaining.
    extended: bool,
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
        // If this was a true start, its block proves the next guess false.
        // Do at most one continuation here, never to the stretch sentinel.
        let extended = !tok.finished
            && k + 3 < s.len()
            && s[k + 1] < tok.end_bitpos
            && tok.end_bitpos < s[k + 2];
        let j = k + 1 + usize::from(extended);
        if extended {
            self.dec.run_tokens_fused_lin_continue_bce(
                padded,
                s[j],
                &mut tok,
                &mut self.ring,
                &mut phi,
            )?;
        }
        let on = !tok.finished && tok.end_bitpos != s[j] && j + 1 < s.len();
        let ring = on.then(|| std::mem::replace(&mut self.ring, RingLinear::new(RING)));
        Ok(Chunk {
            tok,
            phi,
            ring,
            extended,
        })
    }
}

/// Decode `padded[..len]` (see [`crate::pad_input`]) into one new buffer.
pub fn decode_fresh(
    padded: &[u8],
    len: usize,
    threads: usize,
    chunk: usize,
    repairs: Repairs,
) -> Result<(Vec<u8>, Stats), Err> {
    let threads = threads.max(1);
    let mut out = Vec::new();
    let mut one = None;
    let stats = members(padded, len, threads, chunk, repairs, |s, carry, stats| {
        stretch(
            padded,
            &padded[..len],
            s,
            threads,
            repairs,
            &mut one,
            &mut out,
            carry,
            stats,
        )
    })?;
    Ok((out, stats))
}

/// A finished token stream is byte-aligned. Look past space for its trailer in the
/// *unpadded* input. An embedded stream can pass this test too: only chaining and
/// members() establish the boundary and validate the trailer and any next header.
fn plausible_end(raw: &[u8], at: u64) -> bool {
    let Ok(end) = usize::try_from(at / 8) else {
        return false;
    };
    raw.get(end..)
        .and_then(|tail| tail.get(8..))
        .is_some_and(|next| next.is_empty() || next.starts_with(&[0x1f, 0x8b, 8]))
}

/// Reserve one worker for the caller. A short queue can run dry during
/// startup. A failed spawn just leaves more jobs for the existing workers.
fn workers(
    limit: usize,
    next: &AtomicUsize,
    end: usize,
    stop: &AtomicBool,
    work: impl Fn() + Sync,
) {
    let pending = || next.load(Ordering::Relaxed) < end && !stop.load(Ordering::Relaxed);
    std::thread::scope(|scope| {
        for _ in 1..limit {
            if !pending()
                || std::thread::Builder::new()
                    .spawn_scoped(scope, &work)
                    .is_err()
            {
                break;
            }
        }
        if pending() {
            work();
        }
    });
}

/// Stop handing out work at a plausible member end only on the first wave
/// with the member horizon enabled. A retry always fills the remaining slots.
#[allow(clippy::too_many_arguments)]
fn pass1(
    padded: &[u8],
    s: &[u64],
    first: usize,
    threads: usize,
    repairs: Repairs,
    stop_at_member: Option<&[u8]>,
    one: &mut Option<Pass1>,
    results: &mut [Option<Result<Chunk, Err>>],
) {
    let n = results.len();
    let ends = |c: &Result<Chunk, Err>| {
        c.as_ref().is_ok_and(|c| {
            c.tok.finished && stop_at_member.is_some_and(|raw| plausible_end(raw, c.tok.end_bitpos))
        })
    };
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
    workers(threads.min(n - first), &next, n, &over, || {
        let mut local = None;
        // (chunks are taken in order, so all before the one that ended are taken too)
        while !over.load(Ordering::Relaxed) {
            let k = next.fetch_add(1, Ordering::Relaxed);
            if k >= n {
                break;
            }
            let p = local.get_or_insert_with(|| Pass1::new(repairs.strict_codes));
            let c = p.chunk(padded, s, k);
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
    raw: &[u8],
    s: &[u64],
    threads: usize,
    repairs: Repairs,
    one: &mut Option<Pass1>,
    out: &mut Vec<u8>,
    carry: &mut Carry,
    stats: &mut Stats,
) -> Result<(), Err> {
    let n = s.len() - 1;
    // 1. Pass 1. An error in a chunk after the first counts only if chaining lands on its start.
    let mut results: Vec<Option<Result<Chunk, Err>>> = (0..n).map(|_| None).collect();
    pass1(
        padded,
        s,
        0,
        threads,
        repairs,
        repairs.member_horizon.then_some(raw),
        one,
        &mut results,
    );

    // 2. Chain the chunks: each must end where the next starts. One that doesn't is decoded further,
    // past every start that its data shows to be false.
    let stop = s[n];
    let mut kept: Vec<Chunk> = Vec::with_capacity(n);
    let mut dec: Option<TokenDecoder> = None;
    let mut k = 0;
    loop {
        if results[k].is_none() {
            // (the member didn't end where it seemed to)
            pass1(padded, s, k, threads, repairs, None, one, &mut results);
        }
        let mut cur = results[k]
            .take()
            .expect("pass 1 decodes every chunk it is asked for")?;
        let mut j = k + 1;
        if cur.extended {
            // Also count the skipped guess when the continuation reached BFINAL.
            results[j] = None;
            stats.fp_recoveries += 1;
            j += 1;
        }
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
        workers(threads.min(count), &next, count, &failed, || loop {
            let m = next.fetch_add(1, Ordering::Relaxed);
            if m >= count || failed.load(Ordering::Relaxed) {
                break;
            }
            let mut slot = slots[m].lock().unwrap();
            let ((tok, (window, hist), dst), crc) = &mut *slot;
            **crc = replay_u8_fast_bce_direct_crc_stripe(tok, window, *hist, dst);
            if crc.is_err() {
                failed.store(true, Ordering::Relaxed);
            }
        });
    }
    for (crc, c) in crcs.into_iter().zip(&kept) {
        carry.checksum(crc?, c.tok.out_len);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trailer_and_prefix_must_fit_the_logical_input() {
        let mut input = [0; 13];
        input[10..].copy_from_slice(&[0x1f, 0x8b, 8]);
        for len in 0..=13 {
            assert_eq!(plausible_end(&input[..len], 16), matches!(len, 10 | 13));
        }
        input[12] = 0;
        assert!(!plausible_end(&input, 16));
        assert!(!plausible_end(&input, u64::MAX));
    }

    #[test]
    fn speculative_finish_only_suspends_work_at_a_plausible_boundary() {
        // The first stored block contains a fake final empty block, eight bytes
        // and an optional gzip prefix. The real final block emits 'x'.
        for prefix in [[0, 0, 0], [0x1f, 0x8b, 8]] {
            let mut raw = vec![0, 16, 0, 239, 255, 1, 0, 0, 255, 255];
            raw.extend([0; 8]);
            raw.extend(prefix);
            raw.extend([1, 1, 0, 254, 255, b'x']);
            raw.extend([0; 8]);
            let padded = crate::pad_input(&raw);
            let starts = [0, 5 * 8, 21 * 8, u64::MAX];
            let repairs = Repairs::default();
            let mut slots = [None, None, None];
            pass1(
                &padded,
                &starts,
                0,
                1,
                repairs,
                Some(&raw),
                &mut None,
                &mut slots,
            );
            assert!(slots[1].as_ref().unwrap().as_ref().unwrap().tok.finished);
            assert_eq!(slots[2].is_none(), prefix[0] == 0x1f);

            // Even a convincing false end must recover the skipped work.
            for threads in [1, 3] {
                let mut out = Vec::new();
                let mut stats = Stats::default();
                let mut carry = Carry::new(0);
                stretch(
                    &padded, &raw, &starts, threads, repairs, &mut None, &mut out, &mut carry,
                    &mut stats,
                )
                .unwrap();
                assert_eq!(out, [&raw[5..21], b"x"].concat());
                assert_eq!(
                    (carry.at, carry.finished, stats.fp_recoveries),
                    (27 * 8, true, 1)
                );
            }
        }
    }

    #[test]
    fn continuation_is_bounded_and_counted_only_on_the_chain() {
        // Three one-byte stored blocks. Guess inside the first, then
        // in the second (further recovery) or on or after the last start.
        let raw = [
            0, 1, 0, 254, 255, b'a', 0, 1, 0, 254, 255, b'b', 1, 1, 0, 254, 255, b'c',
        ];
        let padded = crate::pad_input(&raw);
        let mut p = Pass1::new(true);
        for (second, fp, end) in [(11, 2, 12), (12, 1, 12), (13, 1, 18)] {
            let starts = [0, 5 * 8, second * 8, u64::MAX];
            let c = p.chunk(&padded, &starts, 0).unwrap();
            assert!(c.extended);
            assert_eq!(c.tok.end_bitpos, end * 8);
            assert_eq!(c.ring.is_some(), second == 11);
            for t in [1, 3] {
                let mut out = vec![];
                let mut stats = Stats::default();
                let mut carry = Carry::new(0);
                stretch(
                    &padded,
                    &raw,
                    &starts,
                    t,
                    Repairs::default(),
                    &mut None,
                    &mut out,
                    &mut carry,
                    &mut stats,
                )
                .unwrap();
                assert_eq!(out, b"abc");
                assert_eq!(
                    (carry.at, carry.finished, stats.fp_recoveries),
                    (18 * 8, true, fp)
                );
            }
        }
        for j in [12 * 8, u64::MAX] {
            let c = p.chunk(&padded, &[0, 5 * 8, j], 0).unwrap();
            assert!(!c.extended);
            assert!(c.ring.is_some());
        }
    }
}
