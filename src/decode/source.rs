//! Input source abstraction for unified bounded-buffer file streaming and in-memory decoding.
//!
//! # Exact File Prefix Invariant
//!
//! Zeroed [`PAD`] guard bytes are appended to a file-backed [`Window`] **only** when `read_at`
//! actually observed EOF (`Ok(0)`). Non-EOF windows expose **only real file bytes** with zero
//! synthetic trailing zeros, so neither `tokens::read_stored` nor `direct::read_stored` can ever
//! mistake zero padding for payload bytes of a block that crosses the window end.

#[cfg(unix)]
use std::fs::File;
use std::io::{self, Write};

use super::gzip::{parse_header, verify_trailer};
use super::{Err, OOM, PAD};

/// Sliding sequential window size for headers, horizon probes, single-chunk stretches, and trailers.
#[cfg(unix)]
pub(super) const SEQ_WIN: usize = 512 << 10;

/// Maximum buffered output held by [`StageSink`] for a single-chunk decode on a non-EOF window.
#[cfg(unix)]
pub(super) const STAGE_LIMIT: usize = 4 << 20;

/// Internal sentinel returned by [`StageSink`] when output exceeds [`STAGE_LIMIT`].
#[cfg(unix)]
pub(super) const STAGE_FULL: &str = "stage buffer full";

/// Internal sentinel returned by [`StageSink`] when reserving staging space fails.
#[cfg(unix)]
pub(super) const STAGE_OOM: &str = "stage buffer oom";

/// Error produced when decoding from a [`Source`].
#[derive(Debug)]
pub enum SourceErr {
    Invalid(Err),
    Io(io::Error),
}

impl From<Err> for SourceErr {
    fn from(e: Err) -> Self {
        Self::Invalid(e)
    }
}

impl From<io::Error> for SourceErr {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// Read-only compressed input source shared across the member loop, finder, and streaming pipeline.
#[derive(Clone, Copy)]
pub enum Source<'a> {
    Mem {
        padded: &'a [u8],
        len: usize,
    },
    #[cfg(unix)]
    File {
        file: &'a File,
        len: u64,
    },
}

impl<'a> Source<'a> {
    pub(super) fn len_u64(self) -> u64 {
        match self {
            Source::Mem { len, .. } => len as u64,
            #[cfg(unix)]
            Source::File { len, .. } => len,
        }
    }

    pub(super) fn is_file(self) -> bool {
        #[cfg(unix)]
        {
            matches!(self, Source::File { .. })
        }
        #[cfg(not(unix))]
        {
            false
        }
    }
}

/// A borrowed slice of real compressed bytes, optionally followed by [`PAD`] zeros iff `at_eof`.
#[cfg(unix)]
pub(super) struct Window<'a> {
    pub(super) slice: &'a [u8],
    pub(super) real_len: usize,
    pub(super) at_eof: bool,
}

/// Read up to `dst.len()` bytes starting at `off` via positional reads, retrying `EINTR` and
/// short reads. Returns `(bytes_read, hit_eof)` where `hit_eof` is `true` iff `read_at` returned
/// `Ok(0)`.
#[cfg(unix)]
pub(super) fn read_at_full(file: &File, off: u64, dst: &mut [u8]) -> io::Result<(usize, bool)> {
    use std::os::unix::fs::FileExt;
    let mut pos = 0usize;
    while pos < dst.len() {
        let at = off
            .checked_add(pos as u64)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "file offset overflow"))?;
        match file.read_at(&mut dst[pos..], at) {
            Ok(0) => return Ok((pos, true)),
            Ok(n) => pos += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok((pos, false))
}

/// Distinguish a genuine truncation (matches 0.1.6 `Invalid` errors) from a spurious/injected
/// premature `Ok(0)` before `file_len`.
#[cfg(unix)]
fn verify_eof(file: &File, end_off: u64, file_len: u64) -> io::Result<()> {
    if end_off >= file_len {
        return Ok(());
    }
    if file.metadata()?.len() > end_off {
        Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "premature end of file",
        ))
    } else {
        Ok(())
    }
}

/// Compute how many bytes to request from `file` at `base`, capping at `rem + 1` so we detect
/// file growth right past the recorded `file_len` without over-allocating near EOF.
#[cfg(unix)]
fn capped_want(base: u64, want: usize, file_len: u64) -> usize {
    let rem = file_len.saturating_sub(base);
    let max_probe = rem.saturating_add(1).min(usize::MAX as u64) as usize;
    want.min(max_probe)
}

/// Prepare `buf` fallibly to hold `[base .. base + want]` from `file`, enforcing the Exact File
/// Prefix Invariant: zeroed [`PAD`] is appended **only** when `hit_eof` is true.
#[cfg(unix)]
pub(super) fn read_window<'a>(
    file: &File,
    base: u64,
    want: usize,
    file_len: u64,
    buf: &'a mut Vec<u8>,
) -> Result<Window<'a>, SourceErr> {
    let target = capped_want(base, want, file_len).max(1);
    let alloc = target.checked_add(PAD).ok_or(SourceErr::Invalid(OOM))?;
    if buf.capacity() < alloc {
        *buf = Vec::new();
        buf.try_reserve_exact(alloc)
            .map_err(|_| SourceErr::Invalid(OOM))?;
    }
    buf.resize(target, 0);
    let (got, at_eof) = read_at_full(file, base, &mut buf[..target])?;
    if at_eof {
        verify_eof(file, base.saturating_add(got as u64), file_len)?;
        let total = got.checked_add(PAD).ok_or(SourceErr::Invalid(OOM))?;
        buf.resize(total, 0);
        buf[got..total].fill(0);
        Ok(Window {
            slice: &buf[..total],
            real_len: got,
            at_eof: true,
        })
    } else {
        Ok(Window {
            slice: &buf[..got],
            real_len: got,
            at_eof: false,
        })
    }
}

/// Extend an already-populated window starting at `base` (holding `old_real` real bytes) up to
/// `new_want` bytes, reading **only** `[old_real .. target]`. Enforces the Exact File Prefix
/// Invariant.
#[cfg(unix)]
pub(super) fn extend_window<'a>(
    file: &File,
    base: u64,
    old_real: usize,
    new_want: usize,
    file_len: u64,
    buf: &'a mut Vec<u8>,
) -> Result<Window<'a>, SourceErr> {
    let target = capped_want(base, new_want, file_len).max(old_real.saturating_add(1));
    let alloc = target.checked_add(PAD).ok_or(SourceErr::Invalid(OOM))?;
    if buf.capacity() < alloc {
        let extra = alloc.saturating_sub(buf.len());
        buf.try_reserve(extra)
            .map_err(|_| SourceErr::Invalid(OOM))?;
    }
    buf.resize(target, 0);
    let off = base
        .checked_add(old_real as u64)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "file offset overflow"))?;
    let (more, at_eof) = read_at_full(file, off, &mut buf[old_real..target])?;
    let got = old_real + more;
    if at_eof {
        verify_eof(file, base.saturating_add(got as u64), file_len)?;
        let total = got.checked_add(PAD).ok_or(SourceErr::Invalid(OOM))?;
        buf.resize(total, 0);
        buf[got..total].fill(0);
        Ok(Window {
            slice: &buf[..total],
            real_len: got,
            at_eof: true,
        })
    } else {
        Ok(Window {
            slice: &buf[..got],
            real_len: got,
            at_eof: false,
        })
    }
}

/// Zero-amplification sliding sequential window backed by a single reusable `Vec<u8>`.
/// Used for gzip headers, `Horizon` lookahead, single-chunk stretches, and trailers.
pub(super) struct SeqReader<'a> {
    #[cfg(unix)]
    buf: &'a mut Vec<u8>,
    #[cfg(not(unix))]
    _phantom: std::marker::PhantomData<&'a mut Vec<u8>>,
    #[cfg(unix)]
    base: u64,
    #[cfg(unix)]
    real: usize,
    #[cfg(unix)]
    at_eof: bool,
}

impl<'a> SeqReader<'a> {
    #[cfg(unix)]
    pub(super) fn new(buf: &'a mut Vec<u8>) -> Self {
        Self {
            buf,
            base: 0,
            real: 0,
            at_eof: false,
        }
    }

    #[cfg(not(unix))]
    pub(super) fn new(_buf: &'a mut Vec<u8>) -> Self {
        Self {
            _phantom: std::marker::PhantomData,
        }
    }

    /// Clear a cached EOF marker after `probe_eof` observed bytes appended past the old length.
    #[cfg(unix)]
    pub(super) fn clear_eof(&mut self) {
        self.at_eof = false;
    }

    /// Ensure the window starting at `pos` holds at least `min_bytes` real bytes (or reaches EOF).
    /// Returns a [`Window`] starting strictly at `pos` with the Exact File Prefix Invariant.
    #[cfg(unix)]
    pub(super) fn ensure(
        &mut self,
        file: &File,
        file_len: u64,
        pos: u64,
        min_bytes: usize,
    ) -> Result<Window<'_>, SourceErr> {
        let end = self.base.saturating_add(self.real as u64);
        let hit = if pos >= self.base && pos <= end {
            let have = (end - pos) as usize;
            have >= min_bytes || self.at_eof
        } else {
            false
        };
        if hit {
            let off = (pos - self.base) as usize;
            let real_len = self.real - off;
            let slice_end = if self.at_eof {
                self.real + PAD
            } else {
                self.real
            };
            return Ok(Window {
                slice: &self.buf[off..slice_end],
                real_len,
                at_eof: self.at_eof,
            });
        }

        // Slide any overlapping unread suffix to offset 0 to avoid re-reading bytes.
        let keep = if pos >= self.base && pos < end {
            let off = (pos - self.base) as usize;
            let rem = self.real - off;
            self.buf.copy_within(off..self.real, 0);
            rem
        } else {
            0
        };
        self.base = pos;
        let desired = min_bytes.max(SEQ_WIN);
        let target = capped_want(pos, desired, file_len).max(keep.saturating_add(1));
        let alloc = target.checked_add(PAD).ok_or(SourceErr::Invalid(OOM))?;
        if self.buf.capacity() < alloc {
            let extra = alloc.saturating_sub(self.buf.len());
            self.buf
                .try_reserve(extra)
                .map_err(|_| SourceErr::Invalid(OOM))?;
        }
        self.buf.resize(target, 0);
        let read_off = pos
            .checked_add(keep as u64)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "file offset overflow"))?;
        let (more, at_eof) = read_at_full(file, read_off, &mut self.buf[keep..target])?;
        self.real = keep + more;
        self.at_eof = at_eof;
        if at_eof {
            verify_eof(file, pos.saturating_add(self.real as u64), file_len)?;
            let total = self.real.checked_add(PAD).ok_or(SourceErr::Invalid(OOM))?;
            self.buf.resize(total, 0);
            self.buf[self.real..total].fill(0);
            Ok(Window {
                slice: &self.buf[..total],
                real_len: self.real,
                at_eof: true,
            })
        } else {
            Ok(Window {
                slice: &self.buf[..self.real],
                real_len: self.real,
                at_eof: false,
            })
        }
    }

    /// Extend the current window starting at `pos` up to `want_bytes` without re-reading already
    /// buffered bytes. Caller must have just called `ensure` at `pos`.
    #[cfg(unix)]
    pub(super) fn extend(
        &mut self,
        file: &File,
        file_len: u64,
        pos: u64,
        want_bytes: usize,
    ) -> Result<Window<'_>, SourceErr> {
        let off = pos.saturating_sub(self.base) as usize;
        if off > 0 && off <= self.real {
            self.buf.copy_within(off..self.real, 0);
            self.real -= off;
            self.base = pos;
        } else if pos != self.base {
            return self.ensure(file, file_len, pos, want_bytes);
        }
        let target = capped_want(self.base, want_bytes, file_len).max(self.real.saturating_add(1));
        let alloc = target.checked_add(PAD).ok_or(SourceErr::Invalid(OOM))?;
        if self.buf.capacity() < alloc {
            let extra = alloc.saturating_sub(self.buf.len());
            self.buf
                .try_reserve_exact(extra)
                .map_err(|_| SourceErr::Invalid(OOM))?;
        }
        self.buf.resize(target, 0);
        let read_off = self
            .base
            .checked_add(self.real as u64)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "file offset overflow"))?;
        let (more, at_eof) = read_at_full(file, read_off, &mut self.buf[self.real..target])?;
        self.real += more;
        self.at_eof = at_eof;
        if at_eof {
            verify_eof(file, self.base.saturating_add(self.real as u64), file_len)?;
            let total = self.real.checked_add(PAD).ok_or(SourceErr::Invalid(OOM))?;
            self.buf.resize(total, 0);
            self.buf[self.real..total].fill(0);
            Ok(Window {
                slice: &self.buf[..total],
                real_len: self.real,
                at_eof: true,
            })
        } else {
            Ok(Window {
                slice: &self.buf[..self.real],
                real_len: self.real,
                at_eof: false,
            })
        }
    }

    /// Probe 1 byte at `pos` to check whether a file grew after its initial `metadata().len()`.
    /// Returns `Ok(None)` at true EOF, or `Ok(Some(new_len))` if more bytes exist.
    #[cfg(unix)]
    pub(super) fn probe_eof(file: &File, pos: u64) -> io::Result<Option<u64>> {
        let mut b = [0u8; 1];
        let (n, at_eof) = read_at_full(file, pos, &mut b)?;
        if at_eof || n == 0 {
            Ok(None)
        } else {
            let meta_len = file.metadata().map_or(pos + 1, |m| m.len());
            Ok(Some(meta_len.max(pos + 1)))
        }
    }
}

/// Bounded staging writer used for single-chunk decodes over a non-EOF window so that an
/// `input overrun` retry or invalid-stream error never exposes partial or duplicate output.
#[cfg(unix)]
pub(super) struct StageSink<'a> {
    pub(super) buf: &'a mut Vec<u8>,
    limit: usize,
    pub(super) full: bool,
    pub(super) oom: bool,
}

#[cfg(unix)]
impl<'a> StageSink<'a> {
    pub(super) fn new(buf: &'a mut Vec<u8>, limit: usize) -> Self {
        buf.clear();
        Self {
            buf,
            limit,
            full: false,
            oom: false,
        }
    }
}

#[cfg(unix)]
impl Write for StageSink<'_> {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        if self.buf.len().saturating_add(b.len()) > self.limit {
            self.full = true;
            return Err(io::Error::other(STAGE_FULL));
        }
        if self.buf.try_reserve(b.len()).is_err() {
            self.oom = true;
            return Err(io::Error::new(io::ErrorKind::OutOfMemory, STAGE_OOM));
        }
        self.buf.extend_from_slice(b);
        Ok(b.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Parse a gzip header at `pos` from `source`, returning the byte offset of the DEFLATE body.
pub(super) fn parse_header_source(
    source: Source<'_>,
    seq: &mut SeqReader<'_>,
    file_len: u64,
    pos: u64,
) -> Result<u64, SourceErr> {
    match source {
        Source::Mem { padded, len } => parse_header(&padded[..len], pos as usize)
            .map(|body| body as u64)
            .map_err(SourceErr::Invalid),
        #[cfg(unix)]
        Source::File { file, .. } => {
            let mut want = 512usize;
            loop {
                let win = seq.ensure(file, file_len, pos, want)?;
                let raw = &win.slice[..win.real_len];
                match parse_header(raw, 0) {
                    Ok(body_rel) => return Ok(pos + body_rel as u64),
                    Err(e)
                        if !win.at_eof
                            && matches!(
                                e,
                                "truncated FEXTRA payload"
                                    | "unterminated FNAME"
                                    | "unterminated FCOMMENT"
                            ) =>
                    {
                        want = want.saturating_mul(2).max(win.real_len.saturating_mul(2));
                    }
                    Err(e) => return Err(SourceErr::Invalid(e)),
                }
            }
        }
    }
}

/// Verify the 8-byte gzip trailer at `end` from `source`, returning the next member offset.
pub(super) fn verify_trailer_source(
    source: Source<'_>,
    seq: &mut SeqReader<'_>,
    file_len: u64,
    end: u64,
    crc: u32,
    isize: u32,
) -> Result<u64, SourceErr> {
    match source {
        Source::Mem { padded, len } => verify_trailer(&padded[..len], end as usize, crc, isize)
            .map(|next| next as u64)
            .map_err(SourceErr::Invalid),
        #[cfg(unix)]
        Source::File { file, .. } => {
            let win = seq.ensure(file, file_len, end, 8)?;
            if win.real_len < 8 {
                return Err(SourceErr::Invalid("truncated gzip trailer"));
            }
            verify_trailer(&win.slice[..8], 0, crc, isize)
                .map(|_| end + 8)
                .map_err(SourceErr::Invalid)
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct TempFile(PathBuf);

    impl TempFile {
        fn new(name: &str, bytes: &[u8]) -> Self {
            let path =
                std::env::temp_dir().join(format!("upigz-src-{}-{name}", std::process::id()));
            std::fs::write(&path, bytes).unwrap();
            Self(path)
        }
    }

    impl Drop for TempFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    #[test]
    fn exact_file_prefix_invariant_has_no_pad_before_eof() {
        let data: Vec<u8> = (0..10_000u32).map(|i| (i % 251) as u8).collect();
        let tf = TempFile::new("prefix", &data);
        let file = File::open(&tf.0).unwrap();
        let mut buf = Vec::new();

        // Non-EOF window: exact real bytes, zero synthetic PAD.
        let win = read_window(&file, 0, 1024, data.len() as u64, &mut buf).unwrap();
        assert!(!win.at_eof);
        assert_eq!(win.real_len, 1024);
        assert_eq!(win.slice.len(), 1024);
        assert_eq!(win.slice, &data[..1024]);

        // Extending past EOF observes Ok(0), appends PAD zeros only then.
        let win2 = extend_window(&file, 0, 1024, 20_000, data.len() as u64, &mut buf).unwrap();
        assert!(win2.at_eof);
        assert_eq!(win2.real_len, data.len());
        assert_eq!(win2.slice.len(), data.len() + PAD);
        assert_eq!(&win2.slice[..data.len()], &data[..]);
        assert_eq!(&win2.slice[data.len()..], &[0; PAD]);
    }

    #[test]
    fn truncation_returns_at_eof_not_io_error() {
        let data = vec![0xABu8; 4096];
        let tf = TempFile::new("trunc", &data);
        let file = File::open(&tf.0).unwrap();
        let mut buf = Vec::new();
        // Pretend initial metadata saw 100 KiB before truncation.
        let win = read_window(&file, 0, 8192, 100_000, &mut buf).unwrap();
        assert!(win.at_eof);
        assert_eq!(win.real_len, 4096);
        assert_eq!(&win.slice[4096..], &[0; PAD]);
    }

    #[test]
    fn seq_reader_slides_and_detects_growth() {
        let data: Vec<u8> = (0..(SEQ_WIN + 50_000) as u32)
            .map(|i| (i % 253) as u8)
            .collect();
        let tf = TempFile::new("seq", &data);
        let file = File::open(&tf.0).unwrap();
        let mut buf = Vec::new();
        let mut seq = SeqReader::new(&mut buf);

        let w1 = seq.ensure(&file, data.len() as u64, 0, 64).unwrap();
        assert!(!w1.at_eof);
        assert_eq!(w1.real_len, SEQ_WIN);
        assert_eq!(&w1.slice[..64], &data[..64]);

        // Inside cached window: zero-copy hit.
        let w2 = seq.ensure(&file, data.len() as u64, 1000, 64).unwrap();
        assert_eq!(&w2.slice[..64], &data[1000..1064]);

        // Cross window boundary: slides unread suffix and reaches EOF.
        let pos = SEQ_WIN as u64 - 100;
        let w3 = seq.ensure(&file, data.len() as u64, pos, 200).unwrap();
        assert!(w3.at_eof);
        assert_eq!(w3.real_len, data.len() - pos as usize);
        assert_eq!(&w3.slice[..w3.real_len], &data[pos as usize..]);

        // Probe EOF before and after append.
        assert_eq!(
            SeqReader::probe_eof(&file, data.len() as u64).unwrap(),
            None
        );
        use std::io::Write;
        let mut app = std::fs::OpenOptions::new()
            .append(true)
            .open(&tf.0)
            .unwrap();
        app.write_all(b"MORE").unwrap();
        drop(app);
        assert_eq!(
            SeqReader::probe_eof(&file, data.len() as u64).unwrap(),
            Some(data.len() as u64 + 4)
        );
    }

    #[test]
    fn stage_sink_enforces_limit_without_partial_flush() {
        let mut buf = Vec::new();
        let mut sink = StageSink::new(&mut buf, 10);
        assert_eq!(sink.write(b"hello").unwrap(), 5);
        assert!(sink.write(b"world!").is_err());
        assert!(sink.full);
        assert!(!sink.oom);
        assert_eq!(sink.buf.as_slice(), b"hello");
    }
}
