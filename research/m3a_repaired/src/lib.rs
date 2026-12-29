#![forbid(unsafe_code)]
//! M3a, the decoder qualified on the i9 on 27 December 2026, with the faults mended that kept it from
//! adoption. The qualified crate, `research/integration_candidate`, is untouched and is the control.
//!
//! Each repair can be turned off on its own ([`Repairs`]). With all of them off this is M3a: the same
//! chunks and the same tokens. README.md says what each repair does and what was measured.

mod finder;
mod fresh;
mod screen;
mod stream;
mod tables;
mod tokens;

pub use fresh::decode_fresh;
pub use stream::{decode_stream, Scratch};
pub use upigz_integration_candidate::m3a::finder::{pad_input, IN_PAD};
pub use upigz_integration_candidate::m3a::Err;

use upigz_integration_candidate::m3a::tokens::{
    resolve_phi_valid, RewindSize, TokenStream, WINDOW,
};

/// The ring M3a was qualified with
const RING: RewindSize = RewindSize::R192K;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Repairs {
    /// Refuse the incomplete Huffman codes that gzip and zlib refuse.
    pub strict_codes: bool,
    /// Bound the search for chunks by the members' sizes, so that many members take linear time.
    pub member_horizon: bool,
    /// Look for stored blocks once a search for a dynamic one has gone this many bytes.
    pub stored_after: Option<usize>,
}

impl Repairs {
    /// M3a as it was qualified
    pub const NONE: Self = Self {
        strict_codes: false,
        member_horizon: false,
        stored_after: None,
    };
}

impl Default for Repairs {
    fn default() -> Self {
        Self {
            strict_codes: true,
            member_horizon: true,
            stored_after: Some(64 << 10),
        }
    }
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
    repairs: Repairs,
    mut stretch: impl FnMut(&[u64], &mut Carry, &mut Stats) -> Result<(), Err>,
) -> Result<Stats, Err> {
    each_stretch(padded, len, chunk, repairs, |searches, carry, stats| {
        let starts = searches.find_chunks::<false>(threads);
        stats.chunks_found += starts.len() - 1;
        stretch(&starts, carry, stats)
    })
}

/// Parse and validate members independently of how a stretch schedules its searches.
fn each_stretch(
    padded: &[u8],
    len: usize,
    chunk: usize,
    repairs: Repairs,
    mut stretch: impl FnMut(&finder::Searches<'_>, &mut Carry, &mut Stats) -> Result<(), Err>,
) -> Result<Stats, Err> {
    use upigz_integration_candidate::m3a::gzip::{parse_header, verify_trailer};
    if len == 0 {
        return Err("empty gzip input");
    }
    if padded.len() < len.saturating_add(IN_PAD) {
        return Err("input missing padding");
    }
    let raw = &padded[..len];
    let chunk = chunk.max(1);
    let mut stats = Stats::default();
    let mut horizon = finder::Horizon::new(repairs.member_horizon, chunk);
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
                finder::Searches::new(padded, carry.at, end, len - 8, chunk, repairs.stored_after);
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
