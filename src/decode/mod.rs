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
mod room;
mod source;
mod stream;
mod tables;
#[cfg(test)]
mod tests;
mod tokens;

pub use direct::{decode_direct_to, decode_direct_vec};
pub use fresh::decode_fresh;
pub use source::{Source, SourceErr};
pub use stream::{decode_stream, decode_stream_source, Scratch};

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
    let mut seq_buf = Vec::new();
    match members_source(
        Source::Mem { padded, len },
        &mut seq_buf,
        threads,
        chunk,
        one_member,
        |s, _file_len, _seq, carry, stats| stretch(s, carry, stats).map_err(SourceErr::Invalid),
    ) {
        Ok((stats, _)) => Ok(stats),
        Err(SourceErr::Invalid(e)) => Err(e),
        Err(SourceErr::Io(_)) => Err("io error"),
    }
}

/// Decode every member of `source`, probing past EOF for file growth on [`Source::File`], and
/// return `(stats, final_pos)`.
fn members_source(
    source: Source<'_>,
    seq_buf: &mut Vec<u8>,
    threads: usize,
    chunk: usize,
    one_member: bool,
    mut stretch: impl FnMut(
        &[u64],
        u64,
        &mut source::SeqReader<'_>,
        &mut Carry,
        &mut Stats,
    ) -> Result<(), SourceErr>,
) -> Result<(Stats, u64), SourceErr> {
    let mut file_len = source.len_u64();
    if file_len == 0 {
        return Err(SourceErr::Invalid("empty gzip input"));
    }
    if let Source::Mem { padded, len } = source {
        if padded.len() < len.saturating_add(PAD) {
            return Err(SourceErr::Invalid("input missing padding"));
        }
    }
    let chunk = chunk.max(1);
    let mut stats = Stats::default();
    let mut horizon = finder::Horizon::new(chunk);
    let mut seq = source::SeqReader::new(seq_buf);
    let mut pos = 0u64;
    loop {
        if pos >= file_len {
            #[cfg(unix)]
            if let Source::File { file, .. } = source {
                if let Some(new_len) = source::SeqReader::probe_eof(file, pos)? {
                    file_len = new_len;
                    seq.clear_eof();
                } else {
                    break;
                }
            } else {
                break;
            }
            #[cfg(not(unix))]
            break;
        }
        let body = source::parse_header_source(source, &mut seq, file_len, pos)?;
        if body.saturating_add(8) > file_len {
            #[cfg(unix)]
            if let Source::File { file, .. } = source {
                if let Some(new_len) = source::SeqReader::probe_eof(file, file_len)? {
                    file_len = new_len;
                    seq.clear_eof();
                }
            }
            if body.saturating_add(8) > file_len {
                return Err(SourceErr::Invalid("truncated gzip trailer"));
            }
        }
        let mut carry = Carry::try_new(0)?;
        carry.at = body.saturating_mul(8);
        horizon.member_source(source, &mut seq, file_len, body)?;
        loop {
            let body_end = file_len.saturating_sub(8);
            let (end, stretch_chunk) = horizon.stretch_u64(carry.at / 8, body_end, chunk);
            stats.stretches += 1;
            let check_one = one_member && stats.stretches == 1;
            let starts = match source {
                Source::Mem { padded, .. } => finder::Searches::new(
                    padded,
                    carry.at,
                    end as usize,
                    body_end as usize,
                    stretch_chunk,
                    STORED_AFTER,
                )
                .find_chunks(threads, check_one)?
                .ok_or(SourceErr::Invalid(SEVERAL_MEMBERS))?,
                #[cfg(unix)]
                Source::File { file, .. } => finder::find_chunks_file(
                    file,
                    file_len,
                    carry.at,
                    end,
                    body_end,
                    stretch_chunk,
                    STORED_AFTER,
                    threads,
                    check_one,
                )?
                .ok_or(SourceErr::Invalid(SEVERAL_MEMBERS))?,
            };
            stats.chunks_found += starts.len() - 1;
            stretch(&starts, file_len, &mut seq, &mut carry, &mut stats)?;
            if carry.finished {
                break;
            }
            horizon.further();
        }
        let end = carry.at / 8;
        pos = source::verify_trailer_source(
            source,
            &mut seq,
            file_len,
            end,
            carry.crc.finalize(),
            carry.out_bytes as u32,
        )?;
        horizon.done_u64(end - body);
        stats.members += 1;
        stats.out_bytes += carry.out_bytes;
    }
    Ok((stats, pos))
}

/// Worker thread stack size (256 KiB): all large decoder buffers are heap-allocated (`Box`/`Vec`),
/// so 256 KiB is >16x deeper than peak worker call frames while slashing 20T virtual stack
/// reservations from 40 MiB to 5 MiB (eliminating virtual-address-space exhaustion under tight
/// `RLIMIT_AS`).
pub(super) const WORKER_STACK: usize = 256 * 1024;

/// Run `work` on `threads` threads (calling thread + `threads - 1` helpers), or on as many helpers
/// as the system allows and there is room for ([`room`]).
fn on_threads(threads: usize, work: impl Fn() + Sync) {
    let room = room::room_for(threads.saturating_sub(1));
    let helpers = room.threads;
    if helpers == 0 {
        work();
        return;
    }
    std::thread::scope(|sc| {
        for _ in 0..helpers {
            if std::thread::Builder::new()
                .stack_size(WORKER_STACK)
                .spawn_scoped(sc, || {
                    room.arrived();
                    work();
                })
                .is_err()
            {
                break;
            }
        }
        work();
    });
}
