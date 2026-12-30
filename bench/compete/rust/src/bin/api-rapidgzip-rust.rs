use compete_api::{isize_of, Outcome};
use rapidgzip_core::Decoder;

fn decoder(threads: usize) -> Outcome<Decoder> {
    Ok(Decoder::builder().decoder_threads(threads).build()?)
}

// Its API writes to a caller's `Write`, so a fresh output is a vector of the trailer's length.
fn main() {
    compete_api::main::<Vec<u8>>(
        |v| v,
        |i, t| {
            let mut out = Vec::with_capacity(isize_of(i));
            decoder(t)?.decode(i, &mut out)?;
            Ok(out)
        },
        Some(|i, t, w| Ok(decoder(t)?.decode(i, w)?.decompressed_bytes)),
    )
}
