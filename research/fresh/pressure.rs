//! Isolate decoder errors from thread-start aborts. Successful outputs
//! are compared externally, outside the constrained address space.
#![forbid(unsafe_code)]
use std::{
    env,
    io::{self, Write},
    process::ExitCode,
};
use upigz::{Decoder, Error, Input};
fn decode() -> Result<(), Error> {
    let args: Vec<_> = env::args().collect();
    let input = Input::open(&args[1]).map_err(Error::Io)?;
    let mut d = Decoder::new()
        .threads(args[2].parse().unwrap())
        .chunk_size(128 << 10);
    let mut out = io::stdout().lock();
    if args[3] == "fresh" {
        let v = d.decode(&input)?;
        out.write_all(&v).map_err(Error::Io)?;
    } else {
        d.decode_to(&input, &mut out)?;
    }
    Ok(())
}
fn main() -> ExitCode {
    match decode() {
        Ok(()) => ExitCode::SUCCESS,
        Err(Error::Io(e)) if e.kind() == io::ErrorKind::OutOfMemory => ExitCode::from(2),
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(3)
        }
    }
}
