fn main() {
    compete_api::main::<Vec<u8>>(
        |v| v,
        |i, t| Ok(gzippy::decompress_with_threads(i, t)?),
        Some(|i, t, w| Ok(gzippy::decompress_to_writer_with_threads(i, w, t)?)),
    )
}
