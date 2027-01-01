#![forbid(unsafe_code)]
use std::io::{self, Write};
use std::time::Instant;
use upigz::{Decoder, Input};

fn main() {
    let a: Vec<_> = std::env::args().collect();
    let input = Input::open(&a[1]).unwrap();
    let mut d = Decoder::new().threads(a[2].parse().unwrap());
    let mut out = io::stdout().lock();
    let start = Instant::now();
    let (n, elapsed) = match a[3].as_str() {
        "fresh" => {
            let v = d.decode(&input).unwrap();
            let dt = start.elapsed();
            if a.len() > 4 {
                out.write_all(&v).unwrap();
            }
            (std::hint::black_box(v).len() as u64, dt)
        }
        "stream" => {
            let n = d.decode_to(&input, &mut out).unwrap();
            (n, start.elapsed())
        }
        _ => panic!(),
    };
    eprintln!("{n} {}", elapsed.as_nanos());
}
