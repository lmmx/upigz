// Standalone API caller linked against either released upigz 0.1.2 or the 0.1.3 candidate.
// One call per process: Input::open and Decoder construction are outside the clock; for `fresh`,
// both `call_ns` (decode only) and `drop_ns` (decode + drop(Vec<u8>)) are reported.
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
    let (n, call_ns, drop_ns) = match args[3].as_str() {
        "fresh" => {
            let start = (!check).then(Instant::now);
            let output = decoder.decode(&input).unwrap();
            let call_elapsed = start.map(|s| s.elapsed());
            let len = output.len() as u64;
            if check {
                stdout.write_all(&output).unwrap();
            }
            drop(output);
            let drop_elapsed = start.map(|s| s.elapsed());
            (
                len,
                call_elapsed.map(|d| d.as_nanos()),
                drop_elapsed.map(|d| d.as_nanos()),
            )
        }
        "stream" => {
            let start = (!check).then(Instant::now);
            let n = decoder.decode_to(&input, &mut stdout).unwrap();
            let elapsed = start.map(|s| s.elapsed().as_nanos());
            (n, elapsed, elapsed)
        }
        _ => panic!("unknown contract"),
    };
    stdout.flush().unwrap();
    if !check {
        eprintln!("{} {} {}", n, call_ns.unwrap(), drop_ns.unwrap());
    }
}
