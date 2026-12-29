//! The decoder: a member is cut into chunks at likely block starts, each chunk is decoded to tokens
//! before the 32 KiB before it are known, the windows are handed on in order, and the tokens are
//! replayed to bytes and checksummed in parallel.
//!
//! This is M3a with its repairs, as measured on the i9 (docs/journal/2026-12-28-i9-m3a-repaired-result.md
//! in the repository), with the research crates' switches and alternatives taken out.

mod finder;
mod fresh;
mod gzip;
mod header;
mod lut;
mod replay;
mod screen;
mod stream;
mod tables;
#[cfg(test)]
mod tests;
mod tokens;

pub use fresh::decode_fresh;
pub use stream::{decode_stream, Scratch};

use replay::{resolve_phi_valid, TokenStream, WINDOW};

pub type Err = &'static str;

/// The one error that isn't about the input
pub const NO_THREAD: Err = "no thread could be started";
/// Asked to decode one member, and another seems to follow it. Nothing has been written.
pub const SEVERAL_MEMBERS: Err = "several members";

/// How many bytes must follow the input, so that 8-byte refills stay in bounds
pub const PAD: usize = 16;

/// Look for stored blocks once a search for a dynamic one has gone this many bytes.
const STORED_AFTER: Option<usize> = Some(64 << 10);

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
    fn new(body: usize) -> Self {
        Self {
            at: body as u64 * 8,
            finished: false,
            window: vec![0; WINDOW].try_into().unwrap(),
            hist: 0,
            crc: crc32fast::Hasher::new(),
            out_bytes: 0,
        }
    }

    /// Move the window over the chunk `tok`, whose last window is `phi`, unless the member ends with it.
    /// The chunk's own window is returned.
    fn pass(&mut self, phi: &[u16; WINDOW], tok: &TokenStream) -> (Box<[u8; WINDOW]>, usize) {
        if tok.finished {
            return (self.window.clone(), self.hist);
        }
        let mut next: Box<[u8; WINDOW]> = vec![0; WINDOW].try_into().unwrap();
        let hist = resolve_phi_valid(phi, &self.window, self.hist, tok.out_len, &mut next);
        (
            std::mem::replace(&mut self.window, next),
            std::mem::replace(&mut self.hist, hist),
        )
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
    each_stretch(padded, len, chunk, |searches, carry, stats| {
        let first = one_member && stats.stretches == 1;
        let starts = searches
            .find_chunks::<false>(threads, first)
            .ok_or(SEVERAL_MEMBERS)?;
        stats.chunks_found += starts.len() - 1;
        stretch(&starts, carry, stats)
    })
}

/// Parse and validate members independently of how a stretch schedules its searches.
fn each_stretch(
    padded: &[u8],
    len: usize,
    chunk: usize,
    mut stretch: impl FnMut(&finder::Searches<'_>, &mut Carry, &mut Stats) -> Result<(), Err>,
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
        let mut carry = Carry::new(body);
        horizon.member(raw, body);
        loop {
            let (end, chunk) = horizon.stretch((carry.at / 8) as usize, len - 8, chunk);
            let searches =
                finder::Searches::new(padded, carry.at, end, len - 8, chunk, STORED_AFTER);
            stats.stretches += 1;
            stretch(&searches, &mut carry, &mut stats)?;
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

/// Run `work` on `threads` threads, or on as many of them as the system allows, and here if it allows none.
fn on_threads(threads: usize, work: impl Fn() + Sync) {
    std::thread::scope(|sc| {
        for i in 0..threads {
            if std::thread::Builder::new().spawn_scoped(sc, &work).is_err() {
                if i == 0 {
                    work();
                }
                break;
            }
        }
    });
}
