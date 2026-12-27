//! Single member scan. Interleave independent file patterns. Exclude all setup.
#![forbid(unsafe_code)]
#[allow(dead_code)]
mod sha256;
use std::hint::black_box;
use std::sync::atomic::AtomicUsize;
use std::time::Instant;
use upigz_integration_candidate::fast_bce::Decoder;
use upigz_w5_candidate::{
    pad_input,
    repairs::{repaired_finder::scan_next_member_header, repaired_gzip::parse_header_bounded},
};
use upigz_w6_retained::swar_finder::scan_member_header_range;

fn main() {
    let allowed = include!("train.rs");
    let inputs: Vec<_> = std::env::args()
        .skip(1)
        .map(|f| {
            let gz = std::fs::read(f).unwrap();
            assert!(allowed.contains(&sha256::sha256_bytes(&gz).as_str()));
            let start = parse_header_bounded(&gz, 0, gz.len()).unwrap() + 8;
            (pad_input(&gz), gz.len(), start)
        })
        .collect();
    let n = inputs.len();
    assert_eq!(n, allowed.len());
    let mut dec = Decoder::default();
    for i in 0..11 {
        for j in 0..n {
            let k = (j + 3 * i) % n;
            let (ref buf, len, start) = inputs[k];
            for b in 0..3 {
                let which = (b + i + j) % 3;
                let end = AtomicUsize::new(usize::MAX);
                let best = if which == 2 { Some(&end) } else { None };
                let begin = Instant::now();
                let res = match which {
                    0 => scan_next_member_header(&mut dec, buf, len, start, len),
                    _ => scan_member_header_range(&mut dec, buf, len, start, len, best),
                };
                assert_eq!(black_box(res), None);
                let ns = begin.elapsed().as_nanos();
                println!("{i} {k} {which} {start} {} {ns}", len - 18 - start);
            }
        }
    }
}
