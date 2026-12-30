// Standalone API caller linked against either released upigz 0.1.1 or the 0.1.2 candidate.
// One call per process: Input::open and Decoder construction are outside the clock; output
// release and process teardown are outside the clock.
#![forbid(unsafe_code)]
use std::io::{self, Write};
use std::time::Instant;
use upigz::{Decoder, Input};

struct CountingSink<W> {
    inner: W,
    writes: u64,
}

impl<W: Write> Write for CountingSink<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.writes += 1;
        self.inner.write(buf)
    }

    fn write_all(&mut self, buf: &[u8]) -> io::Result<()> {
        self.writes += 1;
        self.inner.write_all(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let input = Input::open(&args[1]).unwrap();
    let mut decoder = Decoder::new().threads(args[2].parse().unwrap());
    let mut stdout = io::stdout().lock();
    let mode = args[4].as_str();
    let check = mode == "check" || mode == "check-writes";
    let (n, elapsed, writes) = match args[3].as_str() {
        "fresh" => {
            let start = (!check).then(Instant::now);
            let output = decoder.decode(&input).unwrap();
            let elapsed = start.map(|s| s.elapsed());
            if check {
                stdout.write_all(&output).unwrap();
            }
            (output.len() as u64, elapsed, None)
        }
        "stream" => {
            if mode == "check-writes" {
                let mut sink = CountingSink {
                    inner: &mut stdout,
                    writes: 0,
                };
                let n = decoder.decode_to(&input, &mut sink).unwrap();
                (n, None, Some(sink.writes))
            } else {
                let start = (!check).then(Instant::now);
                let n = decoder.decode_to(&input, &mut stdout).unwrap();
                (n, start.map(|s| s.elapsed()), None)
            }
        }
        _ => panic!("unknown contract"),
    };
    stdout.flush().unwrap();
    if let Some(w) = writes {
        eprintln!("{} {}", n, w);
    } else if !check {
        eprintln!("{} {}", n, elapsed.unwrap().as_nanos());
    }
}
