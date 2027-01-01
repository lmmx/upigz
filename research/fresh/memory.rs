//! Allocation, first touch, hot mapping write and release microdiagnostic.
//! Never feeds an output, input or allocation to the decoder.
#![forbid(unsafe_code)]
use std::{env, hint::black_box, time::Instant};

fn write(v: &mut [u8], threads: usize, stride: bool, byte: u8) -> u128 {
    let start = Instant::now();
    let width = v.len().div_ceil(threads);
    std::thread::scope(|s| {
        let mut chunks = v.chunks_mut(width);
        let first = chunks.next().unwrap();
        let worker = |slice: &mut [u8]| {
            if stride {
                for p in slice.iter_mut().step_by(4096) {
                    *p = byte;
                }
            } else {
                slice.fill(byte);
            }
            black_box(slice);
        };
        for chunk in chunks {
            s.spawn(move || worker(chunk));
        }
        worker(first);
    });
    start.elapsed().as_nanos()
}

fn main() {
    let args: Vec<_> = env::args().collect();
    let n: usize = args[1].parse().unwrap();
    let threads: usize = args[2].parse().unwrap();
    let hint = args[3] == "hint";
    let stride = args[4] == "stride";
    let start = Instant::now();
    let mut v = bytemuck::allocation::try_zeroed_vec::<u8>(n + 323).unwrap();
    let alloc = start.elapsed().as_nanos();
    let begin = Instant::now();
    if hint {
        let page = 2 << 20;
        let skip = (v.as_ptr() as usize).wrapping_neg() & (page - 1);
        let full = (v.len() - skip) / page;
        kevy_madvise::advise_hugepage(v[skip..].as_ptr(), full * page);
    }
    let advise = begin.elapsed().as_nanos();
    let cold = write(&mut v[..n], threads, stride, 17);
    let warm = write(&mut v[..n], threads, false, 33);
    let repeat = write(&mut v[..n], threads, false, 48);
    // No checksum scan before release. All stores escape via black_box.
    for b in v[..n].iter().step_by(4096) {
        assert_eq!(*b, 48);
    }
    let release = Instant::now();
    drop(v);
    let free = release.elapsed().as_nanos();
    println!("{alloc} {advise} {cold} {warm} {repeat} {free}");
}
