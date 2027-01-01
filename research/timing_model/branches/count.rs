use upigz::decode::{sim, tokens::*, replay::*};
fn main() {
    let f = std::env::args().nth(1).unwrap();
    let mut b = std::fs::read(&f).unwrap();
    let fl = b[3]; let mut p = 10;
    if fl & 4 != 0 { p += 2 + b[p] as usize + 256 * b[p + 1] as usize; }
    for bit in [8, 16] { if fl & bit != 0 { while b[p] != 0 { p += 1; } p += 1; } }
    b.extend([0; 16]);
    let mut tok = TokenStream::default(); let mut ring = RingLinear::try_new().unwrap(); let mut phi = Box::new([0u16; 32768]);
    TokenDecoder::try_new().unwrap().start(&b, p as u64 * 8, u64::MAX, &mut tok, &mut ring, &mut phi).unwrap();
    sim::A.with(|a| { let a = a.borrow();
        println!("{{\"out\":{},\"finished\":{},\"lits\":{},\"cmds\":{},\"blocks\":{},\"turns\":{},\"runs\":{:?},\"sims\":[", tok.out_len, tok.finished, tok.lits.len(), tok.cmds.len(), tok.blocks, a.turns, &a.runs[..4]);
        for (i, s) in a.sims.iter().enumerate() { println!("{}{{\"n\":{:?},\"taken\":{:?},\"miss\":{:?},\"miss2\":{:?}}}", if i > 0 { "," } else { "" }, &s.n[..24], &s.taken[..24], &s.miss[..24], &s.miss2[..24]); }
        println!("],\"names\":{:?}}}", sim::NAMES); });
}
