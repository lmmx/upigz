//! Use a real, independently readable gzip stream to probe the reservation with both callers.
#![forbid(unsafe_code)]
use std::io::ErrorKind;
use upigz::{Decoder, Error, Input};

fn call(input: &Input, threads: usize, stream: bool) -> String {
    let mut decoder = Decoder::new().threads(threads).chunk_size(32 << 10);
    let result = if stream {
        let mut v = Vec::new();
        decoder.decode_to(input, &mut v).map(|n| {
            assert_eq!(n as usize, v.len());
            v
        })
    } else {
        decoder.decode(input)
    };
    let expected = 2 + 5 * 65212;
    match result {
        Ok(out) => {
            assert_eq!(out.len(), expected);
            assert_eq!(&out[..2], &[1, 1]);
            assert!(out == std::fs::read("test.raw").unwrap());
            format!("ok({})", out.len())
        }
        Err(Error::Io(e)) if e.kind() == ErrorKind::OutOfMemory => "oom".to_string(),
        Err(e) => panic!("unexpected {e:?}"),
    }
}

fn main() {
    let input = Input::open(std::env::args_os().nth(1).unwrap()).unwrap();
    for t in [1, 4, 10, 16, 20] {
        println!("{t} {} {}", call(&input, t, true), call(&input, t, false));
    }
}
