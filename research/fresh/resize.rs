//! Trace movement and peak memory during growth, with no changes to decoding.
#![forbid(unsafe_code)]
use std::{
    env, fs,
    io::{self, Write},
};
use upigz::{Decoder, Input};
fn status(tag: &str, v: &Vec<u8>) {
    let proc = fs::read_to_string("/proc/self/status").unwrap();
    let kib = |k: &str| {
        proc.lines()
            .find_map(|s| s.strip_prefix(k))
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
            .parse::<usize>()
            .unwrap()
    };
    println!(
        "{tag} {} {} {} {} {}",
        v.len(),
        v.capacity(),
        kib("VmSize:"),
        kib("VmRSS:"),
        kib("VmHWM:")
    );
}
fn main() {
    let a: Vec<_> = env::args().collect();
    let input = Input::open(&a[1]).unwrap();
    let mut decoder = Decoder::new().threads(4);
    let mut v = decoder.decode(&input).unwrap();
    drop(decoder);
    drop(input);
    status("decoded", &v);
    if a[2] == "grow" {
        io::stdout().flush().unwrap();
        let mut line = String::new();
        io::stdin().read_line(&mut line).unwrap();
        let old = v.as_ptr() as usize;
        let result = v.try_reserve_exact(65536);
        status(
            if result.is_err() {
                "refused"
            } else if old == v.as_ptr() as usize {
                "same"
            } else {
                "moved"
            },
            &v,
        );
    }
    io::stdout().lock().write_all(&v).unwrap();
}
