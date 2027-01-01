//! Price independent storage operations. No decoder, scratch, or recipe-specific data.
#![forbid(unsafe_code)]
use std::{hint::black_box, thread, time::Instant};

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let n: usize = args[1].parse().unwrap();
    let threads: usize = args[2].parse().unwrap();
    let n = n << 20;
    let start = Instant::now();
    let mut buf = black_box(vec![0u8; n]);
    let alloc = start.elapsed().as_nanos();
    let mut run = |mode: usize| {
        let t = Instant::now();
        thread::scope(|scope| {
            for part in buf.chunks_mut(n.div_ceil(threads)) {
                scope.spawn(move || {
                    if mode == 0 {
                        for p in part.chunks_mut(4096) {
                            p[0] = 1;
                        }
                    } else if mode == 1 {
                        part.fill(0);
                    } else {
                        for dest in part.chunks_mut(65536) {
                            // Copy a hot 64 KiB source like a hot literal run.
                            dest.copy_from_slice(&black_box(&[7u8; 65536])[..dest.len()]);
                        }
                    }
                    black_box(part);
                });
            }
        });
        t.elapsed().as_nanos()
    };
    let first = run(0);
    let again = run(0);
    let zero = run(1);
    let copy = run(2);
    let t = Instant::now();
    drop(buf);
    let free = t.elapsed().as_nanos();
    println!("{n} {threads} {alloc} {first} {again} {zero} {copy} {free}");
}
