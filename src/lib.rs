//! Parallel gzip decompression, in safe Rust.
//!
//! Most gzip files are one long member, with nothing in the format to say where a second thread could
//! start. upigz finds likely starts itself, decodes from all of them at once, and keeps a piece only if
//! the one before it ends exactly where it began. So a wrong guess can cost time, but never the output,
//! and every member's CRC-32 and length are checked as well.
//!
//! # In memory
//!
//! ```
//! # let gz = [31, 139, 8, 0, 0, 0, 0, 0, 0, 3, 203, 72, 205, 201, 201, 7, 0, 134, 166, 16, 54, 5, 0, 0, 0];
//! let bytes = upigz::decompress(&gz)?;
//! assert_eq!(bytes, b"hello");
//! # Ok::<(), upigz::Error>(())
//! ```
//!
//! # To a writer
//!
//! This writes the output as it goes, and holds only a few chunks of an ordinary file's at a time.
//!
//! ```no_run
//! use upigz::{Decoder, Input};
//!
//! let input = Input::open("big.json.gz")?;
//! let written = Decoder::new().threads(8).decode_to(&input, std::io::stdout())?;
//! eprintln!("{written} bytes");
//! # Ok::<(), upigz::Error>(())
//! ```
//!
//! # What to know before using it
//!
//! - **The compressed file is held in memory,** whole, in both modes. There is no `Read` adapter yet.
//! - **Nothing limits the memory that a hostile file can take.** gzip can expand a thousandfold.
//!   [`Decoder::decode`] allocates the whole output. [`Decoder::decode_to`] holds up to `threads + 4` chunks
//!   of it, but a file can be made so that nearly all of it is one chunk, held before the writer is
//!   called. So a writer that stops at a limit is no protection. Limit the process instead.
//! - **Members are decoded one after another.** A file of many small members (BGZF, for one) is decoded
//!   correctly, but gains nothing from more threads.
//! - **Bytes after the last member are an error,** zero padding included. gzip warns and ignores them.
//! - **Build for your CPU.** The published timings are of builds with
//!   `RUSTFLAGS="-C target-cpu=x86-64-v3"` (AVX2 and BMI2) or the like. The default x86-64 target gives the
//!   same output, more slowly. There is no choice of kernel at run time.

mod decode;

use std::fs::File;
use std::io::{self, Read, Write};
use std::num::NonZeroUsize;
use std::path::Path;

use decode::PAD;

const KIB: usize = 1 << 10;
const MIB: usize = 1 << 20;

/// Why a decode failed. Output already written by [`Decoder::decode_to`] stays written.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// The input isn't valid gzip: damaged, cut short, or followed by something else. The text says
    /// what was found, and may change between versions.
    Invalid(&'static str),
    /// Reading or writing failed, or the system refused memory or to start any thread.
    Io(io::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid(what) => write!(f, "invalid gzip data: {what}"),
            Self::Io(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Invalid(_) => None,
            Self::Io(e) => Some(e),
        }
    }
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<Error> for io::Error {
    fn from(e: Error) -> Self {
        match e {
            Error::Invalid(_) => Self::new(io::ErrorKind::InvalidData, e),
            Error::Io(e) => e,
        }
    }
}

/// Compressed bytes, ready to decode: a gzip file and a few bytes of padding that the decoder needs
/// after it.
///
/// From a `Vec<u8>` nothing is copied unless the vector has to grow for the padding. From a slice the
/// bytes are copied.
#[derive(Clone)]
pub struct Input {
    padded: Vec<u8>,
}

impl Input {
    /// Read a whole file.
    pub fn open(path: impl AsRef<Path>) -> io::Result<Self> {
        let file = File::open(path)?;
        // (a size that is wrong, as a pipe's is, only costs the vector a move)
        let size = file.metadata().map_or(0, |m| m.len());
        Self::read_from_file(file, size)
    }

    /// Read a whole file from an already-opened handle and metadata size hint.
    pub(crate) fn read_from_file(mut file: File, size: u64) -> io::Result<Self> {
        let mut bytes = Vec::new();
        let room = usize::try_from(size).unwrap_or(0).saturating_add(PAD);
        bytes.try_reserve_exact(room)?;
        file.read_to_end(&mut bytes)?;
        bytes.try_reserve_exact(PAD)?;
        bytes.extend_from_slice(&[0; PAD]);
        Ok(Self { padded: bytes })
    }

    /// Read everything that `reader` gives.
    pub fn read(mut reader: impl Read) -> io::Result<Self> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes)?;
        bytes.try_reserve_exact(PAD)?;
        bytes.extend_from_slice(&[0; PAD]);
        Ok(Self { padded: bytes })
    }

    /// The compressed bytes, without the padding.
    pub fn as_bytes(&self) -> &[u8] {
        &self.padded[..self.len()]
    }

    /// How many compressed bytes there are.
    pub fn len(&self) -> usize {
        self.padded.len() - PAD
    }

    /// Whether there are none. (That is not a valid gzip file.)
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl std::fmt::Debug for Input {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Input").field("len", &self.len()).finish()
    }
}

impl From<Vec<u8>> for Input {
    fn from(mut bytes: Vec<u8>) -> Self {
        bytes.reserve_exact(PAD);
        bytes.extend_from_slice(&[0; PAD]);
        Self { padded: bytes }
    }
}

impl From<&[u8]> for Input {
    fn from(bytes: &[u8]) -> Self {
        let mut padded = Vec::with_capacity(bytes.len() + PAD);
        padded.extend_from_slice(bytes);
        padded.into()
    }
}

/// Decompress a gzip file held in memory, on as many threads as there are CPUs to run them.
///
/// The compressed bytes are copied once, for padding. [`Input`] with [`Decoder::decode`] avoids that.
pub fn decompress(gz: &[u8]) -> Result<Vec<u8>, Error> {
    Decoder::new().decode(&gz.into())
}

/// A decoder, with its settings and the buffers it can reuse.
#[derive(Default)]
pub struct Decoder {
    /// None: as many as there are CPUs
    threads: Option<NonZeroUsize>,
    /// None: by the size of the file
    chunk: Option<NonZeroUsize>,
    scratch: decode::Scratch,
}

impl std::fmt::Debug for Decoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Decoder")
            .field("threads", &self.threads)
            .field("chunk_size", &self.chunk)
            .finish_non_exhaustive()
    }
}

impl Decoder {
    /// A decoder that chooses its own thread count and chunk size.
    pub fn new() -> Self {
        Self::default()
    }

    /// Decode on `n` threads, or 1,024 if that is fewer. 0 means the default,
    /// [`std::thread::available_parallelism`]. Under a limit on address space, as many of them start
    /// as there is room for.
    pub fn threads(mut self, n: usize) -> Self {
        self.threads = NonZeroUsize::new(n);
        self
    }

    /// Give each thread about this many compressed bytes at a time. 0 means the default, which is
    /// 1 MiB, or 256 KiB for one long member on 10 threads or more.
    ///
    /// The output is the same at any size. Smaller chunks take less memory, and larger ones less work.
    pub fn chunk_size(mut self, bytes: usize) -> Self {
        self.chunk = NonZeroUsize::new(bytes);
        self
    }

    fn thread_count(&self) -> usize {
        self.threads
            .or_else(|| std::thread::available_parallelism().ok())
            .map_or(1, NonZeroUsize::get)
            .min(MAX_THREADS)
    }

    /// Decode every member of `input` into one new buffer.
    ///
    /// Produces the exact same bytes as [`Decoder::decode_to`] into a `Vec<u8>`, placing decoded
    /// output directly into the returned buffer.
    ///
    /// # Errors
    ///
    /// If the input isn't valid gzip, or the system refuses the memory for the output. No partial output is
    /// returned.
    pub fn decode(&mut self, input: &Input) -> Result<Vec<u8>, Error> {
        let threads = self.thread_count();
        if threads == 1 && self.chunk.is_none() {
            self.scratch.clear_mt();
            return decode::decode_direct_vec(
                &input.padded,
                input.len(),
                self.scratch.direct_mut(),
            );
        }
        let mut run = |chunk, one_member| {
            decode::decode_fresh(
                &input.padded,
                input.len(),
                threads,
                chunk,
                threads + 2,
                &mut self.scratch,
                one_member,
            )
        };
        match self.chunk {
            Some(chunk) => run(chunk.get(), false),
            None if threads >= SMALL_CHUNKS_FROM && input.len() >= LONG => {
                match run(256 * KIB, true) {
                    Err(Error::Invalid(decode::SEVERAL_MEMBERS)) => run(MIB, false),
                    result => result,
                }
            }
            None => run(MIB, false),
        }
    }

    /// Decode every member of `input` to `writer`, in order, and return how many bytes that was.
    ///
    /// `writer` is called on this thread. Each call gets a large piece of the output (except at the
    /// end of a file, or on multiple threads with small members), so it needs no buffer of its own,
    /// and it is not flushed. The decoder keeps its buffers for the next call.
    ///
    /// # Errors
    ///
    /// If the input isn't valid gzip or `writer` fails. By then `writer` may have been given some of the
    /// output, and a member's checksum is known only after its last byte: treat what was written as
    /// valid only once this returns `Ok`.
    pub fn decode_to(&mut self, input: &Input, writer: impl Write) -> Result<u64, Error> {
        let threads = self.thread_count();
        let mut sink = Sink {
            writer,
            failed: None,
            wrote_any: false,
        };
        if threads == 1 && self.chunk.is_none() {
            self.scratch.clear_mt();
            let result = decode::decode_direct_to(
                &input.padded,
                input.len(),
                &mut sink,
                self.scratch.direct_mut(),
            );
            return match (result, sink.failed) {
                (Ok(out_bytes), _) => Ok(out_bytes),
                (Err(_), Some(e)) => Err(Error::Io(e)),
                (Err(decode::OOM), None) => {
                    Err(Error::Io(io::Error::from(io::ErrorKind::OutOfMemory)))
                }
                (Err(e), None) => Err(Error::Invalid(e)),
            };
        }
        let mut run = |chunk, one_member| {
            decode::decode_stream(
                &input.padded,
                input.len(),
                threads,
                chunk,
                threads + 2,
                &mut sink,
                &mut self.scratch,
                one_member,
            )
        };
        let result = match self.chunk {
            Some(chunk) => run(chunk.get(), false),
            None if threads >= SMALL_CHUNKS_FROM && input.len() >= LONG => {
                match run(256 * KIB, true) {
                    // (nothing has been written yet)
                    Err(decode::SEVERAL_MEMBERS) => run(MIB, false),
                    result => result,
                }
            }
            None => run(MIB, false),
        };
        match (result, sink.failed) {
            (Ok(stats), _) => Ok(stats.out_bytes),
            (Err(_), Some(e)) => Err(Error::Io(e)),
            (Err(decode::OOM), None) => Err(Error::Io(io::Error::from(io::ErrorKind::OutOfMemory))),
            (Err(e @ decode::NO_THREAD), None) => Err(Error::Io(io::Error::other(e))),
            (Err(e), None) => Err(Error::Invalid(e)),
        }
    }

    /// Decode a file at `path` to `writer`, in order, and return how many bytes that was.
    ///
    /// On Unix, regular seekable files of at least 1 MiB opened at offset 0 and decoded on two or
    /// more threads are read through bounded positional windows instead of loading the entire
    /// compressed file into memory up front. Smaller files, single-threaded runs, pipes, FIFOs,
    /// files opened past offset 0 (such as shared `/dev/stdin` duplicates on macOS and the BSDs),
    /// and other platforms fall back to reading the whole file into memory and calling
    /// [`Decoder::decode_to`].
    ///
    /// If a bounded positional read fails with an I/O error before any output byte has been
    /// written, the decoder clears its file-input buffers and falls back once to reading the file
    /// in full so error order matches [`Decoder::decode_to`].
    ///
    /// # Errors
    ///
    /// If opening or reading `path` fails, the input isn't valid gzip, or `writer` fails. By then
    /// `writer` may have been given some of the output, and a member's checksum is known only after
    /// its last byte: treat what was written as valid only once this returns `Ok`.
    pub fn decode_file_to(
        &mut self,
        path: impl AsRef<Path>,
        writer: impl Write,
    ) -> Result<u64, Error> {
        let mut file = File::open(path)?;
        let meta = file.metadata().ok();
        let size = meta.as_ref().map_or(0, |m| m.len());
        #[cfg(unix)]
        {
            use std::io::Seek;
            let threads = self.thread_count();
            let is_regular = meta.as_ref().is_some_and(|m| m.is_file());
            let at_start = file.stream_position().is_ok_and(|p| p == 0);
            if threads >= 2 && is_regular && size >= FILE_STREAM_MIN && at_start {
                let mut sink = Sink {
                    writer,
                    failed: None,
                    wrote_any: false,
                };
                let mut run = |chunk, one_member| {
                    decode::decode_stream_source(
                        decode::Source::File {
                            file: &file,
                            len: size,
                        },
                        threads,
                        chunk,
                        threads + 2,
                        &mut sink,
                        &mut self.scratch,
                        one_member,
                    )
                };
                let result = match self.chunk {
                    Some(chunk) => run(chunk.get(), false),
                    None if threads >= SMALL_CHUNKS_FROM && size >= LONG as u64 => {
                        match run(256 * KIB, true) {
                            // (nothing has been written yet)
                            Err(decode::SourceErr::Invalid(decode::SEVERAL_MEMBERS)) => {
                                run(MIB, false)
                            }
                            result => result,
                        }
                    }
                    None => run(MIB, false),
                };
                return match (result, sink.failed) {
                    (Ok((stats, final_pos)), _) => {
                        let _ = file.seek(io::SeekFrom::Start(final_pos));
                        Ok(stats.out_bytes)
                    }
                    (_, Some(e)) => Err(Error::Io(e)),
                    (Err(decode::SourceErr::Io(_)), None) if !sink.wrote_any => {
                        self.scratch.clear_in();
                        let input = Input::read_from_file(file, size)?;
                        self.decode_to(&input, sink.writer)
                    }
                    (Err(decode::SourceErr::Io(e)), None) => Err(Error::Io(e)),
                    (Err(decode::SourceErr::Invalid(decode::OOM)), None) => {
                        Err(Error::Io(io::Error::from(io::ErrorKind::OutOfMemory)))
                    }
                    (Err(decode::SourceErr::Invalid(e @ decode::NO_THREAD)), None) => {
                        Err(Error::Io(io::Error::other(e)))
                    }
                    (Err(decode::SourceErr::Invalid(e)), None) => Err(Error::Invalid(e)),
                };
            }
        }
        let input = Input::read_from_file(file, size)?;
        self.decode_to(&input, writer)
    }
}

/// More would only cost memory
const MAX_THREADS: usize = 1024;

/// Streaming one member of at least `LONG` compressed bytes takes 256 KiB chunks from this many
/// threads up, and 1 MiB chunks otherwise. That is what was measured on a 10-core i9-10900K, and only
/// there: 256 KiB was faster on all five files at 10 and 20 threads. Files of several members weren't
/// measured, so they keep 1 MiB.
const SMALL_CHUNKS_FROM: usize = 10;
const LONG: usize = 6 * MIB;

/// Minimum regular-file size (on Unix, with `threads >= 2` and offset 0) to use bounded positional
/// streaming instead of reading the whole file up front.
#[cfg(unix)]
const FILE_STREAM_MIN: u64 = MIB as u64;

/// Keeps the writer's own error, which the decoder has no use for, and tracks whether any output
/// byte has already been handed to the writer.
struct Sink<W> {
    writer: W,
    failed: Option<io::Error>,
    wrote_any: bool,
}

impl<W: Write> Write for Sink<W> {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        if !b.is_empty() {
            self.wrote_any = true;
        }
        self.writer.write(b)
    }

    fn write_all(&mut self, b: &[u8]) -> io::Result<()> {
        if !b.is_empty() {
            self.wrote_any = true;
        }
        self.writer.write_all(b).map_err(|e| {
            let kind = e.kind();
            self.failed = Some(e);
            kind.into()
        })
    }

    fn flush(&mut self) -> io::Result<()> {
        self.writer.flush()
    }
}
