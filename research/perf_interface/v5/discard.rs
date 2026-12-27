//! Untimed speculative parse in isolation. No allocator or decoder counters are timed.
#![forbid(unsafe_code)]
use upigz_integration_candidate::{fast_bce::Decoder, m3a::tokens as m3};
use upigz_w5_candidate::{highthread::tokens as h5, pad_input};
use upigz_w6_retained::tokens as h6;
const W: usize = 32768;

fn main() {
    let [_, path, lo, hi] = &std::env::args().collect::<Vec<_>>()[..] else { unreachable!() };
    let gz = std::fs::read(path).unwrap();
    let padded = pad_input(&gz);
    let a: u64 = lo.parse().unwrap();
    let b: u64 = hi.parse().unwrap();
    let mut phi = Box::new([0u16; W]);
    let mut tok = m3::TokenStream::default();
    let ok = m3::TokenDecoder::default().run_tokens_fused_lin_start_bce(
        &padded, a, b, &mut tok, &mut m3::RingLinear::new(m3::RewindSize::R192K), &mut phi);
    let mut words = (256..256+W as u16).collect::<Vec<u16>>();
    let m = Decoder::default().run::<u16>(&padded, a, &mut words, W, b);
    if ok.is_ok() { tok.finalize_cmds(); }
    println!("m3 {} {} {} {} {} {} {}", ok.is_ok() as usize, tok.out_len, tok.lits.len(),
        tok.cmds.len(), 0, tok.end_bitpos, tok.blocks);
    println!("m0 {} {} {}", m.is_ok() as usize, m.map_or(0, |r| r.o-W), words.len()*2);
    macro_rules! ht {
        ($lib:ident, $ring:expr, $flag:literal, $name:literal) => {{
            let mut t = $lib::TokenStream::default();
            let r = $lib::TokenDecoder::default().run_start::<$flag,true,false>(
                &padded, gz.len()-8, a, b, &mut t, &mut $ring, &mut phi);
            if r.is_ok() { t.finalize_cmds(); }
            println!("{} {} {} {} {} {} {} {}", $name, r.is_ok() as usize, t.out_len, t.lits_len,
                t.cmds.len(), t.tail_len, t.end_bitpos, t.blocks);
        }};
    }
    ht!(h5, h5::RingLinear::new(h5::RewindSize::R192K), true, "ht5");
    ht!(h5, h5::RingLinear::new(h5::RewindSize::R192K), false, "f5");
    ht!(h6, h6::RingLinear::new(), true, "ht6");
}
