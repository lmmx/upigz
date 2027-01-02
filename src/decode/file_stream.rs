//! Bounded-slab overlapped streaming file decoder.
//!
//! Reads a regular Unix file on demand directly inside the single decode thread pool using a small
//! bounded pool of reusable slabs (`<= tok_cap`), eliminating:
//! - the exposed whole-file read barrier before decoding starts;
//! - whole-file first-touch page faults and kernel page zeroing (slabs stay faulted and L3-warm);
//! - the separate `find_chunks` thread-pool spawn/join barrier and whole-file `another_member` scan;
//! - whole-file input teardown (`munmap` / `exit_mmap`) of tens or hundreds of MiB.
//!
//! Correctness invariant (zero fake bytes):
//! A slab covering `[base .. base + valid]` has **no** zero padding while `base + valid` is before
//! real EOF (`!at_eof`). Every byte ever observed by `TokenDecoder` is a real byte from the file,
//! so any `Ok(())` or non-overrun error is bit-for-bit identical to decoding the whole file in
//! memory. Only `Err("input overrun")` with `!at_eof` extends the slab with further real bytes from
//! the file (never re-reading already-read bytes, never writing to `sink` until committed in order).
//! Only when true EOF is reached are [`super::PAD`] zero bytes written after `valid`.

#[cfg(unix)]
mod unix_impl {
    use std::collections::VecDeque;
    use std::fs::File;
    use std::io::{self, ErrorKind, Seek, SeekFrom, Write};
    use std::os::unix::fs::FileExt;
    use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
    use std::sync::{Condvar, Mutex, PoisonError};
    use std::time::{Duration, Instant};

    use super::super::direct::try_alloc_zeroed;
    use super::super::finder::{find_block, header_close};
    use super::super::gzip::{parse_header, verify_trailer};
    use super::super::header::Decoder as HeaderDecoder;
    use super::super::lut::{global_lut16_nib, lut_find_block_nibble};
    use super::super::replay::{replay, replay_to_sink, TokenStream, REPLAY_BUF_LEN, WINDOW};
    use super::super::room::{room_for, Room};
    use super::super::stream::{return_out, return_tok, take_out, workers, Pass1Scratch, Scratch};
    use super::super::{
        try_alloc_zeroed_box_u16, Carry, Err, Stats, NO_THREAD, OOM, PAD, STORED_AFTER,
        WORKER_STACK,
    };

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

    const KIB: usize = 1 << 10;
    const MIB: usize = 1 << 20;
    /// Shorter files decode faster without slab-pipeline setup overhead.
    const LONG_FILE: usize = 4 * MIB;
    /// Small-chunk threshold matching `src/lib.rs` (`SMALL_CHUNKS_FROM` / `LONG`).
    const SMALL_CHUNKS_FROM: usize = 10;
    const SMALL_CHUNKS_MIN_SIZE: usize = 6 * MIB;
    /// Probe prefix for header parsing and small-member (`header_close`) detection.
    const PROBE_LEN: usize = 128 * KIB + 32;
    /// Safety margin left at the end of a slab's overlap tail when searching for the next dynamic
    /// block header so `HeaderDecoder` has real bytes ahead of it.
    const SEARCH_MARGIN: usize = 4 * KIB;
    /// Sentinel in `starts[k]` meaning interval `k` has not been searched yet.
    const UNKNOWN: u64 = 0;
    /// Sentinel in `starts[k]` meaning interval `k` contains no valid block start.
    const NO_START: u64 = u64::MAX;
    /// Internal error sentinel for an I/O failure captured in `io_err`.
    const IO_FAILED: Err = "input read failed";
    /// Internal error sentinel for a sink write failure captured by `Sink`.
    const SINK_FAILED: Err = "sink write failed";
    /// Internal error sentinel: the member starts with a block longer than 1 MiB (ISA-L's fastest level
    /// writes the whole member as one), or with [`UNSPLIT`] bytes in which no block start is found.
    /// Found before anything is written, so the member can be decoded from memory instead: on one
    /// thread, and without keeping it all as tokens.
    const NOTHING_TO_SPLIT: Err = "nothing to split";
    const UNSPLIT: usize = 4 * MIB;

    /// Overlap tail read past each interval's nominal end so almost every chunk (including up to
    /// 65.5 KiB stored blocks on Silesia) finds the next start and finishes its boundary block in
    /// one `pread` without slab extension or re-decode.
    const OVERLAP: usize = 80 * KIB;
    /// A chunk that outruns its slab is decoded again from its start. So the chunks after it read as far
    /// past their ends as it had to, up to this.
    const MAX_OVERLAP: usize = MIB;

    /// Adaptive pacer for genuinely slow-disk reads (< ~100 MB/s): keeps `pread` strictly in-order
    /// when most recent reads are slow, while other workers continue decoding and replaying in
    /// parallel. Warm page-cache reads and fast NVMe/SSD reads run in parallel without false
    /// serialization under thread oversubscription.
    struct ReadPacer {
        read: usize,
        slow: usize,
    }

    impl ReadPacer {
        fn new() -> Self {
            Self { read: 0, slow: 0 }
        }

        fn in_turn(&self) -> bool {
            self.slow >= 3 && self.slow * 2 > self.read
        }

        fn record(&mut self, slow: bool) {
            if !self.in_turn() {
                self.read += 1;
                self.slow += usize::from(slow);
            }
        }

        /// Threshold for a genuinely slow (spinning-disk / throttled) read of `len` bytes: slower
        /// than ~100 MB/s, with a 5 ms floor so OS scheduler preemptions never false-trigger.
        fn is_slow(len: usize, elapsed: Duration) -> bool {
            let limit_us = ((len as u64) / 100).max(5000);
            elapsed > Duration::from_micros(limit_us)
        }
    }

    fn paced_read_exact_at(
        file: &File,
        dst: &mut [u8],
        offset: u64,
        pacer: &Mutex<ReadPacer>,
    ) -> io::Result<()> {
        let guard = pacer.lock().unwrap_or_else(PoisonError::into_inner);
        let held = guard.in_turn().then_some(guard);
        let t0 = Instant::now();
        let res = file.read_exact_at(dst, offset);
        let slow = ReadPacer::is_slow(dst.len(), t0.elapsed());
        let mut g = held.unwrap_or_else(|| pacer.lock().unwrap_or_else(PoisonError::into_inner));
        g.record(slow);
        res
    }

    /// Read from `file` at `offset` until EOF, appending into `buf[valid..]` fallibly.
    /// Returns the new `valid` length.
    fn read_to_eof_at(
        file: &File,
        buf: &mut Vec<u8>,
        mut valid: usize,
        mut offset: u64,
    ) -> Result<usize, ReadErr> {
        let mut step = 64 * KIB;
        loop {
            let need = valid
                .checked_add(step)
                .and_then(|v| v.checked_add(PAD))
                .ok_or(ReadErr::Oom)?;
            if buf.len() < need {
                buf.try_reserve(need - buf.len())
                    .map_err(|_| ReadErr::Oom)?;
                buf.resize(need, 0);
            }
            match file.read_at(&mut buf[valid..valid + step], offset) {
                Ok(0) => return Ok(valid),
                Ok(n) => {
                    valid += n;
                    offset += n as u64;
                    if n == step && step < MIB {
                        step *= 2;
                    }
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(ReadErr::Io(e)),
            }
        }
    }

    enum ReadErr {
        Oom,
        Io(io::Error),
    }

    /// A contiguous slice of real file bytes `[base .. base + valid]`, with `[0; PAD]` appended
    /// ONLY when `at_eof == true`.
    struct Slab {
        base: usize,
        valid: usize,
        at_eof: bool,
        buf: Vec<u8>,
    }

    impl Slab {
        fn as_slice(&self) -> &[u8] {
            if self.at_eof {
                &self.buf[..self.valid + PAD]
            } else {
                &self.buf[..self.valid]
            }
        }

        /// Load `[base .. want_end)` into a pooled (or freshly allocated) buffer, reusing `probe`
        /// for `base < probe.len()` when supplied.
        fn load(
            mut buf: Vec<u8>,
            file: &File,
            file_size: usize,
            base: usize,
            want_end: usize,
            probe: Option<&[u8]>,
            pacer: &Mutex<ReadPacer>,
        ) -> Result<Self, ReadErr> {
            let want_end = want_end.min(file_size);
            let want_len = want_end.saturating_sub(base);
            let need_cap = want_len.checked_add(PAD).ok_or(ReadErr::Oom)?;
            if buf.len() < need_cap {
                if buf.capacity() >= need_cap {
                    buf.resize(need_cap, 0);
                } else {
                    drop(buf);
                    buf = try_alloc_zeroed(need_cap).ok_or(ReadErr::Oom)?;
                }
            }

            let mut filled = 0usize;
            if let Some(pr) = probe {
                if base < pr.len() {
                    let take = (pr.len() - base).min(want_len);
                    buf[..take].copy_from_slice(&pr[base..base + take]);
                    filled = take;
                }
            }

            let mut valid = filled;
            let mut at_eof = false;
            if filled < want_len {
                match paced_read_exact_at(
                    file,
                    &mut buf[filled..want_len],
                    (base + filled) as u64,
                    pacer,
                ) {
                    Ok(()) => {
                        valid = want_len;
                    }
                    Err(e) if e.kind() == ErrorKind::UnexpectedEof => {
                        // File shrank before `want_end`: read whatever remains from `base + filled`.
                        valid = read_to_eof_at(file, &mut buf, filled, (base + filled) as u64)?;
                        buf[valid..valid + PAD].fill(0);
                        at_eof = true;
                    }
                    Err(e) => return Err(ReadErr::Io(e)),
                }
            }

            if !at_eof && base + valid >= file_size {
                // Probe whether the file grew past its initial metadata length.
                let mut extra = [0u8; 1];
                loop {
                    match file.read_at(&mut extra, (base + valid) as u64) {
                        Ok(0) => {
                            buf[valid..valid + PAD].fill(0);
                            at_eof = true;
                            break;
                        }
                        Ok(1) => {
                            let need = valid.checked_add(1 + PAD).ok_or(ReadErr::Oom)?;
                            if buf.len() < need {
                                buf.try_reserve(need - buf.len())
                                    .map_err(|_| ReadErr::Oom)?;
                                buf.resize(need, 0);
                            }
                            buf[valid] = extra[0];
                            valid += 1;
                            valid = read_to_eof_at(file, &mut buf, valid, (base + valid) as u64)?;
                            buf[valid..valid + PAD].fill(0);
                            at_eof = true;
                            break;
                        }
                        Ok(_) => unreachable!(),
                        Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                        Err(e) => return Err(ReadErr::Io(e)),
                    }
                }
            }

            Ok(Self {
                base,
                valid,
                at_eof,
                buf,
            })
        }

        /// Extend this slab forward by at least `more` bytes (or to `target_end`), appending only
        /// unread bytes from `file`. Never re-reads bytes already in `self.buf[..self.valid]`.
        fn extend_to(
            &mut self,
            file: &File,
            file_size: usize,
            target_end: usize,
            pacer: &Mutex<ReadPacer>,
        ) -> Result<(), ReadErr> {
            if self.at_eof {
                return Ok(());
            }
            let cur_end = self.base + self.valid;
            let target_end = target_end.min(file_size);
            if target_end > cur_end {
                let add = target_end - cur_end;
                let new_valid = self.valid.checked_add(add).ok_or(ReadErr::Oom)?;
                let need = new_valid.checked_add(PAD).ok_or(ReadErr::Oom)?;
                if self.buf.len() < need {
                    self.buf
                        .try_reserve(need - self.buf.len())
                        .map_err(|_| ReadErr::Oom)?;
                    self.buf.resize(need, 0);
                }
                match paced_read_exact_at(
                    file,
                    &mut self.buf[self.valid..new_valid],
                    cur_end as u64,
                    pacer,
                ) {
                    Ok(()) => {
                        self.valid = new_valid;
                    }
                    Err(e) if e.kind() == ErrorKind::UnexpectedEof => {
                        self.valid =
                            read_to_eof_at(file, &mut self.buf, self.valid, cur_end as u64)?;
                        self.buf[self.valid..self.valid + PAD].fill(0);
                        self.at_eof = true;
                        return Ok(());
                    }
                    Err(e) => return Err(ReadErr::Io(e)),
                }
            }

            if self.base + self.valid >= file_size {
                let mut extra = [0u8; 1];
                loop {
                    match file.read_at(&mut extra, (self.base + self.valid) as u64) {
                        Ok(0) => {
                            let need = self.valid.checked_add(PAD).ok_or(ReadErr::Oom)?;
                            if self.buf.len() < need {
                                self.buf
                                    .try_reserve(need - self.buf.len())
                                    .map_err(|_| ReadErr::Oom)?;
                                self.buf.resize(need, 0);
                            }
                            self.buf[self.valid..self.valid + PAD].fill(0);
                            self.at_eof = true;
                            break;
                        }
                        Ok(1) => {
                            let need = self.valid.checked_add(1 + PAD).ok_or(ReadErr::Oom)?;
                            if self.buf.len() < need {
                                self.buf
                                    .try_reserve(need - self.buf.len())
                                    .map_err(|_| ReadErr::Oom)?;
                                self.buf.resize(need, 0);
                            }
                            self.buf[self.valid] = extra[0];
                            self.valid += 1;
                            self.valid = read_to_eof_at(
                                file,
                                &mut self.buf,
                                self.valid,
                                (self.base + self.valid) as u64,
                            )?;
                            self.buf[self.valid..self.valid + PAD].fill(0);
                            self.at_eof = true;
                            break;
                        }
                        Ok(_) => unreachable!(),
                        Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                        Err(e) => return Err(ReadErr::Io(e)),
                    }
                }
            }
            Ok(())
        }
    }

    #[inline]
    fn return_slab(pool: &mut Vec<Vec<u8>>, buf: Vec<u8>, cap: usize, max_slab_bytes: usize) {
        if pool.len() < cap && buf.capacity() <= max_slab_bytes {
            pool.push(buf);
        }
    }

    struct FileCommittedChunk {
        tok: TokenStream,
        phi: Box<[u16; WINDOW]>,
        slab: Slab,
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
        /// `None` while the worker is still in `Start`; `Some(Ok(None))` if interval `k` had no
        /// block start.
        done: Option<Result<Option<FileCommittedChunk>, Err>>,
    }

    struct State<'a> {
        next: usize,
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
        slabs: Vec<Vec<u8>>,
        toks_in_flight: usize,
        outs_in_flight: usize,
        ended: bool,
        fatal: Option<Err>,
        kept: usize,
        recoveries: usize,
        max_tok_used: usize,
        max_out_used: usize,
    }

    enum Work {
        GoOn(FileCommittedChunk, u64),
        Replay(Replay, Vec<u8>),
        Start(usize, TokenStream, Option<Box<[u16; WINDOW]>>, Vec<u8>),
        Done,
    }

    enum CallerTask {
        Write(Ready),
        HeadReplay(Replay),
        Done,
    }

    impl State<'_> {
        fn recycle_chunk(
            &mut self,
            chunk: FileCommittedChunk,
            tok_cap: usize,
            chunk_bytes: usize,
            max_slab: usize,
        ) {
            self.phis.push(chunk.phi);
            return_tok(&mut self.toks, chunk.tok, tok_cap, chunk_bytes);
            return_slab(&mut self.slabs, chunk.slab.buf, tok_cap, max_slab);
            self.toks_in_flight -= 1;
        }

        fn commit(
            &mut self,
            mut chunk: FileCommittedChunk,
            tok_cap: usize,
            chunk_bytes: usize,
            max_slab: usize,
        ) {
            // Slab is no longer needed once Pass 1 commits: recycle immediately for L3-warm reuse!
            return_slab(&mut self.slabs, chunk.slab.buf, tok_cap, max_slab);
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

        /// Commit completed chunks in order, discarding false-positive intervals and issuing
        /// `GoOn` when a chunk ends before the next valid chunk's start.
        #[allow(clippy::too_many_arguments)]
        fn drain(
            &mut self,
            starts: &[AtomicU64],
            waiting_for_start: &AtomicBool,
            body: usize,
            body_end: usize,
            chunk_bytes: usize,
            n: usize,
            tok_cap: usize,
            max_slab: usize,
        ) -> Option<(FileCommittedChunk, u64)> {
            let hi_bits =
                |k: usize| -> u64 { (body + (k + 1) * chunk_bytes).min(body_end) as u64 * 8 };
            while !self.continuing && self.commits.front().is_some_and(|c| c.done.is_some()) {
                let front = self.commits.pop_front()?;
                let chunk = match front.done? {
                    Ok(Some(chunk)) => chunk,
                    Ok(None) => {
                        // Interval had no start; shouldn't normally be front unless skipped into.
                        continue;
                    }
                    Err(e) => {
                        self.fatal.get_or_insert(e);
                        return None;
                    }
                };
                let end = chunk.tok.end_bitpos;
                if chunk.tok.finished {
                    // The member ends here.
                    self.dispatched = true;
                    while let Some(later) = self.commits.pop_front() {
                        if let Some(Ok(Some(disc))) = later.done {
                            self.recycle_chunk(disc, tok_cap, chunk_bytes, max_slab);
                        }
                    }
                    self.carry.at = end;
                    self.carry.finished = true;
                    self.commit(chunk, tok_cap, chunk_bytes, max_slab);
                    self.ended = true;
                    return None;
                }

                // Discard any queued intervals whose start is guaranteed strictly before `end` or
                // that had no block start.
                let mut wait_for_next = false;
                let mut next_target: Option<u64> = None;
                // (nothing is written before the first chunk is committed)
                let unsplit =
                    |to: u64| front.k == 0 && to.saturating_sub(end) >= (UNSPLIT as u64) * 8;
                loop {
                    if let Some(next_c) = self.commits.front() {
                        let k2 = next_c.k;
                        // If `end` already passed the entire interval `k2`, `k2` is obsolete even
                        // before its worker finishes `find_block`.
                        if end >= hi_bits(k2) {
                            let disc_p = self.commits.pop_front().unwrap();
                            if let Some(Ok(Some(disc))) = disc_p.done {
                                self.recycle_chunk(disc, tok_cap, chunk_bytes, max_slab);
                            }
                            self.recoveries += 1;
                            continue;
                        }
                        let s2 = starts[k2].load(Ordering::Acquire);
                        if s2 == UNKNOWN {
                            // `k2`'s worker is still reading/searching its interval: wait without
                            // stalling other workers from taking work.
                            wait_for_next = true;
                            break;
                        }
                        if s2 == NO_START && unsplit(hi_bits(k2)) {
                            self.fatal.get_or_insert(NOTHING_TO_SPLIT);
                            return None;
                        }
                        if s2 == NO_START || s2 < end {
                            let disc_p = self.commits.pop_front().unwrap();
                            if let Some(Ok(Some(disc))) = disc_p.done {
                                self.recycle_chunk(disc, tok_cap, chunk_bytes, max_slab);
                            }
                            if s2 != NO_START {
                                self.recoveries += 1;
                            }
                            continue;
                        }
                        next_target = Some(s2);
                        break;
                    }
                    // `commits` is empty; check undispatched intervals `self.next..n`.
                    while self.next < n && end >= hi_bits(self.next) {
                        self.next += 1;
                        self.recoveries += 1;
                    }
                    if self.next < n {
                        let s2 = starts[self.next].load(Ordering::Acquire);
                        if s2 == NO_START || (s2 != UNKNOWN && s2 < end) {
                            if s2 != NO_START {
                                self.recoveries += 1;
                            }
                            self.next += 1;
                            continue;
                        }
                        if s2 != UNKNOWN {
                            // Already discovered by `chunk` itself!
                            next_target = Some(s2);
                            break;
                        }
                        // Wait for a worker to dispatch `self.next`.
                        wait_for_next = true;
                        break;
                    }
                    // No more intervals left: `chunk` must decode to the member's end!
                    if front.k == 0 {
                        self.fatal.get_or_insert(NOTHING_TO_SPLIT);
                        return None;
                    }
                    next_target = Some(u64::MAX);
                    break;
                }

                if wait_for_next {
                    waiting_for_start.store(true, Ordering::Release);
                    self.commits.push_front(Pending {
                        k: front.k,
                        done: Some(Ok(Some(chunk))),
                    });
                    return None;
                }
                waiting_for_start.store(false, Ordering::Relaxed);

                let target = next_target.unwrap();
                if target != u64::MAX && end == target {
                    self.commit(chunk, tok_cap, chunk_bytes, max_slab);
                    if self.fatal.is_some() {
                        return None;
                    }
                    continue;
                }
                // Need to continue decoding `chunk` up to `target` (which may be `u64::MAX` for EOF).
                self.commits.push_front(Pending {
                    k: front.k,
                    done: None,
                });
                self.continuing = true;
                return Some((chunk, target));
            }
            None
        }

        fn finished(&self) -> bool {
            self.ended
                && self.replays.is_empty()
                && self.written == self.seq
                && self.toks_in_flight == 0
                && self.outs_in_flight == 0
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn pipeline_member(
        file: &File,
        file_size: usize,
        body: usize,
        probe: Option<&[u8]>,
        threads: usize,
        room: &Room,
        chunk: usize,
        cap: usize,
        sink: &mut impl Write,
        scratch: &mut Scratch,
        carry: &mut Carry,
        stats: &mut Stats,
        io_err: &Mutex<Option<io::Error>>,
    ) -> Result<(), Err> {
        let body_end = file_size - 8;
        let n = body_end.saturating_sub(body).div_ceil(chunk).max(1);
        // (only a hint: a stale one costs time)
        let overlap = AtomicUsize::new(OVERLAP);
        let max_slab_keep = (chunk.saturating_add(OVERLAP))
            .saturating_mul(2)
            .max(2 * MIB + PAD);

        let tok_cap = (threads + (threads * 2 / 5).clamp(1, 4))
            .min(cap.saturating_add(2))
            .max(2);
        let out_cap = threads
            .div_ceil(2)
            .clamp(1, 6)
            .min(cap)
            .min(n.saturating_sub(1).max(1))
            .max(1);
        let ring_cap = out_cap + 1;

        let mut starts: Vec<AtomicU64> = Vec::new();
        starts.try_reserve_exact(n).map_err(|_| OOM)?;
        starts.push(AtomicU64::new(body as u64 * 8));
        for _ in 1..n {
            starts.push(AtomicU64::new(UNKNOWN));
        }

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
        let mut slabs = std::mem::take(&mut scratch.slabs);
        p1s.truncate(threads);
        phis.truncate(tok_cap);
        toks.truncate(tok_cap);
        outs.truncate(out_cap);
        windows.truncate(tok_cap + 2);
        slabs.truncate(tok_cap);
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
        slabs
            .try_reserve((tok_cap + 1).saturating_sub(slabs.len()))
            .map_err(|_| OOM)?;

        let shared = Mutex::new(State {
            next: 0,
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
            slabs,
            toks_in_flight: 0,
            outs_in_flight: 0,
            ended: false,
            fatal: None,
            kept: 0,
            recoveries: 0,
            max_tok_used: 0,
            max_out_used: 0,
        });
        let cv = Condvar::new();
        let waiting_for_start = AtomicBool::new(false);
        let pacer = Mutex::new(ReadPacer::new());
        let lut = global_lut16_nib();

        let record_read_err = |e: ReadErr| -> Err {
            match e {
                ReadErr::Oom => OOM,
                ReadErr::Io(err) => {
                    let mut g = io_err.lock().unwrap_or_else(PoisonError::into_inner);
                    if g.is_none() {
                        *g = Some(err);
                    }
                    IO_FAILED
                }
            }
        };

        let take = |local_p1: &mut Option<Pass1Scratch>| {
            let mut st = shared.lock().unwrap();
            loop {
                let seq_before = st.seq;
                let further = if st.fatal.is_none() {
                    st.drain(
                        &starts,
                        &waiting_for_start,
                        body,
                        body_end,
                        chunk,
                        n,
                        tok_cap,
                        max_slab_keep,
                    )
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
                    cv.notify_all();
                    return Work::Done;
                }
                if let Some((chunk_state, stop)) = further {
                    if local_p1.is_none() {
                        *local_p1 = st.p1s.pop();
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
                    let tok = st.toks.pop().unwrap_or_default();
                    let phi = st.phis.pop();
                    let slab_buf = st.slabs.pop().unwrap_or_default();
                    if local_p1.is_none() {
                        *local_p1 = st.p1s.pop();
                    }
                    st.toks_in_flight += 1;
                    st.commits.push_back(Pending { k, done: None });
                    return Work::Start(k, tok, phi, slab_buf);
                }
                if st.finished() {
                    if let Some(p1) = local_p1.take() {
                        st.p1s.push(p1);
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
            let mut hdec = HeaderDecoder;
            loop {
                match take(&mut local_p1) {
                    Work::Done => {
                        alarm.disarm();
                        break;
                    }
                    Work::GoOn(mut c, stop_global) => {
                        let p1_res = if let Some(p1) = local_p1.as_mut() {
                            Ok(p1)
                        } else {
                            Pass1Scratch::try_new().map(|p1| local_p1.insert(p1))
                        };
                        let before = c.tok.end_bitpos;
                        let r = match p1_res {
                            Err(e) => Err(e),
                            Ok(p1) => {
                                let target_end = if stop_global == u64::MAX {
                                    file_size
                                } else {
                                    ((stop_global / 8) as usize)
                                        .saturating_add(overlap.load(Ordering::Relaxed))
                                        .min(file_size)
                                };
                                let mut ext_step = chunk.max(256 * KIB);
                                let mut res = c
                                    .slab
                                    .extend_to(file, file_size, target_end, &pacer)
                                    .map_err(record_read_err);
                                if res.is_ok() {
                                    res = loop {
                                        let saved_end = c.tok.end_bitpos;
                                        let saved_out = c.tok.out_len;
                                        let saved_lits = c.tok.lits.len();
                                        let saved_cmds = c.tok.cmds.len();
                                        let saved_lit_run = c.tok.pending_lit_run;
                                        let saved_blocks = c.tok.blocks;
                                        let saved_fin = c.tok.finished;
                                        let base_bits = c.slab.base as u64 * 8;
                                        let local_stop = if stop_global == u64::MAX {
                                            u64::MAX
                                        } else {
                                            stop_global.saturating_sub(base_bits)
                                        };
                                        c.tok.end_bitpos = saved_end - base_bits;
                                        match p1.go_on(
                                            c.slab.as_slice(),
                                            local_stop,
                                            &mut c.tok,
                                            &mut c.phi,
                                        ) {
                                            Ok(()) => {
                                                c.tok.end_bitpos += base_bits;
                                                break Ok(());
                                            }
                                            Err("input overrun") if !c.slab.at_eof => {
                                                c.tok.end_bitpos = saved_end;
                                                c.tok.out_len = saved_out;
                                                c.tok.lits.truncate(saved_lits);
                                                c.tok.cmds.truncate(saved_cmds);
                                                c.tok.pending_lit_run = saved_lit_run;
                                                c.tok.blocks = saved_blocks;
                                                c.tok.finished = saved_fin;
                                                let next_end = (c.slab.base + c.slab.valid)
                                                    .saturating_add(ext_step);
                                                // (it starts again, so it must double)
                                                ext_step = ext_step.saturating_mul(2);
                                                if let Err(re) = c
                                                    .slab
                                                    .extend_to(file, file_size, next_end, &pacer)
                                                {
                                                    break Err(record_read_err(re));
                                                }
                                            }
                                            Err(e) => {
                                                c.tok.end_bitpos = saved_end;
                                                break Err(e);
                                            }
                                        }
                                    };
                                }
                                res
                            }
                        };
                        let mut st = shared.lock().unwrap();
                        st.continuing = false;
                        match r {
                            Ok(()) if !c.tok.finished && c.tok.end_bitpos <= before => {
                                st.recycle_chunk(c, tok_cap, chunk, max_slab_keep);
                                st.fatal.get_or_insert("chunk chaining made no progress");
                            }
                            Ok(()) => {
                                st.commits
                                    .front_mut()
                                    .expect("the chunk being continued")
                                    .done = Some(Ok(Some(c)));
                            }
                            Err(e) => {
                                st.recycle_chunk(c, tok_cap, chunk, max_slab_keep);
                                st.fatal.get_or_insert(e);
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
                    Work::Start(k, mut tok, phi_opt, slab_buf) => {
                        let lo = body + k * chunk;
                        let hi = (body + (k + 1) * chunk).min(body_end);
                        let want_end = if k + 1 == n {
                            file_size
                        } else {
                            hi.saturating_add(overlap.load(Ordering::Relaxed))
                                .min(file_size)
                        };
                        let slab_res = Slab::load(
                            slab_buf,
                            file,
                            file_size,
                            lo,
                            want_end,
                            if k == 0 { probe } else { None },
                            &pacer,
                        )
                        .map_err(record_read_err);

                        type StartErr = (
                            Err,
                            TokenStream,
                            Option<Box<[u16; WINDOW]>>,
                            Option<Vec<u8>>,
                        );
                        let res: Result<Option<FileCommittedChunk>, StartErr> = match slab_res {
                            Err(e) => Err((e, tok, phi_opt, None)),
                            Ok(mut slab) => {
                                // Step 1: determine `start_k` (global bitpos).
                                let start_k = if k == 0 {
                                    body as u64 * 8
                                } else {
                                    let existing = starts[k].load(Ordering::Acquire);
                                    if existing != UNKNOWN {
                                        existing
                                    } else {
                                        let search_bytes = (hi - lo).min(slab.valid);
                                        let local_body_end = if slab.at_eof {
                                            slab.valid.saturating_sub(8)
                                        } else {
                                            slab.valid
                                        };
                                        let found = find_block(
                                            lut,
                                            &mut hdec,
                                            slab.as_slice(),
                                            0,
                                            search_bytes as u64 * 8,
                                            local_body_end,
                                            STORED_AFTER,
                                        )
                                        .map_or(NO_START, |at| lo as u64 * 8 + at);
                                        let chosen = match starts[k].compare_exchange(
                                            UNKNOWN,
                                            found,
                                            Ordering::AcqRel,
                                            Ordering::Acquire,
                                        ) {
                                            Ok(_) => found,
                                            Err(prev) => prev,
                                        };
                                        if waiting_for_start.load(Ordering::Acquire) {
                                            let _g = shared.lock().unwrap();
                                            cv.notify_all();
                                        }
                                        chosen
                                    }
                                };

                                if start_k == NO_START {
                                    // Recycle immediately; notify waiters so `k-1` doesn't stall.
                                    let mut st = shared.lock().unwrap();
                                    let pending = st
                                        .commits
                                        .iter_mut()
                                        .find(|c| c.k == k && c.done.is_none());
                                    if let Some(c) = pending {
                                        c.done = Some(Ok(None));
                                    }
                                    if let Some(phi) = phi_opt {
                                        st.phis.push(phi);
                                    }
                                    return_tok(&mut st.toks, tok, tok_cap, chunk);
                                    return_slab(&mut st.slabs, slab.buf, tok_cap, max_slab_keep);
                                    st.toks_in_flight -= 1;
                                    cv.notify_all();
                                    continue;
                                }

                                // Step 2: determine `stop_k` (global bitpos) without waiting on
                                // `k + 1`: search the overlap tail of `slab` if `starts[k + 1]` is
                                // not yet known, publishing it so `k + 1` skips `find_block`.
                                let stop_k = if k + 1 == n {
                                    u64::MAX
                                } else {
                                    let s_next = starts[k + 1].load(Ordering::Acquire);
                                    if s_next != UNKNOWN && s_next != NO_START {
                                        s_next
                                    } else if s_next == UNKNOWN {
                                        let tail_from = hi.saturating_sub(lo);
                                        let next_hi = (body + (k + 2) * chunk).min(body_end);
                                        let max_tail = next_hi.saturating_sub(hi);
                                        let avail_tail = if slab.at_eof {
                                            slab.valid.saturating_sub(tail_from + 8)
                                        } else {
                                            slab.valid.saturating_sub(tail_from + SEARCH_MARGIN)
                                        };
                                        let search_tail = avail_tail
                                            .min(max_tail)
                                            .min(STORED_AFTER.unwrap_or(usize::MAX));
                                        if search_tail > 0 {
                                            if let Some(local_at) = lut_find_block_nibble(
                                                lut,
                                                &mut hdec,
                                                slab.as_slice(),
                                                tail_from as u64 * 8,
                                                (tail_from + search_tail) as u64 * 8,
                                            ) {
                                                let global_at = lo as u64 * 8 + local_at;
                                                match starts[k + 1].compare_exchange(
                                                    UNKNOWN,
                                                    global_at,
                                                    Ordering::AcqRel,
                                                    Ordering::Acquire,
                                                ) {
                                                    Ok(_) => global_at,
                                                    Err(prev) if prev != NO_START => prev,
                                                    Err(_) => hi as u64 * 8,
                                                }
                                            } else {
                                                hi as u64 * 8
                                            }
                                        } else {
                                            hi as u64 * 8
                                        }
                                    } else {
                                        hi as u64 * 8
                                    }
                                };

                                // Step 3: Pass-1 token decode, extending `slab` safely on
                                // `"input overrun"` before EOF.
                                let phi_res = match phi_opt {
                                    Some(p) => Ok(p),
                                    None => try_alloc_zeroed_box_u16::<WINDOW>(),
                                };
                                let p1_res = if let Some(p1) = local_p1.as_mut() {
                                    Ok(p1)
                                } else {
                                    Pass1Scratch::try_new().map(|p1| local_p1.insert(p1))
                                };
                                match (phi_res, p1_res) {
                                    (Ok(mut phi), Ok(p1)) => {
                                        let base_bits = slab.base as u64 * 8;
                                        let local_from = start_k - base_bits;
                                        let local_stop = if stop_k == u64::MAX {
                                            u64::MAX
                                        } else {
                                            stop_k.saturating_sub(base_bits)
                                        };
                                        let mut ext_step = chunk.max(256 * KIB);
                                        let mut outran = false;
                                        let run_res = loop {
                                            match p1.start(
                                                slab.as_slice(),
                                                local_from,
                                                local_stop,
                                                &mut tok,
                                                &mut phi,
                                            ) {
                                                Ok(()) => {
                                                    tok.end_bitpos += base_bits;
                                                    break Ok(());
                                                }
                                                Err("input overrun") if !slab.at_eof => {
                                                    if k == 0
                                                        && tok.blocks == 1
                                                        && slab.valid >= MIB
                                                    {
                                                        break Err(NOTHING_TO_SPLIT);
                                                    }
                                                    outran = true;
                                                    let next_end = (slab.base + slab.valid)
                                                        .saturating_add(ext_step);
                                                    ext_step = ext_step.saturating_mul(2);
                                                    if let Err(re) = slab.extend_to(
                                                        file, file_size, next_end, &pacer,
                                                    ) {
                                                        break Err(record_read_err(re));
                                                    }
                                                }
                                                Err(e) => break Err(e),
                                            }
                                        };
                                        match run_res {
                                            Ok(()) => {
                                                if outran {
                                                    let end = (tok.end_bitpos / 8) as usize;
                                                    let past = end.saturating_sub(hi);
                                                    overlap.fetch_max(
                                                        (past + SEARCH_MARGIN).min(MAX_OVERLAP),
                                                        Ordering::Relaxed,
                                                    );
                                                }
                                                Ok(Some(FileCommittedChunk { tok, phi, slab }))
                                            }
                                            Err(e) => Err((e, tok, Some(phi), Some(slab.buf))),
                                        }
                                    }
                                    (Err(e), _) => Err((e, tok, None, Some(slab.buf))),
                                    (Ok(phi), Err(e)) => Err((e, tok, Some(phi), Some(slab.buf))),
                                }
                            }
                        };

                        let mut st = shared.lock().unwrap();
                        let pending = st.commits.iter_mut().find(|c| c.k == k && c.done.is_none());
                        match (pending, res) {
                            (Some(c), Ok(done_opt)) => c.done = Some(Ok(done_opt)),
                            (Some(c), Err((e, tok, phi, slab_b))) => {
                                let fatal_now = e == OOM || e == IO_FAILED || e == NOTHING_TO_SPLIT;
                                if !fatal_now {
                                    c.done = Some(Err(e));
                                }
                                if let Some(phi) = phi {
                                    st.phis.push(phi);
                                }
                                return_tok(&mut st.toks, tok, tok_cap, chunk);
                                if let Some(sb) = slab_b {
                                    return_slab(&mut st.slabs, sb, tok_cap, max_slab_keep);
                                }
                                st.toks_in_flight -= 1;
                                if fatal_now {
                                    st.fatal.get_or_insert(e);
                                }
                            }
                            (None, Ok(Some(done_chunk))) => {
                                st.recycle_chunk(done_chunk, tok_cap, chunk, max_slab_keep);
                            }
                            (None, Ok(None)) => {}
                            (None, Err((e, tok, phi, slab_b))) => {
                                if let Some(phi) = phi {
                                    st.phis.push(phi);
                                }
                                return_tok(&mut st.toks, tok, tok_cap, chunk);
                                if let Some(sb) = slab_b {
                                    return_slab(&mut st.slabs, sb, tok_cap, max_slab_keep);
                                }
                                st.toks_in_flight -= 1;
                                if e == OOM || e == IO_FAILED {
                                    st.fatal.get_or_insert(e);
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
                        .spawn_scoped(sc, || {
                            room.arrived();
                            worker();
                        })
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
                            st.fatal.get_or_insert(SINK_FAILED);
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
        st.slabs.retain(|s| s.capacity() <= max_slab_keep);
        st.slabs.truncate(used_tok);
        scratch.p1s = st.p1s;
        scratch.phis = st.phis;
        scratch.toks = st.toks;
        scratch.outs = st.outs;
        scratch.windows = st.windows;
        scratch.slabs = st.slabs;
        scratch.head_buf = head_buf;
        if let Some(e) = st.fatal {
            return Err(e);
        }
        stats.chunks_kept += st.kept;
        stats.fp_recoveries += st.recoveries;
        Ok(())
    }

    /// Outcome of attempting the bounded-slab streaming file path.
    pub enum FileStreamOutcome {
        /// Handled completely: decoded `u64` bytes, file left at EOF.
        Done(u64),
        /// Not eligible (or pre-write fallback triggered); zero bytes were written to `sink`, and
        /// `file` is still at its original stream position.
        Fallback,
        /// Already wrote bytes for one or more complete members, and remaining bytes should be
        /// decoded by the standard in-memory path (e.g. a small trailing member or bytes appended
        /// after initial EOF). `file` has been seeked to the tail start.
        TailFrom(u64),
    }

    /// Try to stream-decode a regular Unix file directly from `file` without loading the whole
    /// compressed file into memory.
    #[allow(clippy::too_many_arguments)]
    pub fn try_decode_file_stream(
        file: &mut File,
        size_u64: u64,
        threads: usize,
        chunk_opt: Option<usize>,
        sink: &mut impl Write,
        scratch: &mut Scratch,
        io_err: &mut Option<io::Error>,
    ) -> Result<FileStreamOutcome, Err> {
        // Leave 1T (`direct.rs`) and 2T (`lead.rs`) completely untouched.
        if threads < 3 {
            return Ok(FileStreamOutcome::Fallback);
        }
        let Ok(size) = usize::try_from(size_u64) else {
            return Ok(FileStreamOutcome::Fallback);
        };
        // (the longest, which only a 32-bit system has, keep two chunks past the end in a `usize`)
        if !(LONG_FILE..=usize::MAX / 4).contains(&size) {
            return Ok(FileStreamOutcome::Fallback);
        }
        if !file.stream_position().is_ok_and(|at| at == 0) {
            return Ok(FileStreamOutcome::Fallback);
        }

        // Fast stack probe of the first 32 KiB: rejects invalid headers and dense multi-member
        // files (like 64 KiB BGZF members, ~15–30 KiB compressed each) with zero heap allocation.
        let mut head = [0u8; 32 * KIB];
        let head_len = head.len().min(size);
        if file.read_exact_at(&mut head[..head_len], 0).is_err() {
            return Ok(FileStreamOutcome::Fallback);
        }
        let Ok(first_body) = parse_header(&head[..head_len], 0) else {
            // Header may exceed 32 KiB (rare FEXTRA/FNAME) or be invalid; fall back cleanly.
            return Ok(FileStreamOutcome::Fallback);
        };
        if first_body + 8 > size || header_close(&head[first_body..head_len]) {
            return Ok(FileStreamOutcome::Fallback);
        }

        let probe_len = PROBE_LEN.min(size);
        let Some(mut probe) = try_alloc_zeroed(probe_len) else {
            return Ok(FileStreamOutcome::Fallback);
        };
        probe[..head_len].copy_from_slice(&head[..head_len]);
        if probe_len > head_len
            && file
                .read_exact_at(&mut probe[head_len..probe_len], head_len as u64)
                .is_err()
        {
            return Ok(FileStreamOutcome::Fallback);
        }
        if header_close(&probe[first_body..probe_len]) {
            return Ok(FileStreamOutcome::Fallback);
        }

        let chunk = match chunk_opt {
            Some(c) => c.max(1),
            None if threads >= SMALL_CHUNKS_FROM && size >= SMALL_CHUNKS_MIN_SIZE => 256 * KIB,
            None => MIB,
        };
        let run_threads = workers(threads, size, chunk, || {
            std::thread::available_parallelism().map_or(0, |n| n.get())
        });
        let first_n = (size - 8 - first_body).div_ceil(chunk);
        if first_n < 2 || run_threads < 2 {
            return Ok(FileStreamOutcome::Fallback);
        }
        let mut total_out = 0u64;
        let mut pos = 0usize;
        let mut cur_body = first_body;
        let mut cur_n = first_n;
        let mut first_member = true;
        let io_cell: Mutex<Option<io::Error>> = Mutex::new(None);
        let mut stats = Stats::default();

        loop {
            let want = run_threads.min(cur_n);
            let room = room_for(want);
            if room.threads < 2 {
                drop(room);
                if first_member {
                    return Ok(FileStreamOutcome::Fallback);
                }
                if let Err(e) = file.seek(SeekFrom::Start(pos as u64)) {
                    *io_err = Some(e);
                    return Err(IO_FAILED);
                }
                return Ok(FileStreamOutcome::TailFrom(total_out));
            }
            let eff_threads = if room.threads == want {
                run_threads
            } else {
                room.threads
            };
            let mut carry = Carry::try_new(cur_body)?;
            let probe_ref = if first_member { Some(&probe[..]) } else { None };
            let res = pipeline_member(
                file,
                size,
                cur_body,
                probe_ref,
                eff_threads,
                &room,
                chunk,
                eff_threads + 2,
                sink,
                scratch,
                &mut carry,
                &mut stats,
                &io_cell,
            );
            drop(room);
            if let Err(e) = res {
                if e == NOTHING_TO_SPLIT {
                    scratch.slabs = Vec::new();
                    if first_member {
                        return Ok(FileStreamOutcome::Fallback);
                    }
                    if let Err(e) = file.seek(SeekFrom::Start(pos as u64)) {
                        *io_err = Some(e);
                        return Err(IO_FAILED);
                    }
                    return Ok(FileStreamOutcome::TailFrom(total_out));
                }
                if e == IO_FAILED {
                    *io_err = io_cell.into_inner().unwrap_or_else(PoisonError::into_inner);
                }
                return Err(e);
            }
            first_member = false;

            let start = pos;
            let end = (carry.at / 8) as usize;
            let mut trailer = [0u8; 8];
            match file.read_exact_at(&mut trailer, end as u64) {
                Ok(()) => {}
                Err(e) if e.kind() == ErrorKind::UnexpectedEof => {
                    return Err("truncated gzip trailer");
                }
                Err(e) => {
                    *io_err = Some(e);
                    return Err(IO_FAILED);
                }
            }
            verify_trailer(&trailer, 0, carry.crc.finalize(), carry.out_bytes as u32)?;
            total_out += carry.out_bytes;
            pos = end + 8;

            if pos >= size {
                // Check whether the file grew past `pos`.
                let mut extra = [0u8; 1];
                loop {
                    match file.read_at(&mut extra, pos as u64) {
                        Ok(0) => {
                            let _ = file.seek(SeekFrom::Start(pos as u64));
                            return Ok(FileStreamOutcome::Done(total_out));
                        }
                        Ok(1) => {
                            if let Err(e) = file.seek(SeekFrom::Start(pos as u64)) {
                                *io_err = Some(e);
                                return Err(IO_FAILED);
                            }
                            return Ok(FileStreamOutcome::TailFrom(total_out));
                        }
                        Ok(_) => unreachable!(),
                        Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                        Err(e) => {
                            *io_err = Some(e);
                            return Err(IO_FAILED);
                        }
                    }
                }
            }

            // More bytes follow `pos` (multi-member file or trailing garbage).
            // A pool is started for each member here, so after a short one the rest goes to the decoder
            // that plans for several.
            let rem = size - pos;
            if rem < LONG_FILE || pos - start < LONG_FILE {
                if let Err(e) = file.seek(SeekFrom::Start(pos as u64)) {
                    *io_err = Some(e);
                    return Err(IO_FAILED);
                }
                return Ok(FileStreamOutcome::TailFrom(total_out));
            }
            let next_probe_len = PROBE_LEN.min(rem);
            if probe.len() < next_probe_len {
                probe = try_alloc_zeroed(next_probe_len).ok_or(OOM)?;
            }
            if let Err(e) = file.read_exact_at(&mut probe[..next_probe_len], pos as u64) {
                if e.kind() == ErrorKind::UnexpectedEof {
                    if let Err(se) = file.seek(SeekFrom::Start(pos as u64)) {
                        *io_err = Some(se);
                        return Err(IO_FAILED);
                    }
                    return Ok(FileStreamOutcome::TailFrom(total_out));
                }
                *io_err = Some(e);
                return Err(IO_FAILED);
            }
            let rel_body = parse_header(&probe[..next_probe_len], 0)?;
            if rel_body + 8 > rem {
                return Err("truncated gzip trailer");
            }
            if header_close(&probe[rel_body..next_probe_len]) {
                if let Err(e) = file.seek(SeekFrom::Start(pos as u64)) {
                    *io_err = Some(e);
                    return Err(IO_FAILED);
                }
                return Ok(FileStreamOutcome::TailFrom(total_out));
            }
            cur_body = pos + rel_body;
            cur_n = (size - 8 - cur_body).div_ceil(chunk);
            if cur_n < 2 {
                if let Err(e) = file.seek(SeekFrom::Start(pos as u64)) {
                    *io_err = Some(e);
                    return Err(IO_FAILED);
                }
                return Ok(FileStreamOutcome::TailFrom(total_out));
            }
        }
    }
}

#[cfg(unix)]
pub use unix_impl::{try_decode_file_stream, FileStreamOutcome};

#[cfg(not(unix))]
pub enum FileStreamOutcome {
    Done(u64),
    Fallback,
    TailFrom(u64),
}

#[cfg(not(unix))]
#[allow(clippy::too_many_arguments)]
pub fn try_decode_file_stream(
    _: &mut std::fs::File,
    _: u64,
    _: usize,
    _: Option<usize>,
    _: &mut impl std::io::Write,
    _: &mut super::Scratch,
    _: &mut Option<std::io::Error>,
) -> Result<FileStreamOutcome, super::Err> {
    Ok(FileStreamOutcome::Fallback)
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs::File;
    use std::io::{Seek, SeekFrom};

    fn make_gz(raw: &[u8], level: u8) -> Vec<u8> {
        let mut gz = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3];
        gz.extend(miniz_oxide::deflate::compress_to_vec(raw, level));
        gz.extend(crc32fast::hash(raw).to_le_bytes());
        gz.extend((raw.len() as u32).to_le_bytes());
        gz
    }

    #[test]
    fn bounded_slab_matches_whole_file_across_stored_multi_member_and_offset() {
        // Build >4 MiB incompressible stored-block gzip so file_stream activates directly.
        let mut x = 0x1234_5678u32;
        let raw_stored: Vec<u8> = (0..(4 * 1024 * 1024 + 131_077))
            .map(|_| {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (x >> 24) as u8
            })
            .collect();
        let gz_stored = make_gz(&raw_stored, 0);
        assert!(gz_stored.len() >= 4 * 1024 * 1024);
        let gz_tiny = make_gz(b"trailing member!\n", 6);

        let dir = std::env::temp_dir().join(format!("upigz-fstr-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();

        // 1. Single >4 MiB stored-block member -> Done, file left at EOF.
        let p_stored = dir.join("stored.gz");
        std::fs::write(&p_stored, &gz_stored).unwrap();
        let mut dec = crate::Decoder::new().threads(4).chunk_size(256 << 10);
        let mut out = Vec::new();
        let mut file = File::open(&p_stored).unwrap();
        let mut shared = file.try_clone().unwrap();
        let n = dec.decode_from_file(file, &mut out).unwrap();
        assert_eq!(n, raw_stored.len() as u64);
        assert!(out == raw_stored);
        assert_eq!(shared.stream_position().unwrap(), gz_stored.len() as u64);

        // 2. Large member + tiny trailing member -> TailFrom seamlessly decodes both.
        let p_multi = dir.join("multi.gz");
        let mut both = gz_stored.clone();
        both.extend_from_slice(&gz_tiny);
        std::fs::write(&p_multi, &both).unwrap();
        out.clear();
        let n = dec.decode_file_to(&p_multi, &mut out).unwrap();
        assert_eq!(n, (raw_stored.len() + b"trailing member!\n".len()) as u64);
        assert!(out[..raw_stored.len()] == raw_stored[..]);
        assert_eq!(&out[raw_stored.len()..], b"trailing member!\n");

        // 3. File seeked past a prefix falls back cleanly without rewinding to 0.
        let p_off = dir.join("off.gz");
        let mut prefixed = b"JUNKJUNK".to_vec();
        prefixed.extend_from_slice(&gz_stored);
        std::fs::write(&p_off, &prefixed).unwrap();
        file = File::open(&p_off).unwrap();
        file.seek(SeekFrom::Start(8)).unwrap();
        out.clear();
        let n = dec.decode_from_file(file, &mut out).unwrap();
        assert_eq!(n, raw_stored.len() as u64);
        assert!(out == raw_stored);

        // 4. Truncated >4 MiB file returns Invalid error (never silent success).
        let p_trunc = dir.join("trunc.gz");
        std::fs::write(&p_trunc, &gz_stored[..gz_stored.len() - 17]).unwrap();
        out.clear();
        let err = dec.decode_file_to(&p_trunc, &mut out).unwrap_err();
        assert!(matches!(err, crate::Error::Invalid(_)), "{err:?}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Blocks longer than a slab, where a chunk has to be decoded again, and members of every length
    #[test]
    fn long_blocks_and_joined_members_match_the_whole_file() {
        // One fixed block of `n` literals, which take 8 bits each below 144
        struct Blocks(Vec<u8>, u32, u32, Vec<u8>);
        impl Blocks {
            fn put(&mut self, v: u32, n: u32) {
                self.1 |= v << self.2;
                self.2 += n;
                while self.2 >= 8 {
                    self.0.push(self.1 as u8);
                    self.1 >>= 8;
                    self.2 -= 8;
                }
            }
            fn fixed(&mut self, n: usize, last: bool) {
                self.put(u32::from(last) | 1 << 1, 3);
                for i in 0..n as u32 {
                    let b = (i.wrapping_mul(2_654_435_761) >> 24) as u8 % 144;
                    self.3.push(b);
                    self.put(u32::from((b + 0x30).reverse_bits()), 8);
                }
                self.put(0, 7);
            }
            fn member(mut self) -> (Vec<u8>, Vec<u8>) {
                self.put(0, 7);
                let mut gz = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3];
                gz.extend(self.0);
                gz.extend(crc32fast::hash(&self.3).to_le_bytes());
                gz.extend((self.3.len() as u32).to_le_bytes());
                (gz, self.3)
            }
        }
        let blocks = |lens: &[usize]| {
            let mut b = Blocks(Vec::new(), 0, 0, Vec::new());
            for (i, &n) in lens.iter().enumerate() {
                b.fixed(n, i + 1 == lens.len());
            }
            b.member()
        };
        const MIB: usize = 1 << 20;
        let whole = blocks(&[5 * MIB]);
        let after = blocks(&[1000, 300_000, 3 * MIB, 50_000, 600_000, 2 * MIB, 1000]);
        let short = blocks(&[200_000, 100_000]);
        let small = blocks(&[10]);
        let files: [&[&(Vec<u8>, Vec<u8>)]; 6] = [
            &[&whole],
            &[&after],
            &[&after, &whole, &after],
            &[&short; 40],
            &[&after, &short, &after, &small],
            &[&small, &after],
        ];
        let path = std::env::temp_dir().join(format!("upigz-long-{}", std::process::id()));
        for (i, file) in files.iter().enumerate() {
            let gz: Vec<u8> = file.iter().flat_map(|m| m.0.iter().copied()).collect();
            let raw: Vec<u8> = file.iter().flat_map(|m| m.1.iter().copied()).collect();
            std::fs::write(&path, &gz).unwrap();
            for threads in [3, 4, 12] {
                for chunk in [0, 64 << 10, 256 << 10] {
                    let mut dec = crate::Decoder::new().threads(threads).chunk_size(chunk);
                    let mut out = Vec::new();
                    let n = dec.decode_file_to(&path, &mut out).unwrap();
                    assert_eq!(n, raw.len() as u64, "file {i}, {threads} threads, {chunk}");
                    assert!(out == raw, "file {i}, {threads} threads, {chunk}");
                }
            }
        }
        std::fs::remove_file(&path).unwrap();
    }
}
