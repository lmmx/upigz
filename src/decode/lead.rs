//! Two workers. This thread decodes at the front of the output, in one pass. One helper runs the first
//! pass of chunks further on, and when the front reaches one of them this thread only has to replay it.
//!
//! A first pass and a replay cost more than decoding directly, so the helper takes only the chunks that
//! it can have ready in time ([`State::claim`]), and this thread decodes the rest. So nothing waits for a
//! whole group of chunks, and no chunk's output is held anywhere.
//!
//! Output that is written as it is decoded has to be replayed in order, on this thread. In a whole
//! output each chunk has a place, so there this thread only needs a chunk's last 32 KiB to go on past
//! it, and the helper replays the rest ([`Placed`]).
//!
//! The helper can only save time. If it fails on a chunk, or finds no memory, this thread decodes the
//! chunk itself.

use super::direct::{
    decode_direct_stretch, decode_direct_stretch_to, try_alloc_zeroed, Output, FULL,
};
use super::replay::{
    replay, replay_to_sink, TokenStream, LIT_ONLY_TAG, MAX_LIT_ONLY, REPLAY_BUF_LEN, WINDOW,
};
use super::room::{room_for, Room};
use super::stream::{CommittedChunk, Pass1Scratch, Scratch};
use super::{try_alloc_zeroed_box_u16, Carry, Err, Stats, OOM, WORKER_STACK};
use std::collections::VecDeque;
use std::io::Write;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

/// What the decoders return when the caller's writer fails
const SINK_FAILED: Err = "sink write failed";

/// Chunks that the helper may be ahead by, the one it is decoding included
const AHEAD: usize = 2;

// What a chunk costs, in tenths of decoding it directly
const DIRECT: usize = 10;
const REPLAY: usize = 4;
/// A first pass, and a margin for chunks that differ
const FIRST_PASS: usize = 13;

/// Replays that may wait for the helper before it goes back to them
const BEHIND: usize = 2;

/// Where the output goes, in order
pub(super) trait Front<'o> {
    /// Decode directly from `carry.at` to the first block that starts at `stop` or later
    fn direct(&mut self, stop: u64, scratch: &mut Scratch, carry: &mut Carry) -> Result<(), Err>;
    /// Write a chunk out, and return its CRC
    fn replay(&mut self, tok: &TokenStream, window: &[u8; WINDOW], hist: usize)
        -> Result<u32, Err>;
    /// Whether a chunk of `len` bytes can be replayed
    fn has_room(&self, _len: usize) -> bool {
        true
    }
    /// Go past a chunk of `len` bytes that ends with `last`, and return the place of its other bytes, for
    /// another thread to write. None if it has to be replayed here.
    fn skip(&mut self, _len: usize, _last: &[u8; WINDOW]) -> Option<&'o mut [u8]> {
        None
    }
}

/// Output written as it is decoded
pub(super) struct ToSink<'a, W> {
    pub padded: &'a [u8],
    pub len: usize,
    pub sink: &'a mut W,
    pub buf: Vec<u8>,
}

impl<W: Write> Front<'_> for ToSink<'_, W> {
    fn direct(&mut self, stop: u64, scratch: &mut Scratch, carry: &mut Carry) -> Result<(), Err> {
        let (at, direct) = (carry.at, &mut scratch.direct);
        decode_direct_stretch_to(self.padded, self.len, at, stop, self.sink, direct, carry)
    }

    fn replay(
        &mut self,
        tok: &TokenStream,
        window: &[u8; WINDOW],
        hist: usize,
    ) -> Result<u32, Err> {
        if self.buf.len() < REPLAY_BUF_LEN {
            self.buf = try_alloc_zeroed(REPLAY_BUF_LEN).ok_or(OOM)?;
        }
        replay_to_sink(tok, window, hist, &mut self.buf, self.sink)
    }
}

/// A whole output, `out[..o]` of it decoded. `out` is a vector, which grows, or a part of one.
struct Whole<'a, O: ?Sized> {
    padded: &'a [u8],
    len: usize,
    out: &'a mut O,
    o: usize,
}

impl<O: Output + ?Sized> Whole<'_, O> {
    fn direct(&mut self, stop: u64, scratch: &mut Scratch, carry: &mut Carry) -> Result<(), Err> {
        // (`out` has the member's last 32 KiB, or all of it so far)
        let member_base = self.o - carry.hist;
        decode_direct_stretch(
            self.padded,
            self.len,
            carry.at,
            stop,
            member_base,
            self.out,
            &mut self.o,
            &mut scratch.direct,
            carry,
        )
        .map_err(|e| match e {
            crate::Error::Io(_) => OOM,
            crate::Error::Invalid(e) => e,
        })
    }
}

impl Front<'_> for Whole<'_, Vec<u8>> {
    fn direct(&mut self, stop: u64, scratch: &mut Scratch, carry: &mut Carry) -> Result<(), Err> {
        Whole::direct(self, stop, scratch, carry)
    }

    fn replay(
        &mut self,
        tok: &TokenStream,
        window: &[u8; WINDOW],
        hist: usize,
    ) -> Result<u32, Err> {
        let end = self.o.checked_add(tok.out_len).ok_or(OOM)?;
        if self.out.len() < end {
            let more = end - self.out.len();
            self.out.try_reserve(more).map_err(|_| OOM)?;
            self.out.resize(end, 0);
        }
        let crc = replay(tok, window, hist, &mut self.out[self.o..end])?;
        self.o = end;
        Ok(crc)
    }
}

/// A whole output whose size is known, so that each part of it can be given to a thread
struct Placed<'o> {
    rest: Whole<'o, [u8]>,
    /// Bytes of the output before `rest`
    before: usize,
}

impl<'o> Front<'o> for Placed<'o> {
    fn direct(&mut self, stop: u64, scratch: &mut Scratch, carry: &mut Carry) -> Result<(), Err> {
        self.rest.direct(stop, scratch, carry)
    }

    fn replay(
        &mut self,
        tok: &TokenStream,
        window: &[u8; WINDOW],
        hist: usize,
    ) -> Result<u32, Err> {
        let Whole { out, o, .. } = &mut self.rest;
        let crc = replay(tok, window, hist, &mut out[*o..])?;
        *o += tok.out_len;
        Ok(crc)
    }

    fn has_room(&self, len: usize) -> bool {
        self.rest.out.len() - self.rest.o >= len
    }

    fn skip(&mut self, len: usize, last: &[u8; WINDOW]) -> Option<&'o mut [u8]> {
        // (a short chunk isn't worth handing over, and one under 32 KiB can't be)
        if len < 4 * WINDOW {
            return None;
        }
        let Whole { out, o, .. } = &mut self.rest;
        let (_, rest) = std::mem::take(out).split_at_mut(*o);
        let (place, rest) = rest.split_at_mut(len - WINDOW);
        rest[..WINDOW].copy_from_slice(last);
        *out = rest;
        self.before += *o + place.len();
        *o = WINDOW;
        Some(place)
    }
}

/// Decode a stretch of a whole output on two threads, as [`decode`] does. `out[..o]` is decoded.
#[allow(clippy::too_many_arguments)]
pub(super) fn decode_whole(
    padded: &[u8],
    len: usize,
    s: &[u64],
    chunk: usize,
    room: Room,
    out: &mut Vec<u8>,
    o: &mut usize,
    scratch: &mut Scratch,
    carry: &mut Carry,
    stats: &mut Stats,
) -> Result<(), Err> {
    let mut front = Placed {
        rest: Whole {
            padded,
            len,
            out: &mut out[..],
            o: *o,
        },
        before: 0,
    };
    let result = decode(padded, s, chunk, room, &mut front, scratch, carry, stats);
    *o = front.before + front.rest.o;
    if result != Err(FULL) {
        return result;
    }
    // The size was the last member's alone, or wrong. Let the output grow, and go on from where it filled
    let s = &s[s.partition_point(|&start| start < carry.at)..];
    let mut front = Whole {
        padded,
        len,
        out,
        o: *o,
    };
    let result = decode(
        padded,
        s,
        chunk,
        room_for(1),
        &mut front,
        scratch,
        carry,
        stats,
    );
    *o = front.o;
    result
}

struct Job {
    /// It starts at `s[k]`
    k: usize,
    /// None while the helper is in it. Some(None) if it failed.
    done: Option<Option<CommittedChunk>>,
}

/// A chunk for the helper to replay, but for its last 32 KiB
struct Replay<'o> {
    /// Its place among the replays
    i: usize,
    tok: TokenStream,
    window: Box<[u8; WINDOW]>,
    hist: usize,
    out: &'o mut [u8],
}

impl Replay<'_> {
    fn run(&mut self) -> Result<crc32fast::Hasher, Err> {
        let (len, dist) = cut_last_window(&mut self.tok);
        let whole = self.tok.out_len;
        if whole + len != self.out.len() {
            return Err("token stream length mismatch");
        }
        let crc = replay(&self.tok, &self.window, self.hist, &mut self.out[..whole])?;
        // (`whole` is at least 32 KiB, so the match starts in this chunk)
        for o in whole..whole + len {
            self.out[o] = self.out[o - dist];
        }
        let mut crc = crc32fast::Hasher::new_with_initial_len(crc, whole as u64);
        crc.update(&self.out[whole..]);
        Ok(crc)
    }
}

/// Take the last 32 KiB of output off `tok`, which has more. A match that starts before them and ends in
/// them is taken off too: the length of it that is left to copy is returned, with its distance.
fn cut_last_window(tok: &mut TokenStream) -> (usize, usize) {
    let mut cut = 0;
    let mut part = (0, 0);
    let mut lits = tok.lits.len();
    while cut < WINDOW {
        let Some(cmd) = tok.cmds.pop() else { break };
        let run = if cmd >= LIT_ONLY_TAG {
            (cmd & MAX_LIT_ONLY) as usize
        } else {
            let len = (((cmd >> 15) & 0xff) as usize + 3).min(258);
            cut += len;
            if cut > WINDOW {
                part = (cut - WINDOW, (cmd & 0x7fff) as usize + 1);
            }
            (cmd >> 23) as usize
        };
        let n = run.min(WINDOW.saturating_sub(cut));
        cut += n;
        lits -= n;
        if n < run {
            tok.cmds.push(LIT_ONLY_TAG | (run - n) as u32);
        }
    }
    tok.lits.truncate(lits);
    tok.out_len -= cut;
    part
}

struct State<'o> {
    /// The chunk at the front, and whether it is a replay
    front: usize,
    replaying: bool,
    /// The helper's chunks after the front, in order
    jobs: VecDeque<Job>,
    toks: Vec<TokenStream>,
    phis: Vec<Box<[u16; WINDOW]>>,
    windows: Vec<Box<[u8; WINDOW]>>,
    /// Chunks that the front has gone past
    replays: VecDeque<Replay<'o>>,
    /// The CRC of each of them, when it is replayed
    crcs: Vec<Option<Result<crc32fast::Hasher, Err>>>,
    /// The front has no more chunks
    ended: bool,
    /// The helper has ended
    alone: bool,
}

impl State<'_> {
    /// The next chunk for the helper: the first one that the front will take as long to reach as the
    /// helper will take to decode it.
    fn claim(&self, chunks: usize) -> Option<usize> {
        if self.jobs.len() >= AHEAD {
            return None;
        }
        // (the front is halfway through its chunk, for all that is known here)
        let mut away = if self.replaying { REPLAY } else { DIRECT } / 2;
        let mut jobs = self.jobs.iter().peekable();
        for k in self.front + 1..chunks {
            if jobs.next_if(|j| j.k == k).is_some() {
                away += REPLAY;
            } else if jobs.peek().is_none() && away >= FIRST_PASS {
                return Some(k);
            } else {
                away += DIRECT;
            }
        }
        None
    }

    /// The front went past the starts before `k`, which were false ones, and is now decoding up to it.
    fn pass(&mut self, k: usize) {
        (self.front, self.replaying) = (k - 1, false);
        while self.jobs.front().is_some_and(|j| j.k < k) {
            if let Some(Some(chunk)) = self.jobs.pop_front().and_then(|j| j.done) {
                self.recycle(chunk);
            }
        }
    }

    fn replayed(&mut self, r: Replay, crc: Result<crc32fast::Hasher, Err>) {
        self.crcs[r.i] = Some(crc);
        self.toks.push(r.tok);
        self.windows.push(r.window);
    }

    fn recycle(&mut self, chunk: CommittedChunk) {
        self.toks.push(chunk.tok);
        self.phis.push(chunk.phi);
    }
}

struct Shared<'o> {
    state: Mutex<State<'o>>,
    changed: Condvar,
}

impl<'o> Shared<'o> {
    fn lock(&self) -> MutexGuard<'_, State<'o>> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wait<'a>(&self, st: MutexGuard<'a, State<'o>>) -> MutexGuard<'a, State<'o>> {
        self.changed
            .wait(st)
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// This thread waits for the helper: replay a chunk in the meantime, if there is one.
    fn replay_or_wait<'a>(
        &'a self,
        mut st: MutexGuard<'a, State<'o>>,
    ) -> Result<MutexGuard<'a, State<'o>>, Err> {
        if let Some(mut r) = st.replays.pop_front() {
            drop(st);
            let crc = r.run();
            st = self.lock();
            st.replayed(r, crc);
            return Ok(st);
        }
        if st.alone {
            return Err("a thread panicked");
        }
        Ok(self.wait(st))
    }
}

/// Tells the other thread when this one ends, however it does
struct Ends<'a, 'o>(&'a Shared<'o>, fn(&mut State));

impl Drop for Ends<'_, '_> {
    fn drop(&mut self) {
        self.1(&mut self.0.lock());
        self.0.changed.notify_all();
    }
}

fn help(padded: &[u8], s: &[u64], shared: &Shared, p1: &mut Option<Pass1Scratch>) {
    let _ends = Ends(shared, |st| st.alone = true);
    let chunks = s.len() - 1;
    loop {
        let mut st = shared.lock();
        let k = loop {
            if st.replays.len() < BEHIND && !st.ended {
                if let Some(k) = st.claim(chunks) {
                    break k;
                }
            }
            if let Some(mut r) = st.replays.pop_front() {
                drop(st);
                let crc = r.run();
                st = shared.lock();
                st.replayed(r, crc);
                shared.changed.notify_all();
            } else if st.ended {
                return;
            } else {
                st = shared.wait(st);
            }
        };
        st.jobs.push_back(Job { k, done: None });
        let (tok, phi) = (st.toks.pop(), st.phis.pop());
        drop(st);
        #[cfg(test)]
        super::stream::tests::fault(padded.as_ptr() as usize);
        let decoded = first_pass(padded, s[k], s[k + 1], tok.unwrap_or_default(), phi, p1).ok();
        let mut st = shared.lock();
        // (it is gone if the front went past its start, which was then a false one)
        match st.jobs.iter_mut().find(|j| j.k == k) {
            Some(job) => job.done = Some(decoded),
            None => {
                if let Some(chunk) = decoded {
                    st.recycle(chunk);
                }
            }
        }
        shared.changed.notify_all();
    }
}

fn first_pass(
    padded: &[u8],
    from: u64,
    stop: u64,
    mut tok: TokenStream,
    phi: Option<Box<[u16; WINDOW]>>,
    p1: &mut Option<Pass1Scratch>,
) -> Result<CommittedChunk, Err> {
    let mut phi = match phi {
        Some(phi) => phi,
        None => try_alloc_zeroed_box_u16::<WINDOW>()?,
    };
    let p1 = match p1 {
        Some(p1) => p1,
        None => p1.insert(Pass1Scratch::try_new()?),
    };
    p1.start(padded, from, stop, &mut tok, &mut phi)?;
    tok.finalize_cmds()?;
    Ok(CommittedChunk { tok, phi })
}

/// Decode the stretch whose chunks seem to start at `s`, its last entry the stretch's end, on this
/// thread and on one more if there is `room`.
#[allow(clippy::too_many_arguments)]
pub(super) fn decode<'o>(
    padded: &[u8],
    s: &[u64],
    chunk: usize,
    room: Room,
    front: &mut impl Front<'o>,
    scratch: &mut Scratch,
    carry: &mut Carry,
    stats: &mut Stats,
) -> Result<(), Err> {
    // Chunks ahead and behind, and the one that each thread has
    const MOST: usize = AHEAD + BEHIND + 2;
    scratch.outs.clear();
    let mut jobs = VecDeque::new();
    jobs.try_reserve_exact(AHEAD).map_err(|_| OOM)?;
    let mut replays = VecDeque::new();
    replays.try_reserve_exact(MOST).map_err(|_| OOM)?;
    let mut p1 = scratch.p1s.pop();
    let shared = Shared {
        state: Mutex::new(State {
            front: 0,
            replaying: false,
            jobs,
            toks: pool(&mut scratch.toks, MOST)?,
            phis: pool(&mut scratch.phis, MOST)?,
            windows: pool(&mut scratch.windows, MOST)?,
            replays,
            crcs: Vec::new(),
            ended: false,
            alone: false,
        }),
        changed: Condvar::new(),
    };
    let result = std::thread::scope(|sc| {
        let _ends = Ends(&shared, |st| st.ended = true);
        if room.threads > 0 {
            // (if it can't start, this thread decodes it all)
            let _ = std::thread::Builder::new()
                .stack_size(WORKER_STACK)
                .spawn_scoped(sc, || {
                    room.arrived();
                    help(padded, s, &shared, &mut p1);
                });
        }
        let mut before = Vec::new();
        let result = lead(
            padded,
            s,
            &shared,
            front,
            &mut before,
            scratch,
            carry,
            stats,
        );
        // An error in a chunk that is still to be replayed comes first
        finish(&shared, before, carry)?;
        result
    });
    let st = shared
        .state
        .into_inner()
        .unwrap_or_else(PoisonError::into_inner);
    // Leave the next decode what it is sure to use, and no buffer out of proportion to a chunk
    let most = chunk.saturating_mul(6).max(4 << 20);
    scratch.toks = st.toks;
    scratch.toks.retain(|t| t.capacity_bytes() <= most);
    scratch.toks.truncate(AHEAD + 1);
    scratch.phis = st.phis;
    scratch.windows = st.windows;
    scratch.p1s.clear();
    scratch.p1s.extend(p1);
    result
}

/// What an earlier decode left, and room for `most` in all
fn pool<T>(left: &mut Vec<T>, most: usize) -> Result<Vec<T>, Err> {
    let mut pool = std::mem::take(left);
    pool.truncate(most);
    pool.try_reserve_exact(most - pool.len()).map_err(|_| OOM)?;
    Ok(pool)
}

/// Decode at the front until the stretch ends. `before` gets the checksum of the output before each chunk
/// that is left to replay, from the one before it.
#[allow(clippy::too_many_arguments)]
fn lead<'o>(
    padded: &[u8],
    s: &[u64],
    shared: &Shared<'o>,
    front: &mut impl Front<'o>,
    before: &mut Vec<crc32fast::Hasher>,
    scratch: &mut Scratch,
    carry: &mut Carry,
    stats: &mut Stats,
) -> Result<(), Err> {
    let n = s.len() - 1;
    // The first start at or after the front
    let mut k = 0;
    while !carry.finished && carry.at < s[n] {
        // (otherwise the last chunk went past a false start, and the front is between two starts)
        let at_start = s[k] == carry.at;
        let mut ready = None;
        if at_start {
            let mut st = shared.lock();
            st.front = k;
            st.replaying = st.jobs.front().is_some_and(|j| j.k == k);
            if st.replaying {
                while st.jobs[0].done.is_none() {
                    st = shared.replay_or_wait(st)?;
                }
                ready = st.jobs.pop_front().and_then(|j| j.done).flatten();
                st.replaying = ready.is_some();
            }
            k += 1;
            shared.changed.notify_all();
        }
        match ready {
            Some(chunk) if front.has_room(chunk.tok.out_len) => {
                replay_chunk(chunk, shared, front, before, carry)?;
            }
            _ => front
                .direct(s[k], scratch, carry)
                .map_err(|e| first_error(e, padded, carry.at, s[k]))?,
        }
        stats.chunks_kept += usize::from(at_start);
        let passed = k;
        while k < n && s[k] < carry.at && !carry.finished {
            k += 1;
        }
        if k > passed {
            stats.fp_recoveries += k - passed;
            shared.lock().pass(k);
            shared.changed.notify_all();
        }
    }
    Ok(())
}

/// The error that more than two workers give for a chunk that gave `e` when it was decoded directly. In
/// damaged data that is the first one that doesn't depend on earlier output, if there is one.
#[cold]
fn first_error(e: Err, padded: &[u8], from: u64, stop: u64) -> Err {
    if [OOM, FULL, SINK_FAILED].contains(&e) {
        return e;
    }
    match first_pass(padded, from, stop, TokenStream::default(), None, &mut None) {
        Err(first) if first != OOM => first,
        _ => e,
    }
}

/// Replay a chunk at the front, or leave it to the helper.
fn replay_chunk<'o>(
    CommittedChunk { tok, phi }: CommittedChunk,
    shared: &Shared<'o>,
    front: &mut impl Front<'o>,
    before: &mut Vec<crc32fast::Hasher>,
    carry: &mut Carry,
) -> Result<(), Err> {
    let spare = shared.lock().windows.pop();
    let (window, hist) = carry.try_pass(&phi, &tok, spare)?;
    (carry.at, carry.finished) = (tok.end_bitpos, tok.finished);
    // (the last chunk has nothing after it, and no window to go on from)
    let place = if tok.finished {
        None
    } else {
        front.skip(tok.out_len, &carry.window)
    };
    let Some(out) = place else {
        let crc = front.replay(&tok, &window, hist)?;
        carry.checksum(crc, tok.out_len);
        let mut st = shared.lock();
        st.recycle(CommittedChunk { tok, phi });
        st.windows.push(window);
        return Ok(());
    };
    before.try_reserve(1).map_err(|_| OOM)?;
    before.push(std::mem::take(&mut carry.crc));
    carry.crc.update(&carry.window[..]);
    carry.out_bytes += tok.out_len as u64;
    let mut st = shared.lock();
    st.crcs.try_reserve(1).map_err(|_| OOM)?;
    let i = st.crcs.len();
    st.crcs.push(None);
    st.phis.push(phi);
    st.replays.push_back(Replay {
        i,
        tok,
        window,
        hist,
        out,
    });
    shared.changed.notify_all();
    Ok(())
}

/// Wait for the chunks that are still to be replayed, and put the checksums together.
fn finish(shared: &Shared, before: Vec<crc32fast::Hasher>, carry: &mut Carry) -> Result<(), Err> {
    let mut st = shared.lock();
    st.ended = true;
    while st.crcs.iter().any(Option::is_none) {
        st = shared.replay_or_wait(st)?;
    }
    let mut crc: Option<crc32fast::Hasher> = None;
    let mut add = |part: &crc32fast::Hasher| match &mut crc {
        Some(crc) => crc.combine(part),
        None => crc = Some(part.clone()),
    };
    for (before, replayed) in before.iter().zip(st.crcs.drain(..).flatten()) {
        add(before);
        add(&replayed?);
    }
    add(&carry.crc);
    carry.crc = crc.unwrap_or_default();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::replay::MAX_LIT_RUN;
    use super::*;

    /// A claim on a start that the front has passed would never be taken up, and would stop the helper
    #[test]
    fn the_helper_claims_nothing_before_the_front() {
        for passed in 2..12 {
            for waiting in [&[][..], &[2], &[2, 3], &[3, 20]] {
                let mut st = State {
                    front: 0,
                    replaying: true,
                    jobs: waiting.iter().map(|&k| Job { k, done: None }).collect(),
                    toks: Vec::new(),
                    phis: Vec::new(),
                    windows: Vec::new(),
                    replays: VecDeque::new(),
                    crcs: Vec::new(),
                    ended: false,
                    alone: false,
                };
                st.pass(passed);
                while let Some(k) = st.claim(40) {
                    st.jobs.push_back(Job { k, done: None });
                }
                assert_eq!(st.jobs.len(), AHEAD, "{passed} {waiting:?}");
                assert!(
                    st.jobs.iter().all(|j| j.k >= passed),
                    "{passed} {waiting:?}"
                );
            }
        }
    }

    /// A chunk left to the helper and its last window are together what a whole replay gives
    #[test]
    fn a_chunk_without_its_last_window_replays_the_same() {
        let mut x = 7u32;
        let mut random = |n: u32| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (x >> 8) % n
        };
        let window: Box<[u8; WINDOW]> = Box::new(std::array::from_fn(|i| (i * 7 % 251) as u8));
        for case in 0..400 {
            let mut tok = TokenStream::default();
            // Long matches, long runs of literals, or short ones of each
            let (run, long) = [(3, 256), (MAX_LIT_RUN, 2), (20, 8), (1, 256)][case % 4];
            while tok.out_len < 3 * WINDOW + case {
                let (mut n, len) = (random(run), random(long));
                if case % 8 > 3 && random(40) == 0 {
                    n = random(70_000);
                    tok.cmds.push(LIT_ONLY_TAG | n);
                } else {
                    let dist = random([4, 300, 32_768][case % 3]);
                    tok.cmds.push(n << 23 | len << 15 | dist);
                    tok.out_len += len as usize + 3;
                }
                tok.lits.extend((0..n).map(|i| (i * 31 + n) as u8));
                tok.out_len += n as usize;
            }
            let mut want = vec![0; tok.out_len];
            replay(&tok, &window, WINDOW, &mut want).unwrap();
            want.truncate(tok.out_len - WINDOW);
            let mut got = vec![0; want.len()];
            let crc = Replay {
                i: 0,
                tok,
                window: window.clone(),
                hist: WINDOW,
                out: &mut got,
            }
            .run()
            .unwrap();
            assert!(got == want, "case {case}");
            assert_eq!(crc.finalize(), crc32fast::hash(&want), "case {case}");
        }
    }
}
