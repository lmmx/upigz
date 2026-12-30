use compete_api::isize_of;
use zune_inflate::{DeflateDecoder, DeflateOptions};

// Serial. Its streaming decoder reads raw DEFLATE and checks no CRC, so it has no verified gzip
// streaming contract. The default 1 GiB output limit is raised; nothing else is changed.
fn main() {
    compete_api::main::<Vec<u8>>(
        |v| v,
        |i, _| {
            let options = DeflateOptions::default()
                .set_limit(usize::MAX)
                .set_size_hint(isize_of(i));
            DeflateDecoder::new_with_options(i, options)
                .decode_gzip()
                .map_err(|e| format!("{:?}", e.error).into())
        },
        None,
    )
}
