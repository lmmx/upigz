//! The decoder: a member is cut into chunks at likely block starts, each chunk is decoded to tokens
//! before the 32 KiB before it are known, the windows are handed on in order, and the tokens are
//! replayed to bytes and checksummed in parallel.
//!
//! This is M3a with its repairs, as measured on the i9 (docs/journal/2026-12-28-i9-m3a-repaired-result.md
//! in the repository), streaming only, with the research crates' switches and alternatives taken out.

mod direct;
mod finder;
mod fresh;
mod gzip;
mod header;
mod lut;
mod replay;
mod stream;
mod tables;
#[cfg(test)]
mod tests;
mod tokens;

pub use direct::{decode_direct_to, decode_direct_vec};
pub use fresh::decode_fresh;
pub use stream::{decode_stream, Scratch};

use replay::{resolve_phi_valid, TokenStream, WINDOW};

pub type Err = &'static str;

/// The one error that isn't about the input
pub const NO_THREAD: Err = "no thread could be started";
/// An internal or output memory allocation was refused by the system.
pub const OOM: Err = "out of memory";
/// Asked to decode one member, and another seems to follow it. Nothing has been written.
pub const SEVERAL_MEMBERS: Err = "several members";

/// How many bytes must follow the input, so that 8-byte refills stay in bounds
pub const PAD: usize = 16;

/// Look for stored blocks once a search for a dynamic one has gone this many bytes.
const STORED_AFTER: Option<usize> = Some(64 << 10);

/// Fallible zeroed fixed-size byte box (never aborts via `handle_alloc_error`).
pub(super) fn try_alloc_zeroed_box_u8<const N: usize>() -> Result<Box<[u8; N]>, Err> {
    bytemuck::allocation::try_zeroed_slice_box::<u8>(N)
        .ok()
        .and_then(|b| b.try_into().ok())
        .ok_or(OOM)
}

/// Fallible zeroed fixed-size `u16` box (never aborts via `handle_alloc_error`).
pub(super) fn try_alloc_zeroed_box_u16<const N: usize>() -> Result<Box<[u16; N]>, Err> {
    bytemuck::allocation::try_zeroed_slice_box::<u16>(N)
        .ok()
        .and_then(|b| b.try_into().ok())
        .ok_or(OOM)
}

/// Fallible fixed-size `u32` box initialized to `fill` (never aborts via `handle_alloc_error`).
pub(super) fn try_alloc_box_u32<const N: usize>(fill: u32) -> Result<Box<[u32; N]>, Err> {
    let mut b = bytemuck::allocation::try_zeroed_slice_box::<u32>(N).map_err(|_| OOM)?;
    if fill != 0 {
        b.fill(fill);
    }
    b.try_into().map_err(|_| OOM)
}

#[cfg(test)]
fn pad(bytes: &[u8]) -> Vec<u8> {
    [bytes, &[0; PAD]].concat()
}

/// What a decode did
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub members: usize,
    /// Stretches of members, each searched for chunks on its own: one for a file of one member
    pub stretches: usize,
    pub chunks_found: usize,
    pub chunks_kept: usize,
    pub fp_recoveries: usize,
    pub out_bytes: u64,
}

/// What one stretch of a member hands to the next
struct Carry {
    /// The bit where the next block starts, or if `finished` where the member's data ended
    at: u64,
    finished: bool,
    window: Box<[u8; WINDOW]>,
    hist: usize,
    crc: crc32fast::Hasher,
    out_bytes: u64,
}

impl Carry {
    fn try_new(body: usize) -> Result<Self, Err> {
        Ok(Self {
            at: body as u64 * 8,
            finished: false,
            window: try_alloc_zeroed_box_u8::<WINDOW>()?,
            hist: 0,
            crc: crc32fast::Hasher::new(),
            out_bytes: 0,
        })
    }

    #[cfg(test)]
    fn new(body: usize) -> Self {
        Self::try_new(body).expect("test Carry allocation")
    }

    /// Move the window over the chunk `tok`, whose last window is `phi`, unless the member ends with it.
    /// Reuses `spare` if supplied so chunks do not allocate a fresh 32 KiB box every time. Only the valid
    /// suffix `[WINDOW - new_hist..WINDOW]` is overwritten; dead prefix bytes `[0..WINDOW - new_hist]` are
    /// never read by any valid decode because `replay` rejects `dist > o + hist_len`.
    /// The chunk's own window is returned.
    fn try_pass(
        &mut self,
        phi: &[u16; WINDOW],
        tok: &TokenStream,
        spare: Option<Box<[u8; WINDOW]>>,
    ) -> Result<(Box<[u8; WINDOW]>, usize), Err> {
        let mut next = match spare {
            Some(b) => b,
            None => try_alloc_zeroed_box_u8::<WINDOW>()?,
        };
        if tok.finished {
            let valid = WINDOW - self.hist;
            next[valid..].copy_from_slice(&self.window[valid..]);
            return Ok((next, self.hist));
        }
        let hist = resolve_phi_valid(phi, &self.window, self.hist, tok.out_len, &mut next);
        Ok((
            std::mem::replace(&mut self.window, next),
            std::mem::replace(&mut self.hist, hist),
        ))
    }

    #[cfg(test)]
    fn pass(
        &mut self,
        phi: &[u16; WINDOW],
        tok: &TokenStream,
        spare: Option<Box<[u8; WINDOW]>>,
    ) -> (Box<[u8; WINDOW]>, usize) {
        self.try_pass(phi, tok, spare).expect("test Carry::pass")
    }

    fn checksum(&mut self, crc: u32, len: usize) {
        self.crc
            .combine(&crc32fast::Hasher::new_with_initial_len(crc, len as u64));
        self.out_bytes += len as u64;
    }
}

/// Decode every member of `padded[..len]`: `stretch` decodes one stretch, given its chunk starts.
fn members(
    padded: &[u8],
    len: usize,
    threads: usize,
    chunk: usize,
    one_member: bool,
    mut stretch: impl FnMut(&[u64], &mut Carry, &mut Stats) -> Result<(), Err>,
) -> Result<Stats, Err> {
    members_with_searches(
        padded,
        len,
        chunk,
        one_member,
        |searches, one_member, carry, stats| {
            let starts = searches
                .find_chunks(threads, one_member)?
                .ok_or(SEVERAL_MEMBERS)?;
            stats.chunks_found += starts.len() - 1;
            stretch(&starts, carry, stats)
        },
    )
}

/// Like [`members`], but hands each stretch's [`finder::Searches`] directly to `on_stretch`
/// so callers can run chunk discovery inside an existing worker scope.
fn members_with_searches(
    padded: &[u8],
    len: usize,
    chunk: usize,
    one_member: bool,
    mut on_stretch: impl FnMut(&finder::Searches<'_>, bool, &mut Carry, &mut Stats) -> Result<(), Err>,
) -> Result<Stats, Err> {
    use gzip::{parse_header, verify_trailer};
    if len == 0 {
        return Err("empty gzip input");
    }
    if padded.len() < len.saturating_add(PAD) {
        return Err("input missing padding");
    }
    let raw = &padded[..len];
    let chunk = chunk.max(1);
    let mut stats = Stats::default();
    let mut horizon = finder::Horizon::new(chunk);
    let mut pos = 0;
    while pos < len {
        let body = parse_header(raw, pos)?;
        if body + 8 > len {
            return Err("truncated gzip trailer");
        }
        let mut carry = Carry::try_new(body)?;
        horizon.member(raw, body);
        loop {
            let (end, chunk) = horizon.stretch((carry.at / 8) as usize, len - 8, chunk);
            let searches =
                finder::Searches::new(padded, carry.at, end, len - 8, chunk, STORED_AFTER);
            stats.stretches += 1;
            on_stretch(
                &searches,
                one_member && stats.stretches == 1,
                &mut carry,
                &mut stats,
            )?;
            if carry.finished {
                break;
            }
            horizon.further();
        }
        let end = (carry.at / 8) as usize;
        pos = verify_trailer(raw, end, carry.crc.finalize(), carry.out_bytes as u32)?;
        horizon.done(end - body);
        stats.members += 1;
        stats.out_bytes += carry.out_bytes;
    }
    Ok(stats)
}

/// Worker thread stack size (256 KiB): all large decoder buffers are heap-allocated (`Box`/`Vec`),
/// so 256 KiB is >16x deeper than peak worker call frames while slashing 20T virtual stack
/// reservations from 40 MiB to 5 MiB (eliminating virtual-address-space exhaustion under tight
/// `RLIMIT_AS`).
pub(super) const WORKER_STACK: usize = 256 * 1024;

/// Run `work` on `threads` threads (calling thread + `threads - 1` helpers), or on as many helpers
/// as the system allows.
fn on_threads(threads: usize, work: impl Fn() + Sync) {
    let helpers = threads.saturating_sub(1);
    if helpers == 0 {
        work();
        return;
    }
    std::thread::scope(|sc| {
        for _ in 0..helpers {
            if std::thread::Builder::new()
                .stack_size(WORKER_STACK)
                .spawn_scoped(sc, &work)
                .is_err()
            {
                break;
            }
        }
        work();
    });
}
