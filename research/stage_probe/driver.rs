// Same caller and flush boundary as bench/scaling/driver.rs.
#![forbid(unsafe_code)]
use std::io::{self, Write};
use upigz::{Decoder, Input};

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let input = Input::open(&args[1]).unwrap();
    let mut decoder = Decoder::new().threads(args[2].parse().unwrap());
    let mut stdout = io::stdout().lock();
    match args[3].as_str() {
        "fresh" => {
            let output = stage_probe::call(|| decoder.decode(&input).unwrap(), |v| v.len() as u64);
            if args[4] == "check" {
                stdout.write_all(&output).unwrap();
            }
        }
        "stream" => {
            stage_probe::call(|| decoder.decode_to(&input, &mut stdout).unwrap(), |n| *n);
        }
        _ => panic!("unknown measurement"),
    }
    stdout.flush().unwrap();
}
