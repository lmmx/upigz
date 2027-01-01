//! Where to cut a member into chunks, with a bound on how far to look.
//!
//! A nibble table finds likely dynamic headers ([`super::lut`]), and then the whole header is checked. A
//! start is only a guess: a chunk counts only if the one before it ends exactly there.

use super::header::Decoder;
use super::lut::{
    find_stored_block, global_lut16_nib, lut_find_block_nibble, precode_complete, Lut16Nibble,
};

/// The largest stored block, with its header and the bits that align it
const STORED_BLOCK: usize = 65_535 + 5 + 8;
/// A stretch this short is never split. BGZF's members, and zlib's of one block, are shorter.
const UNSPLIT: usize = 128 << 10;
/// The longest header that the look for a second member reads, enough for a file's name. Without a
/// limit, a file of look-alikes that never end would be read to its end from each of them.
const HEADER: usize = 512;
/// How much longer each stretch of one member is than the last
const GROWTH: usize = 4;

/// How far ahead the finder may look, so that a file of many members isn't searched to its end for
/// each of them. A member is decoded in stretches. The first is as long as the last member suggests,
/// and each further one is `GROWTH` times longer, so the search never exceeds a multiple of what is
/// decoded. The file's first member is taken for its only one, unless another header is close by.
pub struct Horizon {
    unsplit: usize,
    /// None: to the end of the file
    span: Option<usize>,
    last_member: Option<usize>,
}

impl Horizon {
    pub fn new(chunk: usize) -> Self {
        Self {
            unsplit: chunk.max(UNSPLIT),
            span: None,
            last_member: None,
        }
    }

    /// Start on the member whose DEFLATE body is at `body` in `raw`.
    pub fn member(&mut self, raw: &[u8], body: usize) {
        self.span = match self.last_member {
            Some(n) => Some(self.unsplit.max(n.saturating_add(n / 4))),
            None if raw.len() - body > self.unsplit && header_close(&raw[body..]) => {
                Some(self.unsplit)
            }
            None => None,
        };
    }

    /// The end of the next stretch, which starts at byte `from`, and its chunk size.
    pub fn stretch(&self, from: usize, body_end: usize, chunk: usize) -> (usize, usize) {
        match self.span {
            None => (body_end, chunk),
            // (threads don't pay for themselves on a stretch of one or two chunks)
            Some(n) => (
                from.saturating_add(n).min(body_end),
                if n / 5 > self.unsplit / 2 { chunk } else { n },
            ),
        }
    }

    /// The member goes on past its last stretch.
    pub fn further(&mut self) {
        self.span = self.span.map(|n| n.saturating_mul(GROWTH));
    }

    /// The member is done, and was `n` bytes long.
    pub fn done(&mut self, n: usize) {
        self.last_member = Some(n);
    }
}

/// Does a gzip header seem to start in the first `UNSPLIT` bytes? A wrong yes or no costs time only.
fn header_close(b: &[u8]) -> bool {
    let b = &b[..b.len().min(UNSPLIT + 10)];
    b.windows(10).any(like_header)
}

/// Are these 10 bytes a gzip header as ordinary encoders write it?
fn like_header(h: &[u8]) -> bool {
    h[0] == 0x1f
        && h[1] == 0x8b
        && h[2] == 8
        && h[3] & 0xe0 == 0
        && matches!(h[8], 0 | 2 | 4)
        && (h[9] <= 13 || h[9] == 255)
}

/// Does a member seem to start at one of the bytes `from..to` of the file `raw`: a header, then a block
/// that could be its first? This decides only the chunk size. In compressed data a wrong yes comes
/// less than once in 500 GB, and a header that no ordinary encoder writes is a no.
fn another_member(raw: &[u8], from: usize, to: usize) -> bool {
    const STEP: usize = 64;
    let mut at = from;
    while at < to {
        // (the two bytes together turn up once in 64 KiB)
        let hit = match raw.get(at..at + STEP + 1) {
            Some(b) => {
                let (a, b): (&[u8; STEP], &[u8; STEP]) =
                    (b[..STEP].try_into().unwrap(), b[1..].try_into().unwrap());
                let mut hit = 0;
                for i in 0..STEP {
                    hit |= u8::from(a[i] == 0x1f) & u8::from(b[i] == 0x8b);
                }
                hit != 0
            }
            None => true,
        };
        if hit && (at..(at + STEP).min(to)).any(|p| member_at(raw, p)) {
            return true;
        }
        at += STEP;
    }
    false
}

fn member_at(raw: &[u8], at: usize) -> bool {
    if !raw.get(at..at + 10).is_some_and(like_header) {
        return false;
    }
    let near = &raw[at..raw.len().min(at + HEADER)];
    let Ok(header) = super::gzip::parse_header(near, 0) else {
        return false;
    };
    let body = at + header;
    // The shortest body is 2 bytes, and the trailer 8
    let Some(b) = raw.get(body..body + 10) else {
        return false;
    };
    match b[0] & 7 {
        // stored
        0 | 1 => b[1] == !b[3] && b[2] == !b[4],
        // fixed codes, which are a short member's only block, or its first if the encoder was flushed
        2 | 3 => true,
        // dynamic
        4 | 5 => b[0] >> 3 <= 29 && b[1] & 31 <= 29 && precode_complete(raw, body as u64 * 8),
        _ => false,
    }
}

/// The first likely block start in the bits `from..to`: a dynamic block, or if there is none a stored
/// one. With `stored_after`, a search of that many bytes without a dynamic block turns to the stored
/// ones close by before it goes on.
fn find_block(
    lut: &Lut16Nibble,
    dec: &mut Decoder,
    inp: &[u8],
    from: u64,
    to: u64,
    body_end: usize,
    stored_after: Option<usize>,
) -> Option<u64> {
    let mut dynamic = |from, to| lut_find_block_nibble(lut, dec, inp, from, to);
    let mid = stored_after.map_or(to, |n| from.saturating_add(n as u64 * 8).min(to));
    if let Some(at) = dynamic(from, mid) {
        return Some(at);
    }
    if mid == to {
        return find_stored_block(inp, from, to, body_end);
    }
    let near = (mid + STORED_BLOCK as u64 * 8).min(to);
    find_stored_block(inp, from, near, body_end)
        .or_else(|| dynamic(mid, to))
        .or_else(|| find_stored_block(inp, near, to, body_end))
}

/// A stretch's search intervals. A missing start is not a boundary.
pub struct Searches<'a> {
    inp: &'a [u8],
    start: u64,
    stop: u64,
    count: usize,
    end: usize,
    body_end: usize,
    chunk: usize,
    stored_after: Option<usize>,
}

impl<'a> Searches<'a> {
    pub fn new(
        inp: &'a [u8],
        start: u64,
        end: usize,
        body_end: usize,
        chunk: usize,
        stored_after: Option<usize>,
    ) -> Self {
        let base = (start / 8) as usize;
        let stop = if end >= body_end {
            u64::MAX
        } else {
            end as u64 * 8
        };
        let count = end.saturating_sub(base).div_ceil(chunk).max(1);
        Self {
            inp,
            start,
            stop,
            count,
            end,
            body_end,
            chunk,
            stored_after,
        }
    }

    fn find(&self, lut: &Lut16Nibble, dec: &mut Decoder, k: usize) -> Option<u64> {
        let base = (self.start / 8) as usize;
        let from = (base + k * self.chunk) as u64 * 8;
        let to = (base + (k + 1) * self.chunk).min(self.end) as u64 * 8;
        find_block(
            lut,
            dec,
            self.inp,
            from,
            to,
            self.body_end,
            self.stored_after,
        )
    }

    pub(super) fn interval_count(&self) -> usize {
        self.count
    }

    pub(super) fn start_bit(&self) -> u64 {
        self.start
    }

    pub(super) fn stop_bit(&self) -> u64 {
        self.stop
    }

    pub(super) fn find_interval(
        &self,
        lut: &Lut16Nibble,
        dec: &mut Decoder,
        k: usize,
    ) -> Option<u64> {
        self.find(lut, dec, k)
    }

    /// Does another member seem to start in the interval `k`?
    fn another_member(&self, k: usize) -> bool {
        let base = (self.start / 8) as usize + k * self.chunk;
        let raw = &self.inp[..self.body_end + 8];
        another_member(raw, base, (base + self.chunk).min(self.body_end))
    }

    /// Every start, before any of them is decoded. With `one_member`, `Ok(None)` if this isn't all
    /// of the file or another member seems to start in it. The search for one is shared out with
    /// the rest.
    pub fn find_chunks(
        &self,
        threads: usize,
        one_member: bool,
    ) -> Result<Option<Vec<u64>>, super::Err> {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        let (start, stop, n) = (self.start, self.stop, self.count);
        if one_member && stop != u64::MAX {
            return Ok(None);
        }
        if n <= 1 {
            let several = one_member && self.another_member(0);
            if several {
                return Ok(None);
            }
            let mut out = Vec::new();
            out.try_reserve_exact(2).map_err(|_| super::OOM)?;
            out.push(start);
            out.push(stop);
            return Ok(Some(out));
        }
        let lut = global_lut16_nib();
        let find = |dec: &mut Decoder, k: usize| self.find(lut, dec, k);
        // `u64::MAX` is never a valid chunk start bitpos (`stop` is `u64::MAX` or `end * 8`).
        let mut found: Vec<AtomicU64> = Vec::new();
        found.try_reserve_exact(n).map_err(|_| super::OOM)?;
        found.push(AtomicU64::new(start));
        for _ in 1..n {
            found.push(AtomicU64::new(u64::MAX));
        }
        if threads <= 1 {
            let mut dec = Decoder;
            for (k, slot) in found.iter().enumerate() {
                if one_member && self.another_member(k) {
                    return Ok(None);
                }
                if k > 0 {
                    if let Some(at) = find(&mut dec, k) {
                        slot.store(at, Ordering::Relaxed);
                    }
                }
            }
        } else {
            let next = AtomicUsize::new(usize::from(!one_member));
            let several = AtomicBool::new(false);
            super::on_threads(threads.min(n - 1), || {
                let mut dec = Decoder;
                loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    if k >= n || several.load(Ordering::Relaxed) {
                        break;
                    }
                    if one_member && self.another_member(k) {
                        several.store(true, Ordering::Relaxed);
                        break;
                    }
                    if k == 0 {
                        continue;
                    }
                    if let Some(at) = find(&mut dec, k) {
                        found[k].store(at, Ordering::Relaxed);
                    }
                }
            });
            if several.into_inner() {
                return Ok(None);
            }
        }
        let count = found
            .iter()
            .filter(|a| a.load(Ordering::Relaxed) != u64::MAX)
            .count();
        let mut out = Vec::new();
        out.try_reserve_exact(count + 1).map_err(|_| super::OOM)?;
        for a in found {
            let v = a.into_inner();
            if v != u64::MAX {
                out.push(v);
            }
        }
        out.push(stop);
        Ok(Some(out))
    }
}

/// Sentinel for an interval whose boundary search has not completed yet.
pub(super) const NOT_SEARCHED: u64 = u64::MAX;
/// Sentinel for an interval searched with no valid block boundary found.
pub(super) const NO_BLOCK: u64 = u64::MAX - 1;

#[cfg(target_has_atomic = "64")]
pub(super) use std::sync::atomic::AtomicU64;

/// The same, behind a lock, for the 32-bit processors that have no 64-bit atomics
#[cfg(not(target_has_atomic = "64"))]
pub(super) struct AtomicU64(std::sync::Mutex<u64>);

#[cfg(not(target_has_atomic = "64"))]
impl AtomicU64 {
    pub(super) fn new(v: u64) -> Self {
        Self(std::sync::Mutex::new(v))
    }

    pub(super) fn load(&self, _: std::sync::atomic::Ordering) -> u64 {
        *self.0.lock().unwrap()
    }

    pub(super) fn store(&self, v: u64, _: std::sync::atomic::Ordering) {
        *self.0.lock().unwrap() = v;
    }

    pub(super) fn into_inner(self) -> u64 {
        self.0.into_inner().unwrap()
    }
}
