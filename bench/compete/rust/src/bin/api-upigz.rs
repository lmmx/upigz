use upigz::{Decoder, Input};

fn main() {
    compete_api::main(
        Input::from,
        |i, t| Ok(Decoder::new().threads(t).decode(i)?),
        Some(|i, t, w| Ok(Decoder::new().threads(t).decode_to(i, w)?)),
    )
}
