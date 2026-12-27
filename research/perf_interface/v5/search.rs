//! Same bytes and functions, changing only the order of hot and rotated searches.
#![forbid(unsafe_code)]
#[allow(dead_code)]
mod sha256;
use std::hint::black_box;
use std::time::Instant;
use upigz_integration_candidate::{fast_bce::Decoder, lut_finder as w3};
use upigz_w5_candidate::{pad_input, repairs::repaired_finder as w5};
use upigz_w6_retained::swar_finder as w6;

fn probe(tag: &str, start: usize, end: usize, mut f: impl FnMut(usize, usize) -> Option<usize>) {
    for width in [256, 2048, 8192, 32768, 65536] {
        let group = (end - start) / width;
        if group < 3 {
            continue;
        }
        let lim = if tag.starts_with("dynamic") {
            262144
        } else {
            1 << 22
        };
        let n = group.min((lim / width).max(8));
        let steps: Vec<_> = (0..n).map(|i| start + (i * group / n) * width).collect();
        let hits: Vec<_> = steps.iter().map(|&s| f(s, s + width)).collect();
        let bytes: usize = steps
            .iter()
            .zip(&hits)
            .map(|(&s, h)| h.map(|p| p - s + 1).unwrap_or(width))
            .sum();
        let count = hits.iter().filter(|p| p.is_some()).count();
        const REPS: usize = 9;
        for batch in 0..4 {
            let rotate = matches!(batch, 0 | 3);
            let begin = Instant::now();
            let mut checksum = 0u64;
            for j in 0..(n * REPS) {
                let i = if rotate { j % n } else { j / REPS };
                let s = steps[i];
                checksum = checksum.wrapping_add(black_box(f(s, s + width)).unwrap_or(0) as u64);
            }
            let elapsed = begin.elapsed().as_nanos();
            assert_eq!(
                checksum,
                hits.iter().flatten().map(|x| *x as u64).sum::<u64>() * REPS as u64
            );
            println!(
                "{tag} {width} {} {n} {bytes} {count} {REPS} {elapsed}",
                rotate as u8
            );
        }
    }
}
fn main() {
    let arg = std::env::args().nth(1).unwrap();
    let gz = std::fs::read(arg).unwrap();
    let allowed = include!("train.rs");
    assert!(
        allowed.contains(&sha256::sha256_bytes(&gz).as_str()),
        "non-calibration search"
    );
    let buf = pad_input(&gz);
    let len = gz.len();
    let end = len - 8;
    let start =
        upigz_w5_candidate::repairs::repaired_gzip::parse_header_bounded(&gz, 0, len).unwrap();
    let mut dec = Decoder::default();
    let table = w3::global_lut16_nib();
    let table5 = w5::global_lut16_nib();
    probe("dynamic3", start, end, |a, b| {
        w3::lut_find_block_nibble(table, &mut dec, &buf, a as u64 * 8, b as u64 * 8)
            .map(|p| p as usize / 8)
    });
    probe("dynamic5", start, end, |a, b| {
        w5::lut_find_block_nibble(table5, &mut dec, &buf, a as u64 * 8, b as u64 * 8)
            .map(|p| p as usize / 8)
    });
    probe("stored3", start, end, |a, b| {
        w3::find_stored_block(&buf, a as u64 * 8, b as u64 * 8, end).map(|p| p as usize / 8)
    });
    probe("stored5", start, end, |a, b| {
        w5::find_stored_block_bounded(&buf, a as u64 * 8, b as u64 * 8, end).map(|p| p as usize / 8)
    });
    probe("stored6", start, end, |a, b| {
        w6::find_stored_block_swar(&buf, a as u64 * 8, b as u64 * 8, end).map(|p| p as usize / 8)
    });
    probe("header5", start, end, |a, b| {
        w5::scan_next_member_header(&mut dec, &buf, len, a, b)
    });
    probe("header6", start, end, |a, b| {
        w6::scan_member_header_range(&mut dec, &buf, len, a, b, None)
    });
}
