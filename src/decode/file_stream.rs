//! Bounded-input overlapped file streaming (`#[cfg(unix)]`).
//!
//! Replaces whole-file anonymous `Input::open` buffering with small reusable per-worker
//! `FileExt::read_at` buffers (`~chunk + lookahead`) and fuses block-boundary discovery with Pass-1
//! decoding inside a single `std::thread::scope`. Decoder kernels (`tokens`, `replay`, `tables`,
//! `lut`, `header`, `direct`) are unchanged.

use std::collections::VecDeque;
use std::fs::File;
use std::io::{self, Write};
use std::os::unix::fs::FileExt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex};

use super::direct::{decode_direct_stretch_to, try_alloc_zeroed};
use super::finder::{another_member, find_block, header_close, UNSPLIT};
use super::gzip::{parse_header, verify_trailer};
use super::header::Decoder as HeaderDecoder;
use super::lut::{global_lut16_nib, lut_find_block_nibble, Lut16Nibble};
use super::replay::{replay, replay_to_sink, TokenStream, REPLAY_BUF_LEN, WINDOW};
use super::stream::{return_out, return_tok, take_out, CommittedChunk, Pass1Scratch, Scratch};
use super::{
    try_alloc_zeroed_box_u16, Carry, Err, Stats, NO_THREAD, OOM, PAD, SEVERAL_MEMBERS,
    STORED_AFTER, WORKER_STACK,
};

const UNSEARCHED: u64 = u64::MAX;
const NO_START: u64 = u64::MAX - 1;
const HEADER_PEEK_INIT: usize = 64 << 10;
const MEMBER_TAIL: usize = 560;
const GROWTH: u64 = 4;

/// Error returned by [`decode_file_stream`], distinguishing gzip format errors from OS I/O errors.
pub enum FileStreamErr {
    Invalid(Err),
    Io(io::Error),
}

impl From<Err> for FileStreamErr {
    fn from(e: Err) -> Self {
        Self::Invalid(e)
    }
}

impl From<io::Error> for FileStreamErr {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

fn read_exact_at(file: &File, off: u64, dst: &mut [u8]) -> io::Result<()> {
    let mut pos = 0usize;
    while pos < dst.len() {
        match file.read_at(&mut dst[pos..], off + pos as u64) {
            Ok(0) => {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "input file shrank while reading",
                ));
            }
            Ok(n) => pos += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// Fallibly prepare `buf` to hold `data_len + PAD` bytes, reading `[base..base + data_len]` and
/// zeroing the trailing `PAD` guard bytes.
fn read_range_into(
    file: &File,
    base: u64,
    data_len: usize,
    buf: &mut Vec<u8>,
) -> Result<(), FileStreamErr> {
    let total = data_len.checked_add(PAD).ok_or(OOM)?;
    if buf.capacity() < total {
        *buf = Vec::new();
        buf.try_reserve_exact(total).map_err(|_| OOM)?;
    }
    buf.resize(total, 0);
    read_exact_at(file, base, &mut buf[..data_len])?;
    buf[data_len..total].fill(0);
    Ok(())
}

/// Append `[old_len..new_len]` to a buffer already holding `[base..old_len]`.
fn extend_range_into(
    file: &File,
    base: u64,
    old_len: usize,
    new_len: usize,
    buf: &mut Vec<u8>,
) -> Result<(), FileStreamErr> {
    debug_assert!(new_len >= old_len);
    let total = new_len.checked_add(PAD).ok_or(OOM)?;
    if buf.capacity() < total {
        let extra = total - buf.len();
        buf.try_reserve(extra).map_err(|_| OOM)?;
    }
    buf.resize(total, 0);
    read_exact_at(file, base + old_len as u64, &mut buf[old_len..new_len])?;
    buf[new_len..total].fill(0);
    Ok(())
}

/// Parse a gzip header starting at file offset `pos` using bounded `read_at`.
fn parse_header_at(file: &File, file_len: u64, pos: u64) -> Result<u64, FileStreamErr> {
    let rem = file_len.saturating_sub(pos);
    let mut want = rem.min(HEADER_PEEK_INIT as u64) as usize;
    let mut buf = Vec::new();
    loop {
        buf.try_reserve_exact(want.saturating_sub(buf.len()))
            .map_err(|_| OOM)?;
        buf.resize(want, 0);
        read_exact_at(file, pos, &mut buf[..want])?;
        match parse_header(&buf, 0) {
            Ok(body_rel) => return Ok(pos + body_rel as u64),
            Err(e)
                if (want as u64) < rem
                    && matches!(
                        e,
                        "truncated FEXTRA payload" | "unterminated FNAME" | "unterminated FCOMMENT"
                    ) =>
            {
                let next = (want as u64).saturating_mul(2).min(rem) as usize;
                want = next;
            }
            Err(e) => return Err(FileStreamErr::Invalid(e)),
        }
    }
}

/// File-backed mirror of `finder::Horizon` using `u64` offsets.
struct FileHorizon {
    unsplit: u64,
    span: Option<u64>,
    last_member: Option<u64>,
}

impl FileHorizon {
    fn new(chunk: usize) -> Self {
        Self {
            unsplit: (chunk.max(UNSPLIT)) as u64,
            span: None,
            last_member: None,
        }
    }

    fn member(&mut self, file: &File, file_len: u64, body: u64) -> Result<(), FileStreamErr> {
        self.span = match self.last_member {
            Some(n) => Some(self.unsplit.max(n.saturating_add(n / 4))),
            None if file_len.saturating_sub(body) > self.unsplit => {
                let peek_len = file_len.saturating_sub(body).min((UNSPLIT + 10) as u64) as usize;
                let mut peek = Vec::new();
                peek.try_reserve_exact(peek_len).map_err(|_| OOM)?;
                peek.resize(peek_len, 0);
                read_exact_at(file, body, &mut peek)?;
                if header_close(&peek) {
                    Some(self.unsplit)
                } else {
                    None
                }
            }
            None => None,
        };
        Ok(())
    }

    fn stretch(&self, from: u64, body_end: u64, chunk: usize) -> (u64, usize) {
        match self.span {
            None => (body_end, chunk),
            Some(n) => (
                from.saturating_add(n).min(body_end),
                if n / 5 > self.unsplit / 2 {
                    chunk
                } else {
                    n.min(usize::MAX as u64) as usize
                },
            ),
        }
    }

    fn further(&mut self) {
        self.span = self.span.map(|n| n.saturating_mul(GROWTH));
    }

    fn done(&mut self, n: u64) {
        self.last_member = Some(n);
    }
}

struct Replay {
    seq: u64,
    tok: TokenStream,
    window: Box<[u8; WINDOW]>,
    hist: usize,
}

struct Ready {
    seq: u64,
    out: Vec<u8>,
    len: usize,
    crc: u32,
}

struct Pending {
    k: usize,
    /// `None` until worker publishes either a valid bitpos or marks `done = Some(Ok(None))`.
    start: Option<u64>,
    /// `None` while a worker is working; `Some(Ok(None))` means interval had no block start.
    done: Option<Result<Option<CommittedChunk>, Err>>,
}

struct State<'a> {
    next: usize,
    check_next: usize,
    checks_in_flight: usize,
    dispatched: bool,
    commits: VecDeque<Pending>,
    continuing: bool,
    seq: u64,
    carry: &'a mut Carry,
    replays: VecDeque<Replay>,
    ready: Vec<Option<Ready>>,
    written: u64,
    p1s: Vec<Pass1Scratch>,
    phis: Vec<Box<[u16; WINDOW]>>,
    toks: Vec<TokenStream>,
    outs: Vec<Vec<u8>>,
    windows: Vec<Box<[u8; WINDOW]>>,
    in_bufs: Vec<Vec<u8>>,
    toks_in_flight: usize,
    outs_in_flight: usize,
    ended: bool,
    fatal: Option<Err>,
    io_err: Option<io::Error>,
    kept: usize,
    recoveries: usize,
    max_tok_used: usize,
    max_out_used: usize,
    max_in_cap: usize,
}

enum Work {
    CheckMember(usize),
    GoOn(CommittedChunk, u64),
    Replay(Replay, Vec<u8>),
    Start(usize, TokenStream, Option<Box<[u16; WINDOW]>>),
    Done,
}

enum CallerTask {
    Write(Ready),
    HeadReplay(Replay),
    Done,
}

impl State<'_> {
    fn commit(&mut self, mut chunk: CommittedChunk, tok_cap: usize, chunk_bytes: usize) {
        if let Err(e) = chunk.tok.finalize_cmds() {
            self.phis.push(chunk.phi);
            return_tok(&mut self.toks, chunk.tok, tok_cap, chunk_bytes);
            self.toks_in_flight -= 1;
            self.fatal.get_or_insert(e);
            return;
        }
        let spare = self.windows.pop();
        match self.carry.try_pass(&chunk.phi, &chunk.tok, spare) {
            Ok((window, hist)) => {
                self.phis.push(chunk.phi);
                let tok_used = chunk
                    .tok
                    .lits
                    .len()
                    .saturating_add(chunk.tok.cmds.len().saturating_mul(4));
                self.max_tok_used = self.max_tok_used.max(tok_used);
                self.max_out_used = self.max_out_used.max(chunk.tok.out_len);
                self.replays.push_back(Replay {
                    seq: self.seq,
                    tok: chunk.tok,
                    window,
                    hist,
                });
                self.seq += 1;
                self.kept += 1;
            }
            Err(e) => {
                self.phis.push(chunk.phi);
                return_tok(&mut self.toks, chunk.tok, tok_cap, chunk_bytes);
                self.toks_in_flight -= 1;
                self.fatal.get_or_insert(e);
            }
        }
    }

    fn drain(
        &mut self,
        n: usize,
        stretch_stop: u64,
        tok_cap: usize,
        chunk_bytes: usize,
    ) -> Option<(CommittedChunk, u64)> {
        while !self.continuing {
            // Drop any leading skipped intervals (`NO_START`).
            while matches!(
                self.commits.front(),
                Some(Pending {
                    done: Some(Ok(None)),
                    ..
                })
            ) {
                self.commits.pop_front();
            }
            if !self.commits.front().is_some_and(|c| c.done.is_some()) {
                break;
            }
            let front = self.commits.front().unwrap();
            let is_finished = matches!(
                front.done.as_ref().unwrap(),
                Ok(Some(c)) if c.tok.finished
            );
            let is_err = front.done.as_ref().unwrap().is_err();
            if is_err {
                let front = self.commits.pop_front()?;
                if let Some(Err(e)) = front.done {
                    self.fatal.get_or_insert(e);
                }
                return None;
            }
            if is_finished {
                let front = self.commits.pop_front()?;
                let chunk = front.done?.ok()??;
                let end = chunk.tok.end_bitpos;
                self.dispatched = true;
                while let Some(later) = self.commits.pop_front() {
                    if let Some(Ok(Some(disc))) = later.done {
                        self.phis.push(disc.phi);
                        return_tok(&mut self.toks, disc.tok, tok_cap, chunk_bytes);
                        self.toks_in_flight -= 1;
                    }
                }
                self.carry.at = end;
                self.carry.finished = true;
                self.commit(chunk, tok_cap, chunk_bytes);
                self.ended = true;
                return None;
            }

            // Not finished: need the next valid start boundary >= end.
            let front_k = front.k;
            let end = match front.done.as_ref().unwrap() {
                Ok(Some(c)) => c.tok.end_bitpos,
                _ => unreachable!(),
            };
            // Check subsequent intervals in `commits[1..]`.
            let mut drop_count = 0usize;
            let mut next_bp: Option<u64> = None;
            let mut must_wait = false;
            for c in self.commits.iter().skip(1) {
                if matches!(c.done, Some(Ok(None))) {
                    drop_count += 1;
                    continue;
                }
                match c.start {
                    None => {
                        must_wait = true;
                        break;
                    }
                    Some(bp) if bp < end => {
                        drop_count += 1;
                    }
                    Some(bp) => {
                        next_bp = Some(bp);
                        break;
                    }
                }
            }
            // Immediately discard already-known dead entries (`NO_START` or `bp < end`)
            // even if we still have to wait for the next interval's start boundary.
            for _ in 0..drop_count {
                let disc = self.commits.remove(1).unwrap();
                if let Some(Ok(Some(d))) = disc.done {
                    self.phis.push(d.phi);
                    return_tok(&mut self.toks, d.tok, tok_cap, chunk_bytes);
                    self.toks_in_flight -= 1;
                    self.recoveries += 1;
                } else if disc.start.is_some() {
                    // Was skipped by false-positive start before worker completed.
                    self.recoveries += 1;
                }
            }
            if must_wait {
                break;
            }
            let next_val = match next_bp {
                Some(bp) => bp,
                None if self.next < n => break, // Wait until another interval is dispatched.
                None => stretch_stop,
            };

            let front = self.commits.pop_front()?;
            let chunk = front.done?.ok()??;

            let last = self.commits.is_empty() && self.next == n && end >= next_val;
            if end == next_val && !last {
                self.commit(chunk, tok_cap, chunk_bytes);
                if self.fatal.is_some() {
                    return None;
                }
                continue;
            }
            if !last {
                self.commits.push_front(Pending {
                    k: front_k,
                    start: front.start,
                    done: None,
                });
                self.continuing = true;
                return Some((chunk, next_val));
            }
            // End of stretch.
            self.dispatched = true;
            while let Some(later) = self.commits.pop_front() {
                if let Some(Ok(Some(disc))) = later.done {
                    self.phis.push(disc.phi);
                    return_tok(&mut self.toks, disc.tok, tok_cap, chunk_bytes);
                    self.toks_in_flight -= 1;
                }
            }
            self.carry.at = end;
            self.carry.finished = chunk.tok.finished;
            self.commit(chunk, tok_cap, chunk_bytes);
            self.ended = true;
            if self.fatal.is_some() {
                return None;
            }
        }
        None
    }

    fn finished(&self) -> bool {
        self.ended
            && self.replays.is_empty()
            && self.written == self.seq
            && self.toks_in_flight == 0
            && self.outs_in_flight == 0
            && self.checks_in_flight == 0
    }
}

struct Alarm<'a, 'b>(&'a Mutex<State<'b>>, &'a Condvar);

impl Alarm<'_, '_> {
    fn disarm(self) {
        std::mem::forget(self);
    }
}

impl Drop for Alarm<'_, '_> {
    fn drop(&mut self) {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .fatal
            .get_or_insert("a thread panicked");
        self.1.notify_all();
    }
}

fn return_in_buf(pool: &mut Vec<Vec<u8>>, buf: Vec<u8>, cap: usize, max_keep: usize) {
    if pool.len() < cap && buf.capacity() <= max_keep {
        pool.push(buf);
    }
}

fn publish_found(slot: &AtomicU64, val: u64) -> u64 {
    match slot.compare_exchange(UNSEARCHED, val, Ordering::AcqRel, Ordering::Acquire) {
        Ok(_) => val,
        Err(existing) => existing,
    }
}

fn peek_dynamic_next(
    lut: &Lut16Nibble,
    hdr_dec: &mut HeaderDecoder,
    buf: &[u8],
    from_rel: u64,
    to_rel: u64,
) -> Option<u64> {
    lut_find_block_nibble(lut, hdr_dec, buf, from_rel, to_rel)
}

#[allow(clippy::too_many_arguments)]
fn run_single_chunk(
    file: &File,
    file_len: u64,
    end: u64,
    body_end: u64,
    sink: &mut impl Write,
    scratch: &mut Scratch,
    carry: &mut Carry,
    stats: &mut Stats,
    one_member: bool,
) -> Result<(), FileStreamErr> {
    let base = carry.at / 8;
    let initial_end = if end >= body_end {
        file_len
    } else {
        end.saturating_add(128 << 10).min(file_len)
    };
    let mut slack = 256u64 << 10;
    let mut buf_end = initial_end;
    let mut buf = scratch.in_bufs.pop().unwrap_or_default();
    let len = (buf_end - base) as usize;
    read_range_into(file, base, len, &mut buf)?;
    if one_member {
        let chk_len = (end.min(body_end) - base) as usize;
        if another_member(&buf[..len], 0, chk_len) {
            scratch.in_bufs.push(buf);
            return Err(FileStreamErr::Invalid(SEVERAL_MEMBERS));
        }
    }
    let stretch_stop = if end >= body_end { u64::MAX } else { end * 8 };
    let start_rel = carry.at - base * 8;
    let stop_rel = if stretch_stop == u64::MAX {
        u64::MAX
    } else {
        stretch_stop - base * 8
    };
    // Save carry fields in case we need to retry after extending on `input overrun`.
    let orig_finished = carry.finished;
    let orig_out_bytes = carry.out_bytes;
    match decode_direct_stretch_to(
        &buf[..len + PAD],
        len,
        start_rel,
        stop_rel,
        sink,
        &mut scratch.direct,
        carry,
    ) {
        Ok(()) => {
            carry.at += base * 8;
            stats.chunks_kept += 1;
            let max_keep = 2usize << 20;
            return_in_buf(&mut scratch.in_bufs, buf, 1, max_keep);
            Ok(())
        }
        Err("input overrun") if buf_end < file_len && carry.out_bytes == orig_out_bytes => {
            let new_end = buf_end.saturating_add(slack).min(file_len);
            slack = slack.saturating_mul(2);
            let old_len = (buf_end - base) as usize;
            let new_len =
                usize::try_from(new_end - base).map_err(|_| FileStreamErr::Invalid(OOM))?;
            extend_range_into(file, base, old_len, new_len, &mut buf)?;
            buf_end = new_end;
            carry.finished = orig_finished;
            let mut len_updated = new_len;
            run_single_chunk_retry(
                file,
                file_len,
                base,
                buf_end,
                &mut len_updated,
                slack,
                start_rel,
                stop_rel,
                &mut buf,
                sink,
                scratch,
                carry,
                stats,
            )
        }
        Err(e) => {
            let max_keep = 2usize << 20;
            return_in_buf(&mut scratch.in_bufs, buf, 1, max_keep);
            Err(FileStreamErr::Invalid(e))
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_single_chunk_retry(
    file: &File,
    file_len: u64,
    base: u64,
    mut buf_end: u64,
    len: &mut usize,
    mut slack: u64,
    start_rel: u64,
    stop_rel: u64,
    buf: &mut Vec<u8>,
    sink: &mut impl Write,
    scratch: &mut Scratch,
    carry: &mut Carry,
    stats: &mut Stats,
) -> Result<(), FileStreamErr> {
    let orig_finished = carry.finished;
    let orig_out_bytes = carry.out_bytes;
    loop {
        match decode_direct_stretch_to(
            &buf[..*len + PAD],
            *len,
            start_rel,
            stop_rel,
            sink,
            &mut scratch.direct,
            carry,
        ) {
            Ok(()) => {
                carry.at += base * 8;
                stats.chunks_kept += 1;
                let taken = std::mem::take(buf);
                return_in_buf(&mut scratch.in_bufs, taken, 1, 2usize << 20);
                return Ok(());
            }
            Err("input overrun") if buf_end < file_len && carry.out_bytes == orig_out_bytes => {
                let new_end = buf_end.saturating_add(slack).min(file_len);
                slack = slack.saturating_mul(2);
                let old_len = *len;
                let new_len =
                    usize::try_from(new_end - base).map_err(|_| FileStreamErr::Invalid(OOM))?;
                extend_range_into(file, base, old_len, new_len, buf)?;
                buf_end = new_end;
                *len = new_len;
                carry.finished = orig_finished;
            }
            Err(e) => {
                let taken = std::mem::take(buf);
                return_in_buf(&mut scratch.in_bufs, taken, 1, 2usize << 20);
                return Err(FileStreamErr::Invalid(e));
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn pipeline_file(
    file: &File,
    file_len: u64,
    body_end: u64,
    base_byte: u64,
    end: u64,
    n: usize,
    threads: usize,
    chunk: usize,
    cap: usize,
    sink: &mut impl Write,
    scratch: &mut Scratch,
    carry: &mut Carry,
    stats: &mut Stats,
    one_member: bool,
) -> Result<(), FileStreamErr> {
    let (threads, cap) = (threads.max(1), cap.max(1));
    let stretch_stop = if end >= body_end { u64::MAX } else { end * 8 };
    let tok_cap = (threads + (threads * 2 / 5).clamp(1, 4))
        .min(cap.saturating_add(2))
        .max(1);
    let out_cap = threads
        .div_ceil(2)
        .clamp(1, 6)
        .min(cap)
        .min(n.saturating_sub(1).max(1))
        .max(1);
    let ring_cap = out_cap + 1;
    let lookahead = (chunk / 4).clamp(64 << 10, 192 << 10) as u64;
    let dynamic_peek = (lookahead as usize).min(STORED_AFTER.unwrap_or(64 << 10)) as u64;
    let max_in_cap = (chunk.saturating_add(lookahead as usize).saturating_add(PAD))
        .saturating_mul(2)
        .max(2 << 20);

    let mut found: Vec<AtomicU64> = Vec::new();
    found.try_reserve_exact(n).map_err(|_| OOM)?;
    found.push(AtomicU64::new(carry.at));
    for _ in 1..n {
        found.push(AtomicU64::new(UNSEARCHED));
    }
    let several = AtomicBool::new(false);
    let lut = global_lut16_nib();

    let mut head_buf = std::mem::take(&mut scratch.head_buf);
    if head_buf.len() < REPLAY_BUF_LEN {
        drop(head_buf);
        head_buf = try_alloc_zeroed(REPLAY_BUF_LEN).ok_or(OOM)?;
    }
    let mut commits = VecDeque::new();
    commits.try_reserve_exact(tok_cap + 1).map_err(|_| OOM)?;
    let mut replays = VecDeque::new();
    replays.try_reserve_exact(tok_cap + 1).map_err(|_| OOM)?;
    let mut ready: Vec<Option<Ready>> = Vec::new();
    ready.try_reserve_exact(ring_cap).map_err(|_| OOM)?;
    ready.resize_with(ring_cap, || None);

    let mut p1s = std::mem::take(&mut scratch.p1s);
    let mut phis = std::mem::take(&mut scratch.phis);
    let mut toks = std::mem::take(&mut scratch.toks);
    let mut outs = std::mem::take(&mut scratch.outs);
    let mut windows = std::mem::take(&mut scratch.windows);
    let mut in_bufs = std::mem::take(&mut scratch.in_bufs);
    p1s.truncate(threads);
    phis.truncate(tok_cap);
    toks.truncate(tok_cap);
    outs.truncate(out_cap);
    windows.truncate(tok_cap + 2);
    in_bufs.truncate(threads);
    p1s.try_reserve(threads.saturating_sub(p1s.len()))
        .map_err(|_| OOM)?;
    phis.try_reserve((tok_cap + 1).saturating_sub(phis.len()))
        .map_err(|_| OOM)?;
    toks.try_reserve((tok_cap + 1).saturating_sub(toks.len()))
        .map_err(|_| OOM)?;
    outs.try_reserve((out_cap + 1).saturating_sub(outs.len()))
        .map_err(|_| OOM)?;
    windows
        .try_reserve((tok_cap + 2).saturating_sub(windows.len()))
        .map_err(|_| OOM)?;
    in_bufs
        .try_reserve(threads.saturating_sub(in_bufs.len()))
        .map_err(|_| OOM)?;

    let shared = Mutex::new(State {
        next: 0,
        check_next: if one_member { 0 } else { n },
        checks_in_flight: 0,
        dispatched: false,
        commits,
        continuing: false,
        seq: 0,
        carry,
        replays,
        ready,
        written: 0,
        p1s,
        phis,
        toks,
        outs,
        windows,
        in_bufs,
        toks_in_flight: 0,
        outs_in_flight: 0,
        ended: false,
        fatal: None,
        io_err: None,
        kept: 0,
        recoveries: 0,
        max_tok_used: 0,
        max_out_used: 0,
        max_in_cap,
    });
    let cv = Condvar::new();

    let interval_bounds = |k: usize| -> (u64, u64) {
        let iv_start = base_byte.saturating_add((k as u64).saturating_mul(chunk as u64));
        let iv_end = iv_start.saturating_add(chunk as u64).min(end);
        (iv_start, iv_end)
    };

    let take = |local_p1: &mut Option<Pass1Scratch>, local_in: &mut Option<Vec<u8>>| {
        let mut st = shared.lock().unwrap();
        loop {
            if several.load(Ordering::Relaxed) {
                st.fatal.get_or_insert(SEVERAL_MEMBERS);
            }
            let seq_before = st.seq;
            let further = if st.fatal.is_none() {
                st.drain(n, stretch_stop, tok_cap, chunk)
            } else {
                None
            };
            if st.seq > seq_before {
                cv.notify_all();
            }
            if st.fatal.is_some() {
                if let Some(p1) = local_p1.take() {
                    st.p1s.push(p1);
                }
                if let Some(buf) = local_in.take() {
                    return_in_buf(&mut st.in_bufs, buf, threads, max_in_cap);
                }
                cv.notify_all();
                return Work::Done;
            }
            // In `one_member` mode, complete all member/block checks inside this same scope
            // before any chunk can be delivered (preserving `SEVERAL_MEMBERS` with zero writes).
            if st.check_next < n {
                let k = st.check_next;
                st.check_next += 1;
                st.checks_in_flight += 1;
                if local_in.is_none() {
                    *local_in = st.in_bufs.pop();
                }
                return Work::CheckMember(k);
            }
            if let Some((chunk_state, stop)) = further {
                if local_p1.is_none() {
                    *local_p1 = st.p1s.pop();
                }
                if local_in.is_none() {
                    *local_in = st.in_bufs.pop();
                }
                cv.notify_all();
                return Work::GoOn(chunk_state, stop);
            }
            if st.outs_in_flight < out_cap {
                let max_seq = st.written + out_cap as u64;
                if st.replays.front().is_some_and(|r| r.seq <= max_seq) {
                    let job = st.replays.pop_front().unwrap();
                    let out = take_out(&mut st.outs, job.tok.out_len);
                    st.outs_in_flight += 1;
                    return Work::Replay(job, out);
                }
            }
            if !st.dispatched
                && st.next < n
                && st.toks_in_flight < tok_cap
                && st.commits.len() < tok_cap
            {
                let k = st.next;
                st.next += 1;
                st.dispatched = st.next == n;
                let known = found[k].load(Ordering::Acquire);
                if known == NO_START {
                    st.commits.push_back(Pending {
                        k,
                        start: None,
                        done: Some(Ok(None)),
                    });
                    continue;
                }
                let tok = st.toks.pop().unwrap_or_default();
                let phi = st.phis.pop();
                if local_p1.is_none() {
                    *local_p1 = st.p1s.pop();
                }
                if local_in.is_none() {
                    *local_in = st.in_bufs.pop();
                }
                st.toks_in_flight += 1;
                st.commits.push_back(Pending {
                    k,
                    start: (known < NO_START).then_some(known),
                    done: None,
                });
                return Work::Start(k, tok, phi);
            }
            if st.finished() {
                if let Some(p1) = local_p1.take() {
                    st.p1s.push(p1);
                }
                if let Some(buf) = local_in.take() {
                    return_in_buf(&mut st.in_bufs, buf, threads, max_in_cap);
                }
                cv.notify_all();
                return Work::Done;
            }
            st = cv.wait(st).unwrap();
        }
    };

    let worker = || {
        let alarm = Alarm(&shared, &cv);
        let mut local_p1: Option<Pass1Scratch> = None;
        let mut local_in: Option<Vec<u8>> = None;
        let mut hdr_dec = HeaderDecoder;
        loop {
            match take(&mut local_p1, &mut local_in) {
                Work::Done => {
                    alarm.disarm();
                    break;
                }
                Work::CheckMember(k) => {
                    let (iv_start, iv_end) = interval_bounds(k);
                    let read_end = iv_end.saturating_add(MEMBER_TAIL as u64).min(file_len);
                    let data_len = (read_end - iv_start) as usize;
                    let buf = local_in.get_or_insert_with(Vec::new);
                    let r = read_range_into(file, iv_start, data_len, buf);
                    let mut io_failure = None;
                    let mut inv_failure = None;
                    match r {
                        Ok(()) => {
                            let chk_len = (iv_end - iv_start) as usize;
                            if another_member(&buf[..data_len], 0, chk_len) {
                                several.store(true, Ordering::Release);
                            } else if k > 0 && !several.load(Ordering::Relaxed) {
                                let body_rel = body_end.saturating_sub(iv_start) as usize;
                                let body_rel = body_rel.min(data_len);
                                let to_rel = (iv_end - iv_start) * 8;
                                let found_val = find_block(
                                    lut,
                                    &mut hdr_dec,
                                    &buf[..data_len + PAD],
                                    0,
                                    to_rel,
                                    body_rel,
                                    STORED_AFTER,
                                )
                                .map_or(NO_START, |rel| iv_start * 8 + rel);
                                publish_found(&found[k], found_val);
                            }
                        }
                        Err(FileStreamErr::Io(e)) => io_failure = Some(e),
                        Err(FileStreamErr::Invalid(e)) => inv_failure = Some(e),
                    }
                    let mut st = shared.lock().unwrap();
                    st.checks_in_flight -= 1;
                    if let Some(e) = io_failure {
                        st.io_err.get_or_insert(e);
                        st.fatal.get_or_insert("io error");
                    } else if let Some(e) = inv_failure {
                        st.fatal.get_or_insert(e);
                    } else if several.load(Ordering::Relaxed) {
                        st.fatal.get_or_insert(SEVERAL_MEMBERS);
                    }
                }
                Work::GoOn(mut c, stop_abs) => {
                    let abs_start = c.tok.end_bitpos;
                    let read_base = abs_start / 8;
                    let target_end = if stop_abs == u64::MAX {
                        file_len
                    } else {
                        (stop_abs / 8).saturating_add(lookahead).min(file_len)
                    };
                    let mut buf_end = target_end.max(read_base.saturating_add(16).min(file_len));
                    let mut data_len = (buf_end - read_base) as usize;
                    let buf = local_in.get_or_insert_with(Vec::new);
                    let mut io_failure = None;
                    let r = match read_range_into(file, read_base, data_len, buf) {
                        Ok(()) => {
                            let p1_res = if let Some(p1) = local_p1.as_mut() {
                                Ok(p1)
                            } else {
                                Pass1Scratch::try_new().map(|p1| local_p1.insert(p1))
                            };
                            match p1_res {
                                Ok(p1) => {
                                    // Snapshot `tok` lengths and `phi` so `input overrun` extension
                                    // retries cleanly with zero duplicate tokens.
                                    let orig_lits = c.tok.lits.len();
                                    let orig_cmds = c.tok.cmds.len();
                                    let orig_out = c.tok.out_len;
                                    let orig_blocks = c.tok.blocks;
                                    let orig_pending = c.tok.pending_lit_run;
                                    let orig_phi = c.phi.clone();
                                    let stop_rel = if stop_abs == u64::MAX {
                                        u64::MAX
                                    } else {
                                        stop_abs.saturating_sub(read_base * 8)
                                    };
                                    let mut slack = (chunk as u64).max(256 << 10);
                                    loop {
                                        c.tok.end_bitpos = abs_start - read_base * 8;
                                        match p1.go_on(
                                            &buf[..data_len + PAD],
                                            stop_rel,
                                            &mut c.tok,
                                            &mut c.phi,
                                        ) {
                                            Ok(()) => {
                                                c.tok.end_bitpos += read_base * 8;
                                                break Ok(());
                                            }
                                            Err("input overrun") if buf_end < file_len => {
                                                let new_end =
                                                    buf_end.saturating_add(slack).min(file_len);
                                                slack = slack.saturating_mul(2);
                                                let Ok(new_len) =
                                                    usize::try_from(new_end - read_base)
                                                else {
                                                    break Err(OOM);
                                                };
                                                if let Err(fe) = extend_range_into(
                                                    file, read_base, data_len, new_len, buf,
                                                ) {
                                                    break match fe {
                                                        FileStreamErr::Io(e) => {
                                                            io_failure = Some(e);
                                                            Err("io error")
                                                        }
                                                        FileStreamErr::Invalid(e) => Err(e),
                                                    };
                                                }
                                                buf_end = new_end;
                                                data_len = new_len;
                                                c.tok.lits.truncate(orig_lits);
                                                c.tok.cmds.truncate(orig_cmds);
                                                c.tok.out_len = orig_out;
                                                c.tok.blocks = orig_blocks;
                                                c.tok.pending_lit_run = orig_pending;
                                                c.phi.copy_from_slice(&orig_phi[..]);
                                            }
                                            Err(e) => {
                                                c.tok.end_bitpos = abs_start;
                                                break Err(e);
                                            }
                                        }
                                    }
                                }
                                Err(e) => Err(e),
                            }
                        }
                        Err(FileStreamErr::Io(e)) => {
                            io_failure = Some(e);
                            Err("io error")
                        }
                        Err(FileStreamErr::Invalid(e)) => Err(e),
                    };
                    let mut st = shared.lock().unwrap();
                    st.continuing = false;
                    if let Some(e) = io_failure {
                        st.phis.push(c.phi);
                        return_tok(&mut st.toks, c.tok, tok_cap, chunk);
                        st.toks_in_flight -= 1;
                        st.io_err.get_or_insert(e);
                        st.fatal.get_or_insert("io error");
                    } else {
                        match r {
                            Ok(()) if !c.tok.finished && c.tok.end_bitpos <= abs_start => {
                                st.phis.push(c.phi);
                                return_tok(&mut st.toks, c.tok, tok_cap, chunk);
                                st.toks_in_flight -= 1;
                                st.fatal.get_or_insert("chunk chaining made no progress");
                            }
                            Ok(()) => {
                                st.commits
                                    .front_mut()
                                    .expect("the chunk being continued")
                                    .done = Some(Ok(Some(c)));
                            }
                            Err(e) => {
                                st.phis.push(c.phi);
                                return_tok(&mut st.toks, c.tok, tok_cap, chunk);
                                st.toks_in_flight -= 1;
                                st.fatal.get_or_insert(e);
                            }
                        }
                    }
                }
                Work::Replay(r, mut out) => {
                    let len = r.tok.out_len;
                    let prepared = if out.len() >= len {
                        Ok(())
                    } else if out.capacity() >= len {
                        out.resize(len, 0);
                        Ok(())
                    } else {
                        out = Vec::new();
                        let alloc_len = len.saturating_add(len >> 2).max(len);
                        match try_alloc_zeroed(alloc_len) {
                            Some(buf) => {
                                out = buf;
                                Ok(())
                            }
                            None => Err(OOM),
                        }
                    };
                    let crc = match prepared {
                        Ok(()) => replay(&r.tok, &r.window, r.hist, &mut out[..len]),
                        Err(e) => Err(e),
                    };
                    let mut st = shared.lock().unwrap();
                    return_tok(&mut st.toks, r.tok, tok_cap, chunk);
                    st.toks_in_flight -= 1;
                    st.windows.push(r.window);
                    match crc {
                        Ok(crc) => {
                            let slot = (r.seq as usize) % ring_cap;
                            debug_assert!(st.ready[slot].is_none());
                            st.ready[slot] = Some(Ready {
                                seq: r.seq,
                                out,
                                len,
                                crc,
                            });
                        }
                        Err(e) => {
                            st.outs_in_flight -= 1;
                            return_out(&mut st.outs, out, len, out_cap, chunk);
                            st.fatal.get_or_insert(e);
                        }
                    }
                }
                Work::Start(k, mut tok, phi_opt) => {
                    let (iv_start, iv_end) = interval_bounds(k);
                    let mut buf_end = iv_end.saturating_add(lookahead).min(file_len);
                    let mut loaded_base = iv_start;
                    let mut data_len = 0usize;
                    let buf = local_in.get_or_insert_with(Vec::new);
                    let mut io_failure = None;

                    // 1. Resolve `start_k` (reusing already-published `found[k]` if present).
                    let mut start_k = found[k].load(Ordering::Acquire);
                    let mut buf_ready = false;
                    if start_k == UNSEARCHED {
                        let want = (buf_end - iv_start) as usize;
                        match read_range_into(file, iv_start, want, buf) {
                            Ok(()) => {
                                data_len = want;
                                buf_ready = true;
                                let body_rel =
                                    body_end.saturating_sub(iv_start).min(want as u64) as usize;
                                let to_rel = (iv_end - iv_start) * 8;
                                let found_val = find_block(
                                    lut,
                                    &mut hdr_dec,
                                    &buf[..want + PAD],
                                    0,
                                    to_rel,
                                    body_rel,
                                    STORED_AFTER,
                                )
                                .map_or(NO_START, |rel| iv_start * 8 + rel);
                                start_k = publish_found(&found[k], found_val);
                            }
                            Err(FileStreamErr::Io(e)) => io_failure = Some(e),
                            Err(FileStreamErr::Invalid(e)) => {
                                let mut st = shared.lock().unwrap();
                                if let Some(p) = phi_opt {
                                    st.phis.push(p);
                                }
                                return_tok(&mut st.toks, tok, tok_cap, chunk);
                                st.toks_in_flight -= 1;
                                st.fatal.get_or_insert(e);
                                cv.notify_all();
                                continue;
                            }
                        }
                    }

                    if let Some(e) = io_failure {
                        let mut st = shared.lock().unwrap();
                        if let Some(p) = phi_opt {
                            st.phis.push(p);
                        }
                        return_tok(&mut st.toks, tok, tok_cap, chunk);
                        st.toks_in_flight -= 1;
                        st.io_err.get_or_insert(e);
                        st.fatal.get_or_insert("io error");
                        cv.notify_all();
                        continue;
                    }

                    if start_k == NO_START {
                        let mut st = shared.lock().unwrap();
                        if let Some(p) = phi_opt {
                            st.phis.push(p);
                        }
                        return_tok(&mut st.toks, tok, tok_cap, chunk);
                        st.toks_in_flight -= 1;
                        if let Some(slot) = st.commits.iter_mut().find(|c| c.k == k) {
                            slot.done = Some(Ok(None));
                        }
                        cv.notify_all();
                        continue;
                    }

                    // 2. Ensure `local_in` covers `[start_k / 8 .. target_end]`.
                    let read_base = start_k / 8;
                    if !buf_ready || read_base < loaded_base || read_base >= buf_end {
                        loaded_base = read_base;
                        let known_next = if k + 1 < n {
                            found[k + 1].load(Ordering::Acquire)
                        } else {
                            stretch_stop
                        };
                        buf_end = if known_next < NO_START {
                            (known_next / 8).saturating_add(lookahead).min(file_len)
                        } else if k + 1 == n {
                            if stretch_stop == u64::MAX {
                                file_len
                            } else {
                                (stretch_stop / 8).saturating_add(lookahead).min(file_len)
                            }
                        } else {
                            iv_end.saturating_add(lookahead).min(file_len)
                        };
                        if buf_end < loaded_base {
                            buf_end = file_len;
                        }
                        let data_len_res = usize::try_from(buf_end - loaded_base)
                            .map_err(|_| FileStreamErr::Invalid(OOM))
                            .and_then(|dl| {
                                read_range_into(file, loaded_base, dl, buf).map(|()| dl)
                            });
                        match data_len_res {
                            Ok(dl) => data_len = dl,
                            Err(fe) => {
                                let mut st = shared.lock().unwrap();
                                if let Some(p) = phi_opt {
                                    st.phis.push(p);
                                }
                                return_tok(&mut st.toks, tok, tok_cap, chunk);
                                st.toks_in_flight -= 1;
                                match fe {
                                    FileStreamErr::Io(e) => {
                                        st.io_err.get_or_insert(e);
                                        st.fatal.get_or_insert("io error");
                                    }
                                    FileStreamErr::Invalid(e) => {
                                        st.fatal.get_or_insert(e);
                                    }
                                }
                                cv.notify_all();
                                continue;
                            }
                        }
                    }

                    // 3. Determine `stop_k` (peeking dynamic start in already-loaded tail when safe).
                    let stop_k = if k + 1 == n {
                        stretch_stop
                    } else {
                        let next_cur = found[k + 1].load(Ordering::Acquire);
                        if next_cur < NO_START {
                            next_cur
                        } else if next_cur == UNSEARCHED && buf_end > iv_end {
                            let (_, next_iv_end) = interval_bounds(k + 1);
                            let safe_buf_end = if buf_end < file_len {
                                buf_end.saturating_sub(MEMBER_TAIL as u64)
                            } else {
                                buf_end
                            };
                            let peek_end = iv_end
                                .saturating_add(dynamic_peek)
                                .min(next_iv_end)
                                .min(safe_buf_end);
                            if peek_end > iv_end && iv_end >= loaded_base {
                                let from_rel = (iv_end - loaded_base) * 8;
                                let to_rel = (peek_end - loaded_base) * 8;
                                if let Some(rel) = peek_dynamic_next(
                                    lut,
                                    &mut hdr_dec,
                                    &buf[..data_len + PAD],
                                    from_rel,
                                    to_rel,
                                ) {
                                    publish_found(&found[k + 1], loaded_base * 8 + rel)
                                } else {
                                    iv_end * 8
                                }
                            } else {
                                iv_end * 8
                            }
                        } else {
                            iv_end * 8
                        }
                    };

                    // 4. Decode Pass 1 directly from the L2/L3-hot `local_in` buffer.
                    let phi_res = match phi_opt {
                        Some(p) => Ok(p),
                        None => try_alloc_zeroed_box_u16::<WINDOW>(),
                    };
                    let p1_res = if let Some(p1) = local_p1.as_mut() {
                        Ok(p1)
                    } else {
                        Pass1Scratch::try_new().map(|p1| local_p1.insert(p1))
                    };
                    let mut io_failure = None;
                    let res = match (phi_res, p1_res) {
                        (Ok(mut phi), Ok(p1)) => {
                            let start_rel = start_k - loaded_base * 8;
                            let stop_rel = if stop_k == u64::MAX {
                                u64::MAX
                            } else {
                                stop_k.saturating_sub(loaded_base * 8)
                            };
                            let mut slack = (chunk as u64).max(256 << 10);
                            loop {
                                match p1.start(
                                    &buf[..data_len + PAD],
                                    start_rel,
                                    stop_rel,
                                    &mut tok,
                                    &mut phi,
                                ) {
                                    Ok(()) => {
                                        tok.end_bitpos += loaded_base * 8;
                                        break Ok(CommittedChunk { tok, phi });
                                    }
                                    Err("input overrun") if buf_end < file_len => {
                                        let new_end = buf_end.saturating_add(slack).min(file_len);
                                        slack = slack.saturating_mul(2);
                                        let Ok(new_len) = usize::try_from(new_end - loaded_base)
                                        else {
                                            break Err((OOM, tok, Some(phi)));
                                        };
                                        if let Err(fe) = extend_range_into(
                                            file,
                                            loaded_base,
                                            data_len,
                                            new_len,
                                            buf,
                                        ) {
                                            break match fe {
                                                FileStreamErr::Io(e) => {
                                                    io_failure = Some(e);
                                                    Err(("io error", tok, Some(phi)))
                                                }
                                                FileStreamErr::Invalid(e) => {
                                                    Err((e, tok, Some(phi)))
                                                }
                                            };
                                        }
                                        buf_end = new_end;
                                        data_len = new_len;
                                    }
                                    Err(e) => break Err((e, tok, Some(phi))),
                                }
                            }
                        }
                        (Err(e), _) => Err((e, tok, None)),
                        (Ok(phi), Err(e)) => Err((e, tok, Some(phi))),
                    };

                    // 5. Commit result into ordered `commits` queue.
                    let mut st = shared.lock().unwrap();
                    let mut pending = st.commits.iter_mut().find(|c| c.k == k && c.done.is_none());
                    if let Some(slot) = pending.as_deref_mut() {
                        slot.start = Some(start_k);
                    }
                    if let Some(ioe) = io_failure {
                        if let Err((_, tok, phi)) = res {
                            if let Some(p) = phi {
                                st.phis.push(p);
                            }
                            return_tok(&mut st.toks, tok, tok_cap, chunk);
                            st.toks_in_flight -= 1;
                        }
                        st.io_err.get_or_insert(ioe);
                        st.fatal.get_or_insert("io error");
                    } else {
                        match (pending, res) {
                            (Some(c), Ok(done_chunk)) => c.done = Some(Ok(Some(done_chunk))),
                            (Some(c), Err((e, tok, phi))) => {
                                if e != OOM {
                                    c.done = Some(Err(e));
                                }
                                if let Some(p) = phi {
                                    st.phis.push(p);
                                }
                                return_tok(&mut st.toks, tok, tok_cap, chunk);
                                st.toks_in_flight -= 1;
                                if e == OOM {
                                    st.fatal.get_or_insert(OOM);
                                }
                            }
                            (None, Ok(done_chunk)) => {
                                st.phis.push(done_chunk.phi);
                                return_tok(&mut st.toks, done_chunk.tok, tok_cap, chunk);
                                st.toks_in_flight -= 1;
                            }
                            (None, Err((e, tok, phi))) => {
                                if let Some(p) = phi {
                                    st.phis.push(p);
                                }
                                return_tok(&mut st.toks, tok, tok_cap, chunk);
                                st.toks_in_flight -= 1;
                                if e == OOM {
                                    st.fatal.get_or_insert(OOM);
                                }
                            }
                        }
                    }
                }
            }
            cv.notify_all();
        }
    };

    std::thread::scope(|sc| {
        let alarm = Alarm(&shared, &cv);
        let started = (0..threads.min(tok_cap).min(n))
            .take_while(|_| {
                std::thread::Builder::new()
                    .stack_size(WORKER_STACK)
                    .spawn_scoped(sc, worker)
                    .is_ok()
            })
            .count();
        if started == 0 {
            shared.lock().unwrap().fatal.get_or_insert(NO_THREAD);
        }
        loop {
            let task = {
                let mut st = shared.lock().unwrap();
                loop {
                    if st.fatal.is_some() || st.finished() {
                        break CallerTask::Done;
                    }
                    // Wait until all `one_member` checks complete before writing any byte.
                    if st.check_next < n || st.checks_in_flight > 0 {
                        st = cv.wait(st).unwrap();
                        continue;
                    }
                    let seq = st.written;
                    let slot = (seq as usize) % ring_cap;
                    if st.ready[slot].as_ref().is_some_and(|r| r.seq == seq) {
                        let job = st.ready[slot].take().unwrap();
                        break CallerTask::Write(job);
                    }
                    if st.replays.front().is_some_and(|r| r.seq == seq) {
                        let r = st.replays.pop_front().unwrap();
                        break CallerTask::HeadReplay(r);
                    }
                    st = cv.wait(st).unwrap();
                }
            };
            match task {
                CallerTask::Done => {
                    alarm.disarm();
                    return;
                }
                CallerTask::Write(job) => {
                    let wrote = sink.write_all(&job.out[..job.len]);
                    let mut st = shared.lock().unwrap();
                    st.outs_in_flight -= 1;
                    return_out(&mut st.outs, job.out, job.len, out_cap, chunk);
                    if wrote.is_err() {
                        st.fatal.get_or_insert("sink write failed");
                    } else {
                        st.carry.checksum(job.crc, job.len);
                        st.written += 1;
                    }
                    cv.notify_all();
                }
                CallerTask::HeadReplay(r) => {
                    let len = r.tok.out_len;
                    let crc = replay_to_sink(&r.tok, &r.window, r.hist, &mut head_buf, sink);
                    let mut st = shared.lock().unwrap();
                    return_tok(&mut st.toks, r.tok, tok_cap, chunk);
                    st.toks_in_flight -= 1;
                    st.windows.push(r.window);
                    match crc {
                        Ok(crc) => {
                            st.carry.checksum(crc, len);
                            st.written += 1;
                        }
                        Err(e) => {
                            st.fatal.get_or_insert(e);
                        }
                    }
                    cv.notify_all();
                }
            }
        }
    });

    let mut st = shared.into_inner().unwrap();
    let used_p1 = st.kept.min(threads);
    let used_tok = st.kept.min(tok_cap);
    let used_out = st.kept.min(out_cap);
    let max_tok_keep = st
        .max_tok_used
        .saturating_mul(2)
        .max(chunk.saturating_mul(6))
        .max(2 << 20);
    let max_out_keep = st
        .max_out_used
        .saturating_mul(2)
        .max(chunk.saturating_mul(8))
        .max(4 << 20);
    st.p1s.truncate(used_p1);
    st.phis.truncate(used_p1);
    st.windows.truncate(used_tok + 1);
    st.toks.retain(|t| t.capacity_bytes() <= max_tok_keep);
    st.toks.truncate(used_tok);
    st.outs.retain(|o| o.capacity() <= max_out_keep);
    st.outs.truncate(used_out);
    st.in_bufs.retain(|b| b.capacity() <= st.max_in_cap);
    st.in_bufs.truncate(used_p1);
    scratch.p1s = st.p1s;
    scratch.phis = st.phis;
    scratch.toks = st.toks;
    scratch.outs = st.outs;
    scratch.windows = st.windows;
    scratch.in_bufs = st.in_bufs;
    scratch.head_buf = head_buf;
    if let Some(ioe) = st.io_err {
        return Err(FileStreamErr::Io(ioe));
    }
    if let Some(e) = st.fatal {
        return Err(FileStreamErr::Invalid(e));
    }
    stats.chunks_kept += st.kept;
    stats.fp_recoveries += st.recoveries;
    Ok(())
}

/// Decode a regular Unix file to `sink` using bounded per-worker `FileExt::read_at` buffers and a
/// single fused thread pool per stretch (avoiding whole-file buffering and `find_chunks` barriers).
#[allow(clippy::too_many_arguments)]
pub fn decode_file_stream(
    file: &File,
    file_len: u64,
    threads: usize,
    chunk: usize,
    cap: usize,
    mut sink: impl Write,
    scratch: &mut Scratch,
    one_member: bool,
) -> Result<Stats, FileStreamErr> {
    if file_len == 0 {
        return Err(FileStreamErr::Invalid("empty gzip input"));
    }
    let chunk = chunk.max(1);
    let mut stats = Stats::default();
    let mut horizon = FileHorizon::new(chunk);
    let mut pos = 0u64;
    let body_end = file_len.saturating_sub(8);
    let mut used_pipeline = false;

    while pos < file_len {
        let body = parse_header_at(file, file_len, pos)?;
        if body.saturating_add(8) > file_len {
            return Err(FileStreamErr::Invalid("truncated gzip trailer"));
        }
        let mut carry = Carry::try_new(0)?;
        carry.at = body.saturating_mul(8);
        horizon.member(file, file_len, body)?;
        loop {
            let (end, stretch_chunk) = horizon.stretch(carry.at / 8, body_end, chunk);
            let base = carry.at / 8;
            let n = end
                .saturating_sub(base)
                .div_ceil(stretch_chunk as u64)
                .max(1) as usize;
            let check_one = one_member && stats.stretches == 0;
            stats.stretches += 1;
            if check_one && end < body_end {
                return Err(FileStreamErr::Invalid(SEVERAL_MEMBERS));
            }
            if n <= 1 {
                run_single_chunk(
                    file, file_len, end, body_end, &mut sink, scratch, &mut carry, &mut stats,
                    check_one,
                )?;
            } else {
                used_pipeline = true;
                pipeline_file(
                    file,
                    file_len,
                    body_end,
                    base,
                    end,
                    n,
                    threads,
                    stretch_chunk,
                    cap,
                    &mut sink,
                    scratch,
                    &mut carry,
                    &mut stats,
                    check_one,
                )?;
            }
            if carry.finished {
                break;
            }
            horizon.further();
        }
        let end = carry.at / 8;
        if end.saturating_add(8) > file_len {
            return Err(FileStreamErr::Invalid("truncated gzip trailer"));
        }
        let mut trailer = [0u8; 8];
        read_exact_at(file, end, &mut trailer)?;
        let _ = verify_trailer(&trailer, 0, carry.crc.finalize(), carry.out_bytes as u32)?;
        pos = end + 8;
        horizon.done(end - body);
        stats.members += 1;
        stats.out_bytes += carry.out_bytes;
    }

    if !used_pipeline {
        scratch.clear_mt();
    }
    Ok(stats)
}

#[cfg(test)]
mod tests {
    use crate::{Decoder, Error, Input};
    use std::path::PathBuf;

    struct TempFile(PathBuf);

    impl TempFile {
        fn new(name: &str, bytes: &[u8]) -> Self {
            let path =
                std::env::temp_dir().join(format!("upigz-fs-{}-{name}.gz", std::process::id()));
            std::fs::write(&path, bytes).unwrap();
            Self(path)
        }
    }

    impl Drop for TempFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    fn make_gz(raw: &[u8], level: u8) -> Vec<u8> {
        let mut gz = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3];
        gz.extend(miniz_oxide::deflate::compress_to_vec(raw, level));
        gz.extend(crc32fast::hash(raw).to_le_bytes());
        gz.extend((raw.len() as u32).to_le_bytes());
        gz
    }

    fn pseudo_text(len: usize, seed: u32) -> Vec<u8> {
        let mut x = seed;
        (0..len)
            .map(|i| {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                if (i / 17) % 5 == 0 {
                    b'a' + (x >> 29) as u8
                } else {
                    b'0' + ((i ^ (x as usize >> 20)) % 10) as u8
                }
            })
            .collect()
    }

    fn assert_matches_decode_to(name: &str, gz: &[u8], threads: usize, chunk_bytes: usize) {
        let tf = TempFile::new(name, gz);
        let input = Input::from(gz);
        let mut mem_out = Vec::new();
        let mem_res = Decoder::new()
            .threads(threads)
            .chunk_size(chunk_bytes)
            .decode_to(&input, &mut mem_out);

        let mut file_out = Vec::new();
        let file_res = Decoder::new()
            .threads(threads)
            .chunk_size(chunk_bytes)
            .decode_file_to(&tf.0, &mut file_out);

        match (mem_res, file_res) {
            (Ok(m), Ok(f)) => {
                assert_eq!(m, f, "{name} t={threads} c={chunk_bytes}: length mismatch");
                assert_eq!(
                    mem_out, file_out,
                    "{name} t={threads} c={chunk_bytes}: byte mismatch"
                );
            }
            (Err(me), Err(fe)) => {
                assert_eq!(
                    me.to_string(),
                    fe.to_string(),
                    "{name} t={threads} c={chunk_bytes}: error text mismatch"
                );
                assert!(
                    matches!(
                        (&me, &fe),
                        (Error::Invalid(_), Error::Invalid(_)) | (Error::Io(_), Error::Io(_))
                    ),
                    "{name} t={threads} c={chunk_bytes}: error variant mismatch"
                );
            }
            (m, f) => {
                panic!("{name} t={threads} c={chunk_bytes}: outcome mismatch mem={m:?} file={f:?}")
            }
        }
    }

    #[test]
    fn file_stream_matches_decode_to_across_thread_and_chunk_grids() {
        let raw = pseudo_text(1_200_000, 11);
        let gz = make_gz(&raw, 6);
        for t in [1, 2, 4, 10, 20] {
            for c in [0, 16 << 10, 64 << 10, 256 << 10] {
                assert_matches_decode_to("grid", &gz, t, c);
            }
        }
    }

    #[test]
    fn file_stream_handles_stored_incompressible_and_no_start_intervals() {
        // Pseudo-random incompressible bytes yield stored blocks (`BTYPE=0`) and sparse dynamic starts.
        let mut x = 0x1234_5678u32;
        let raw: Vec<u8> = (0..450_000)
            .map(|_| {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (x >> 24) as u8
            })
            .collect();
        let gz = make_gz(&raw, 1);
        for t in [2, 4, 10] {
            // Very small chunk forces `NO_START` intervals and overrun extension retries.
            assert_matches_decode_to("stored", &gz, t, 8 << 10);
        }
    }

    #[test]
    fn file_stream_handles_single_huge_deflate_block_exceeding_lookahead() {
        // Level-0 single-member or large dynamic block spanning multiple chunks.
        let raw = pseudo_text(600_000, 99);
        let gz = make_gz(&raw, 6);
        assert_matches_decode_to("huge_block", &gz, 4, 16 << 10);
        let mut dec = Decoder::new().threads(4).chunk_size(16 << 10);
        let tf = TempFile::new("huge_reuse", &gz);
        let mut out = Vec::new();
        let n = dec.decode_file_to(&tf.0, &mut out).unwrap();
        assert_eq!(n as usize, raw.len());
        assert_eq!(out, raw);
        // Reusing the same Decoder on a smaller file should match and release excess pools.
        let small = make_gz(b"tiny payload", 6);
        let tf_small = TempFile::new("small_reuse", &small);
        out.clear();
        assert_eq!(dec.decode_file_to(&tf_small.0, &mut out).unwrap(), 12);
        assert_eq!(out, b"tiny payload");
    }

    #[test]
    fn file_stream_multi_member_bgzf_and_malformed_parity() {
        let m1 = pseudo_text(350_000, 3);
        let m2 = pseudo_text(350_000, 7);
        let mut two = make_gz(&m1, 6);
        two.extend(make_gz(&m2, 6));
        assert_matches_decode_to("two_large", &two, 4, 32 << 10);

        let mut bgzf = Vec::new();
        for i in 0..24u32 {
            bgzf.extend(make_gz(&pseudo_text(32_000, i + 1), 6));
        }
        assert_matches_decode_to("bgzf", &bgzf, 4, 16 << 10);

        let mut bad_crc = two.clone();
        let len = bad_crc.len();
        bad_crc[len - 8] ^= 0xff;
        assert_matches_decode_to("bad_crc", &bad_crc, 4, 32 << 10);

        let mut bad_isize = two.clone();
        bad_isize[len - 4] ^= 0x01;
        assert_matches_decode_to("bad_isize", &bad_isize, 4, 32 << 10);

        let mut trailing_zero = two.clone();
        trailing_zero.push(0);
        assert_matches_decode_to("trailing_zero", &trailing_zero, 4, 32 << 10);

        let mut trailing_junk = two.clone();
        trailing_junk.extend_from_slice(b"junk");
        assert_matches_decode_to("trailing_junk", &trailing_junk, 4, 32 << 10);

        assert_matches_decode_to("trunc_1", &two[..len - 1], 4, 32 << 10);
        assert_matches_decode_to("trunc_mid", &two[..len / 2], 4, 32 << 10);
    }
}
