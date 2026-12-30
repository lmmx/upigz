// Serial, whole-output only. The proofs fix its output limit at 1 GiB.
fn main() {
    compete_api::main::<Vec<u8>>(
        |v| v,
        |i, _| {
            djinn_gzip::spec::decompress(i).ok_or_else(|| "not a gzip member, or over 1 GiB".into())
        },
        None,
    )
}
