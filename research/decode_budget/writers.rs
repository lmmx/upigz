//! Untimed public writer contract checks on the complete, unmodified corpora.
#![forbid(unsafe_code)]

use std::io::{self, ErrorKind, Write};
use std::path::Path;
use std::thread::{current, ThreadId};
use upigz::{Decoder, Error, Input};

struct Prefix<'a> {
    bytes: &'a [u8],
    pos: usize,
    fail: Option<(usize, ErrorKind)>,
    owner: ThreadId,
    calls: usize,
    interruptions: usize,
    stopped: bool,
}

impl Write for Prefix<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        assert_eq!(self.owner, current().id());
        assert!(!self.stopped, "write after a terminal error");
        // Check even the unconsumed portion of each slice exposed to the sink.
        assert!(self.bytes[self.pos..].starts_with(bytes));
        self.calls += 1;
        if self.calls % 17 == 0 {
            self.interruptions += 1;
            return Err(ErrorKind::Interrupted.into());
        }
        let mut n = bytes.len().min(65521);
        if let Some((stop, kind)) = self.fail {
            n = n.min(stop - self.pos);
            if self.pos == stop {
                self.stopped = true;
                return if kind == ErrorKind::WriteZero {
                    Ok(0)
                } else {
                    Err(io::Error::new(kind, "stopped at requested byte"))
                };
            }
        }
        self.pos += n;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        panic!("decode_to must leave flushing to its caller");
    }
}

fn probe(dec: &mut Decoder, gz: &Input, raw: &[u8], fail: Option<(usize, ErrorKind)>) {
    let mut w = Prefix {
        bytes: raw,
        pos: 0,
        fail,
        owner: current().id(),
        calls: 0,
        interruptions: 0,
        stopped: false,
    };
    let result = dec.decode_to(gz, &mut w);
    match (fail, result) {
        (None, Ok(n)) => {
            assert_eq!(n as usize, raw.len());
            assert_eq!(w.pos, raw.len());
            assert!(!w.stopped && w.interruptions > 0);
        }
        (Some((at, kind)), Err(Error::Io(e))) => {
            assert_eq!(e.kind(), kind);
            if kind != ErrorKind::WriteZero {
                assert_eq!(e.to_string(), "stopped at requested byte");
            }
            assert_eq!(w.pos, at);
            assert!(w.stopped);
        }
        other => panic!("unexpected outcome {other:?}"),
    }
}

fn main() {
    let root = std::env::args().nth(1).unwrap();
    let root = Path::new(&root);
    println!("corpus,threads,offset,expected,exact_prefix,error_propagated,recovery_bytes");
    for name in ["wd-256", "silesia"] {
        let gz = Input::open(root.join(format!("{name}.gz"))).unwrap();
        let raw = std::fs::read(root.join(format!("{name}.raw"))).unwrap();
        assert_eq!(
            raw.len(),
            if name == "wd-256" {
                268385295
            } else {
                211957760
            }
        );
        for t in [4, 10, 20] {
            let mut dec = Decoder::new().threads(t);
            for (at, kind) in [
                (0, ErrorKind::BrokenPipe),
                (32_767, ErrorKind::WriteZero),
                (32_768, ErrorKind::BrokenPipe),
                (262_145, ErrorKind::WriteZero),
                (raw.len() / 2, ErrorKind::BrokenPipe),
                (raw.len() - 1, ErrorKind::WriteZero),
            ] {
                probe(&mut dec, &gz, &raw, Some((at, kind)));
                probe(&mut dec, &gz, &raw, None);
                println!("{name},{t},{at},{kind:?},true,true,{}", raw.len());
            }
        }
    }
}
