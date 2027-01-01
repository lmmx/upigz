//! Untimed observation of live output pages. Keep the Vec and decoder alive.
#![forbid(unsafe_code)]
use std::{env, fs, hint::black_box};
use upigz::{Decoder, Input};
fn main() {
    let a: Vec<_> = env::args().collect();
    let input = Input::open(&a[1]).unwrap();
    let mut d = Decoder::new().threads(a[2].parse().unwrap());
    let out = d.decode(&input).unwrap();
    let addr = out.as_ptr() as usize;
    let end = addr + out.len();
    let mut in_range = false;
    let mut huge = 0_usize;
    let mut rss = 0_usize;
    let mut advised = 0;
    for line in fs::read_to_string("/proc/self/smaps").unwrap().lines() {
        let mut words = line.split_whitespace();
        let Some(key) = words.next() else { continue };
        if let Some((l, r)) = key.split_once('-') {
            let low = usize::from_str_radix(l, 16).unwrap();
            let high = usize::from_str_radix(r, 16).unwrap();
            in_range = low < end && high > addr;
        } else if in_range {
            match key {
                "Rss:" => rss += words.next().unwrap().parse::<usize>().unwrap(),
                "AnonHugePages:" => huge += words.next().unwrap().parse::<usize>().unwrap(),
                "VmFlags:" => advised += usize::from(words.any(|s| s == "hg")),
                _ => {}
            }
        }
    }
    let page = 2 << 20;
    let whole = (addr + out.capacity()) / page - addr.div_ceil(page);
    assert!(rss >= out.len() / 1024);
    assert_eq!(out, fs::read(&a[3]).unwrap());
    println!(
        "{} {} {} {} {} {}",
        out.len(),
        out.capacity(),
        whole,
        rss,
        huge,
        advised
    );
    black_box((d, out));
}
