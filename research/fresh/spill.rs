//! Validate constrained fresh calls with the ordinary chunk-size policy.
//! Only the parent has the reference and enough room for an extra output.
#![forbid(unsafe_code)]
use std::{
    env,
    io::{self, Write},
    process::ExitCode,
};
use upigz::{Decoder, Error, Input};

fn main() -> ExitCode {
    let path = env::args_os().nth(1).expect("file name");
    let input = match Input::open(path) {
        Ok(input) => input,
        Err(e) => {
            eprintln!("open: {e}");
            return ExitCode::from(4);
        }
    };
    match Decoder::new().threads(4).decode(&input) {
        Ok(v) => match io::stdout().lock().write_all(&v) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("publish: {e}");
                ExitCode::from(5)
            }
        },
        Err(Error::Io(e)) if e.kind() == io::ErrorKind::OutOfMemory => {
            eprintln!("decode: OutOfMemory");
            ExitCode::from(2)
        }
        Err(e) => {
            eprintln!("decode: {e}");
            ExitCode::from(3)
        }
    }
}
