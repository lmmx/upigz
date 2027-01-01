//! Public API replay for comparison with the original bytes under an address space limit.
#![forbid(unsafe_code)]

use std::io::{self, Write};
use std::process::ExitCode;
use upigz::{Decoder, Error, Input};

fn run() -> Result<(), Error> {
    let args: Vec<_> = std::env::args().collect();
    let inp = Input::open(&args[1]).map_err(Error::Io)?;
    let threads = args[3].parse::<usize>().unwrap();
    let bytes = args[4].parse::<u64>().unwrap();
    let mut decoder = Decoder::new().threads(threads);
    match args[2].as_str() {
        "stream" => assert_eq!(decoder.decode_to(&inp, io::stdout().lock())?, bytes),
        "fresh" | "capacity" => {
            let output = decoder.decode(&inp)?;
            assert_eq!(output.len() as u64, bytes);
            if args[2] == "capacity" {
                eprintln!("capacity {}", output.capacity());
            }
            io::stdout().lock().write_all(&output).map_err(Error::Io)?;
        }
        "shared" => {
            let k = if threads == 4 { 4 } else { 2 };
            let gate = std::sync::Barrier::new(k);
            std::thread::scope(|s| {
                let mut joins = Vec::with_capacity(k);
                for _ in 0..k {
                    joins.push(s.spawn(|| {
                        let mut other = Decoder::new().threads(threads);
                        gate.wait();
                        for _ in 0..2 {
                            assert_eq!(other.decode_to(&inp, io::sink())?, bytes);
                        }
                        Ok::<(), Error>(())
                    }));
                }
                for handle in joins {
                    handle.join().unwrap()?;
                }
                Ok::<(), Error>(())
            })?;
        }
        _ => unreachable!(),
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(Error::Io(e)) => {
            eprintln!("io {:?} {e}", e.kind());
            ExitCode::FAILURE
        }
        Err(e) => panic!("{e:?}"),
    }
}
