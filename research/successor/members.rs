//! Check targeted complete gzip members across public calls with reused scratch.
#![forbid(unsafe_code)]

use std::fs;
use std::path::PathBuf;
use upigz::{Decoder, Error, Input};

fn main() {
    assert!(cfg!(debug_assertions));
    let dir = PathBuf::from(std::env::args_os().nth(1).unwrap());
    let mut decoder = Decoder::new();
    let mut calls = 0;
    for (name, valid) in [
        ("matrix", true),
        ("crc", false),
        ("history", false),
        ("long", true),
        ("size", false),
        ("trailer", false),
        ("block", false),
        ("both", true),
        ("reset", false),
        ("header", false),
        ("matrix", true),
    ] {
        let input = Input::open(dir.join(format!("{name}.gz"))).unwrap();
        let reference = valid.then(|| fs::read(dir.join(format!("{name}.raw"))).unwrap());
        for threads in [1, 4, 10, 16, 20] {
            for chunk in [0, 32_768] {
                decoder = decoder.threads(threads).chunk_size(chunk);
                for fresh in [true, false] {
                    let result = if fresh {
                        decoder.decode(&input)
                    } else {
                        let mut out = Vec::new();
                        decoder.decode_to(&input, &mut out).map(|n| {
                            assert_eq!(out.len() as u64, n);
                            out
                        })
                    };
                    let mode = if fresh { "fresh" } else { "stream" };
                    print!("{name} {threads} {chunk} {mode} ");
                    match (result, &reference) {
                        (Ok(out), Some(expected)) => {
                            assert!(out == *expected, "different output for {name}");
                            println!("ok {}", out.len());
                        }
                        (Err(Error::Invalid(why)), None) => println!("invalid {why}"),
                        (Ok(_), None) => panic!("accepted {name}"),
                        (Err(e), _) => panic!("unexpected failure for {name} {e:?}"),
                    }
                    calls += 1;
                }
            }
        }
    }
    assert_eq!(calls, 220);
}
