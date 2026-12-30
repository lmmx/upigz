//! One call per process, the contract of `bench/scaling/driver.rs`: the compressed file is
//! resident before the clock starts, and a fresh output is allocated inside it.
//!
//! Usage: `<bin> FILE THREADS fresh|stream check|time`. `check` writes the output to stdout.
//! `time` prints `bytes nanoseconds cpu_nanoseconds` to stderr.
use std::error::Error;
use std::fs::File;
use std::io::{self, Write};
use std::os::fd::AsFd;
use std::time::Instant;

pub type Outcome<T> = Result<T, Box<dyn Error>>;
pub type Stream<I> = fn(&I, usize, &mut File) -> Outcome<u64>;

fn cpu() -> u64 {
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `t` is a valid timespec for the call to fill in.
    assert_eq!(
        unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut t) },
        0
    );
    t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64
}

/// The gzip trailer's length field. upigz itself sizes a fresh output from it, so every library whose
/// API takes a size or a buffer is given it too. (Every timed file is under 4 GiB.)
pub fn isize_of(gz: &[u8]) -> usize {
    gz.last_chunk()
        .map_or(0, |b| u32::from_le_bytes(*b) as usize)
}

/// Runs one contract. `prepare` turns the file's bytes into the library's own input type before the
/// clock starts. A decoder with no verified gzip streaming API passes `None`, and is refused it.
pub fn main<I>(
    prepare: impl FnOnce(Vec<u8>) -> I,
    fresh: fn(&I, usize) -> Outcome<Vec<u8>>,
    stream: Option<Stream<I>>,
) {
    let a: Vec<_> = std::env::args().collect();
    let input = prepare(std::fs::read(&a[1]).expect("input"));
    let threads: usize = a[2].parse().expect("threads");
    let check = a[4] == "check";
    // (unbuffered, and `Send`, which one library's API needs)
    let mut stdout = File::from(io::stdout().as_fd().try_clone_to_owned().unwrap());
    let (cpu0, start) = (cpu(), Instant::now());
    let result = match a[3].as_str() {
        "fresh" => fresh(&input, threads).map(|v| (v.len() as u64, Some(v))),
        "stream" => {
            stream.expect("no streaming API")(&input, threads, &mut stdout).map(|n| (n, None))
        }
        _ => panic!("unknown contract"),
    };
    let (elapsed, used) = (start.elapsed().as_nanos(), cpu() - cpu0);
    match result {
        Ok((n, output)) => {
            if !check {
                eprintln!("{n} {elapsed} {used}");
            } else if let Some(v) = &output {
                stdout.write_all(v).unwrap();
            }
        }
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    }
}
