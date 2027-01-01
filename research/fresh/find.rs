//! Isolate member lookahead with exactly the same interval partition and binary.
use super::{finder, gzip, PAD, STORED_AFTER};
use std::{fs, hint::black_box, time::Instant};
pub fn measure() {
    let mut data = fs::read(std::env::args().nth(1).unwrap()).unwrap();
    let body = gzip::parse_header(&data, 0).unwrap();
    let end = data.len() - 8;
    data.resize(data.len() + PAD, 0);
    let finder = finder::Searches::new(&data, body as u64 * 8, end, end, 256 << 10, STORED_AFTER);
    let starts = finder.find_chunks(1, true).unwrap().unwrap();
    assert_eq!(starts, finder.find_chunks(1, false).unwrap().unwrap());
    for pair in 0..12 {
        for t in [4, 10, 16, 20] {
            let order = pair % 2 == 0;
            for scan in [order, !order, !order, order] {
                let begin = Instant::now();
                let v = finder.find_chunks(t, black_box(scan)).unwrap().unwrap();
                let ns = begin.elapsed().as_nanos();
                assert_eq!(starts, v);
                println!("{t} {pair} {} {} {ns}", u8::from(scan), v.len() - 1);
            }
        }
    }
}
