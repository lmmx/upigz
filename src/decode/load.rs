//! Reading the compressed file on the decoder's threads.
//!
//! Most of the time to read a file that is in the page cache goes on the buffer: the system zeroes each
//! page and then copies over it. So the threads each read their own pieces into their own parts of one
//! buffer. What the decoder is given is the same as from one read, and whatever a whole read of a file
//! that isn't changing wouldn't have met (a piece that is short or fails, or more bytes at the end) is
//! left to one: the caller reads the file again from its start.

use std::fs::File;

/// What a thread reads at a time
#[cfg(unix)]
const PIECE: usize = 1 << 20;
/// A shorter file is read before the threads would have started.
#[cfg(unix)]
const LONG: usize = 4 * PIECE;
/// More threads than this would wait for memory, not for a processor. (A forecast for the i9: not
/// measured there yet.)
#[cfg(unix)]
const MAX_READERS: usize = 8;

/// A piece that took longer than this (~250 MB/s) probably wasn't in the cache. From the cache,
/// 1 MiB into fresh memory takes ~0.3–1.2 ms under multi-thread fault contention.
#[cfg(unix)]
const SLOW: std::time::Duration = std::time::Duration::from_millis(4);

#[cfg(unix)]
struct Pieces<I> {
    left: I,
    read: usize,
    slow: usize,
    failed: bool,
}

#[cfg(unix)]
impl<I> Pieces<I> {
    /// Several threads at different places in a file spoil the system's reading ahead. So when most
    /// pieces seem to come from the disk, one is read at a time, in order, and that stays so.
    /// (A wrong guess costs time only. One slow piece can be a thread that had to wait its turn.)
    fn in_turn(&self) -> bool {
        self.slow >= 2 && self.slow * 2 > self.read
    }

    fn count(&mut self, slow: bool, ok: bool) {
        if !self.in_turn() {
            self.read += 1;
            self.slow += usize::from(slow);
        }
        self.failed |= !ok;
    }
}

/// The bytes of `file` from `from` to `size` and [`super::PAD`] zeros, or None if it should be read in
/// one go.
///
/// A file that isn't at `from` is for one read, which goes on from where it is. Opening `/dev/stdin` or
/// `/dev/fd/N` gives one on macOS and the BSDs, where it shares the position of what is already open.
/// So the file is left at its end, as one read leaves it.
#[cfg(unix)]
pub fn read_in_pieces(mut file: &File, from: u64, size: u64, threads: usize) -> Option<Vec<u8>> {
    use std::io::{Seek, SeekFrom};
    use std::os::unix::fs::FileExt;
    use std::sync::{Mutex, PoisonError};

    let end = size;
    let size = usize::try_from(end.checked_sub(from)?).ok()?;
    let threads = threads.min(MAX_READERS).min(size / PIECE);
    if threads < 2 || size < LONG {
        return None;
    }
    if !file.stream_position().is_ok_and(|at| at == from) {
        return None;
    }
    let mut padded = super::direct::try_alloc_zeroed(size.checked_add(super::PAD)?)?;
    let pieces = Mutex::new(Pieces {
        left: padded[..size].chunks_mut(PIECE).enumerate(),
        read: 0,
        slow: 0,
        failed: false,
    });
    let lock = || pieces.lock().unwrap_or_else(PoisonError::into_inner);
    super::on_threads(threads, || loop {
        let mut p = lock();
        if p.failed {
            break;
        }
        let Some((k, piece)) = p.left.next() else {
            break;
        };
        let held = p.in_turn().then_some(p);
        let start = std::time::Instant::now();
        let ok = file.read_exact_at(piece, from + (k * PIECE) as u64).is_ok();
        let slow = start.elapsed() > SLOW;
        held.unwrap_or_else(lock).count(slow, ok);
    });
    let failed = pieces.into_inner().map_or(true, |p| p.failed);
    let ends = matches!(file.read_at(&mut [0], end), Ok(0));
    (ends && !failed && file.seek(SeekFrom::Start(end)).is_ok()).then_some(padded)
}

/// Other systems have no read that leaves the file's position alone.
#[cfg(not(unix))]
pub fn read_in_pieces(_: &File, _: u64, _: u64, _: usize) -> Option<Vec<u8>> {
    None
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::io::{Seek, SeekFrom};

    #[test]
    fn pieces_are_read_in_turn_once_most_are_slow() {
        let after = |pieces: &[bool]| {
            let mut p = Pieces {
                left: (),
                read: 0,
                slow: 0,
                failed: false,
            };
            pieces.iter().for_each(|&slow| p.count(slow, true));
            p.in_turn()
        };
        assert!(!after(&[]));
        assert!(!after(&[true]));
        assert!(!after(&[false, false, true, true]));
        assert!(after(&[true, true]));
        assert!(after(&[false, true, true]));
        // It stays so, though they come faster in turn
        assert!(after(&[true, true, false, false, false, false]));
    }

    #[test]
    fn the_file_and_padding_or_nothing() {
        let path = std::env::temp_dir().join(format!("upigz-load-{}", std::process::id()));
        for size in [
            LONG - 1,
            LONG,
            LONG + 1,
            7 * PIECE - 1,
            7 * PIECE,
            9 * PIECE + 4097,
        ] {
            let bytes: Vec<u8> = (0..size as u32)
                .map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8)
                .collect();
            std::fs::write(&path, &bytes).unwrap();
            let read = |size: usize, threads| {
                read_in_pieces(&File::open(&path).unwrap(), 0, size as u64, threads)
            };
            for threads in [2, 3, 8, 1000] {
                let got = read(size, threads);
                if size < LONG {
                    assert!(got.is_none());
                    continue;
                }
                let got = got.unwrap();
                assert!(got[..size] == bytes[..]);
                assert_eq!(got[size..], [0; super::super::PAD]);
                // The file was cut, or has grown, since its size was asked for
                for wrong in [size + 1, size - 1, size + 3 * PIECE, LONG] {
                    let got = read(wrong, threads);
                    assert_eq!(got.is_some(), wrong == size);
                }
            }
            // The rest of a file, from where it is, and nothing if it is somewhere else
            for from in [1, PIECE, size - LONG.min(size), size] {
                let mut file = File::open(&path).unwrap();
                let rest = |file: &File| read_in_pieces(file, from as u64, size as u64, 4);
                assert!(from == 0 || rest(&file).is_none());
                file.seek(SeekFrom::Start(from as u64)).unwrap();
                let got = rest(&file);
                assert_eq!(got.is_some(), size - from >= LONG, "{from} of {size}");
                if let Some(got) = got {
                    assert!(got[..size - from] == bytes[from..]);
                    assert_eq!(file.stream_position().unwrap(), size as u64);
                }
            }
            assert!(read(size, 1).is_none());
            assert!(read(size, 0).is_none());
        }
        // A read that fails
        let file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
        assert!(read_in_pieces(&file, 0, LONG as u64, 4).is_none());
        std::fs::remove_file(&path).unwrap();
        assert!(read_in_pieces(&file, 0, u64::MAX, 4).is_none());
    }
}
