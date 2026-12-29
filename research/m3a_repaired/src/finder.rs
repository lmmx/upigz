//! Where to cut a member into chunks: M3a's finder, with a bound on how far it looks.
//!
//! The streaming finder uses the qualified nibble table. Fresh output
//! screens the same potential dynamic headers in groups. Both use the
//! qualified full header check and stored finder. Starts are only guesses.

use upigz_integration_candidate::fast_bce::Decoder;
use upigz_integration_candidate::lut_finder::{
    find_stored_block, global_lut16_nib, lut_find_block_nibble, Lut16Nibble,
};

/// The largest stored block, with its header and the bits that align it
const STORED_BLOCK: usize = 65_535 + 5 + 8;
/// A stretch this short is never split. BGZF's members, and zlib's of one block, are shorter.
const UNSPLIT: usize = 128 << 10;
/// How much longer each stretch of one member is than the last
const GROWTH: usize = 4;

/// How far ahead the finder may look, so that a file of many members isn't searched to its end for
/// each of them. A member is decoded in stretches. The first is as long as the last member suggests,
/// and each further one is `GROWTH` times longer, so the search never exceeds a multiple of what is
/// decoded. The file's first member is taken for its only one, unless another header is close by.
pub struct Horizon {
    on: bool,
    unsplit: usize,
    /// None: to the end of the file
    span: Option<usize>,
    last_member: Option<usize>,
}

impl Horizon {
    pub fn new(on: bool, chunk: usize) -> Self {
        Self {
            on,
            unsplit: chunk.max(UNSPLIT),
            span: None,
            last_member: None,
        }
    }

    /// Start on the member whose DEFLATE body is at `body` in `raw`.
    pub fn member(&mut self, raw: &[u8], body: usize) {
        self.span = match self.last_member {
            _ if !self.on => None,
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
    b.windows(10).any(|h| {
        h[0] == 0x1f
            && h[1] == 0x8b
            && h[2] == 8
            && h[3] & 0xe0 == 0
            && matches!(h[8], 0 | 2 | 4)
            && (h[9] <= 13 || h[9] == 255)
    })
}

/// The first likely block start in the bits `from..to`: a dynamic block, or if there is none a stored
/// one. With `stored_after`, a search of that many bytes without a dynamic block turns to the stored
/// ones close by before it goes on. Both screens test the same candidates in the same order.
fn find_block(
    lut: Option<&Lut16Nibble>,
    dec: &mut Decoder,
    inp: &[u8],
    from: u64,
    to: u64,
    body_end: usize,
    stored_after: Option<usize>,
) -> Option<u64> {
    let mut dynamic = |from, to| match lut {
        Some(lut) => lut_find_block_nibble(lut, dec, inp, from, to),
        None => crate::screen::dynamic(dec, inp, from, to),
    };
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

/// The same search intervals for both APIs. A missing start is not a boundary.
pub(super) struct Searches<'a> {
    pub inp: &'a [u8],
    pub start: u64,
    pub stop: u64,
    pub count: usize,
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

    pub fn find(&self, lut: Option<&Lut16Nibble>, dec: &mut Decoder, k: usize) -> Option<u64> {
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

    /// Streaming and serial fresh still find all starts before decoding any.
    pub fn find_chunks<const FRESH: bool>(&self, threads: usize) -> Vec<u64> {
        let (start, stop, n) = (self.start, self.stop, self.count);
        if n <= 1 {
            return vec![start, stop];
        }
        let lut = (!FRESH).then(global_lut16_nib);
        let find = |dec: &mut Decoder, k: usize| self.find(lut, dec, k);
        let mut found: Vec<Option<u64>> = vec![None; n];
        found[0] = Some(start);
        if threads <= 1 {
            let mut dec = Decoder::default();
            for (k, f) in found.iter_mut().enumerate().skip(1) {
                *f = find(&mut dec, k);
            }
        } else {
            use std::sync::atomic::{AtomicUsize, Ordering};
            let slots: Vec<std::sync::Mutex<&mut Option<u64>>> =
                found.iter_mut().map(std::sync::Mutex::new).collect();
            let next = AtomicUsize::new(1);
            crate::on_threads(threads.min(n - 1), || {
                let mut dec = Decoder::default();
                loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    if k >= n {
                        break;
                    }
                    **slots[k].lock().unwrap() = find(&mut dec, k);
                }
            });
        }
        found.into_iter().flatten().chain([stop]).collect()
    }
}
