//! Two fresh callers sharing one loaded Input, including the lifetime of both live outputs.
#![forbid(unsafe_code)]
use std::fs::File;
use std::io::{ErrorKind, Read};
use std::sync::Barrier;
use upigz::{Decoder, Error, Input};

fn compare(bytes: &[u8], raw: &str) {
    let mut file = File::open(raw).unwrap();
    let mut buffer = [0u8; 65536];
    for part in bytes.chunks(buffer.len()) {
        file.read_exact(&mut buffer[..part.len()]).unwrap();
        assert!(part == &buffer[..part.len()]);
    }
    assert_eq!(file.read(&mut buffer).unwrap(), 0);
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let input = Input::open(&args[1]).unwrap();
    let t = args[2].parse::<usize>().unwrap();
    let gate = Barrier::new(2);
    let run = || {
        let mut decoder = Decoder::new().threads(t);
        gate.wait();
        let result = decoder.decode(&input);
        gate.wait();
        match &result {
            Ok(out) => {
                compare(out, &args[3]);
                "ok"
            }
            Err(Error::Io(e)) if e.kind() == ErrorKind::OutOfMemory => "oom",
            Err(e) => panic!("unexpected {e:?}"),
        }
    };
    std::thread::scope(|scope| {
        let peer = scope.spawn(run);
        let mut status = [run(), peer.join().unwrap()];
        status.sort_unstable();
        println!("{} {}", status[0], status[1]);
    });
}
