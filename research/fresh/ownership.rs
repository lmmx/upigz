//! Standalone cross-build oracle. Compile against each measured rlib.
#![forbid(unsafe_code)]
use std::{env, fs};
use upigz::{Decoder, Error, Input};

fn main() {
    let args: Vec<_> = env::args().collect();
    let gz = fs::read(&args[1]).unwrap();
    let raw = fs::read(&args[2]).unwrap();
    let n = gz.len();
    let mut d = Decoder::new().chunk_size(128 << 10);
    let mut retained = Vec::new();
    let mut cases = vec![("ok", gz.clone(), 1)];
    for (what, at) in [("magic", 0), ("flags", 3), ("crc", n - 8), ("size", n - 4)] {
        let mut damaged = gz.clone();
        damaged[at] ^= 0x80;
        cases.push((what, damaged, 0));
    }
    for size in [0, 1, 6 << 20, 1 << 29, u32::MAX] {
        let mut damaged = gz.clone();
        damaged[n - 4..].copy_from_slice(&size.to_le_bytes());
        cases.push(("hint", damaged, 0));
    }
    cases.push(("cut", gz[..n - 7].to_vec(), 0));
    cases.push(("cut at body", gz[..n / 2].to_vec(), 0));
    let mut extra = gz.clone();
    extra.extend_from_slice(&[0; 12]);
    cases.push(("trailing", extra, 0));
    cases.push(("concat", [&gz[..], &gz[..]].concat(), 2));
    let mut bad = [&gz[..], &gz[..]].concat();
    bad[2 * n - 8] ^= 1;
    cases.push(("second crc", bad, 0));
    cases.push(("reuse", gz, 1));
    let mut count = 0;
    for t in [2, 4, 10, 16, 20] {
        d = d.threads(t);
        for (index, (label, bytes, copies)) in cases.iter().enumerate() {
            let input = Input::from(bytes.as_slice());
            let expected = raw.repeat(*copies);
            match d.decode(&input) {
                Ok(mut v) => {
                    assert_ne!(*copies, 0);
                    assert_eq!(v.len(), expected.len());
                    assert!(v == expected);
                    // Keep one previous return alive and mutable across calls.
                    if !retained.is_empty() {
                        assert_ne!(v.as_ptr(), retained.as_ptr());
                        assert!(retained[1..] == raw[1..]);
                        assert_eq!(retained[0], !raw[0]);
                    }
                    println!("{t} {index} {label} exact {}", v.len());
                    if *copies == 1 {
                        v[0] = !v[0];
                        retained = v;
                    }
                }
                Err(Error::Invalid(msg)) => {
                    assert_eq!(*copies, 0);
                    println!("{t} {index} {label} invalid {msg}");
                }
                Err(e) => panic!("{e}"),
            }
            assert_eq!(input.as_bytes(), bytes);
            let mut sink = Vec::new();
            match d.decode_to(&input, &mut sink) {
                Ok(len) => {
                    assert_ne!(*copies, 0);
                    assert_eq!(len as usize, expected.len());
                    assert!(sink == expected);
                    println!("stream exact {len}");
                }
                Err(Error::Invalid(msg)) => {
                    assert_eq!(*copies, 0);
                    println!("stream invalid {msg}");
                }
                Err(e) => panic!("{e}"),
            }
            count += 1;
        }
    }
    drop(d);
    assert!(retained[1..] == raw[1..]);
    assert_eq!(retained[0], !raw[0]);
    println!("passed {count} fresh and {count} stream");
}
