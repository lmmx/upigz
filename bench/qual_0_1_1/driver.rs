// Standalone API caller linked against either released upigz 0.1.0 or the 0.1.1 candidate.
// One call per process: Input::open and Decoder construction are outside the clock; output
// release and process teardown are outside the clock.
#![forbid(unsafe_code)]
use std::io::{self, Write};
use std::time::Instant;
use upigz::{Decoder, Input};

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let input = Input::open(&args[1]).unwrap();
    let mut decoder = Decoder::new().threads(args[2].parse().unwrap());
    let mut stdout = io::stdout().lock();
    let check = args[4] == "check";
    let (n, elapsed) = match args[3].as_str() {
        "fresh" => {
            let start = (!check).then(Instant::now);
            let output = decoder.decode(&input).unwrap();
            let elapsed = start.map(|s| s.elapsed());
            if check {
                stdout.write_all(&output).unwrap();
            }
            (output.len() as u64, elapsed)
        }
        "stream" => {
            let start = (!check).then(Instant::now);
            let n = decoder.decode_to(&input, &mut stdout).unwrap();
            (n, start.map(|s| s.elapsed()))
        }
        _ => panic!("unknown contract"),
    };
    stdout.flush().unwrap();
    if !check {
        eprintln!("{} {}", n, elapsed.unwrap().as_nanos());
    }
}
