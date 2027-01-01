use upigz::decode::{tokens::*, replay::*}; use std::time::Instant;
fn main() {
    let a: Vec<_> = std::env::args().collect(); let mode = &a[2]; let reps: usize = a[3].parse().unwrap();
    let mut b = std::fs::read(&a[1]).unwrap(); let fl = b[3]; let mut p = 10;
    for bit in [8, 16] { if fl & bit != 0 { while b[p] != 0 { p += 1; } p += 1; } }
    b.extend([0; 64]);
    let mut ring = RingLinear::try_new().unwrap();
    let mut go = |even: bool| { let mut tok = TokenStream::default(); let mut phi = Box::new([0u16; 32768]); let mut d = TokenDecoder::try_new().unwrap(); d.even = even;
        tok.lits.reserve(280 << 20); tok.cmds.reserve(40 << 20);
        for c in tok.lits.spare_capacity_mut().chunks_mut(4096) { c[0].write(0); } for c in tok.cmds.spare_capacity_mut().chunks_mut(1024) { c[0].write(0); }
        let t = Instant::now(); d.start(&b, p as u64 * 8, u64::MAX, &mut tok, &mut ring, &mut phi).unwrap(); (t.elapsed().as_nanos(), tok, phi) };
    if mode == "check" { let (_, x, f) = go(false); let (_, y, g) = go(true);
        assert!(x.lits == y.lits, "lits"); assert!(x.cmds == y.cmds, "cmds"); assert!(f == g, "phi"); assert!(x.out_len == y.out_len && x.pending_lit_run == y.pending_lit_run && x.end_bitpos == y.end_bitpos); println!("same {}", x.out_len); return; }
    if mode != "pair" { go(mode == "even"); return; }
    let mut r = vec![]; for i in 0..reps { let (x, y) = if i % 2 == 0 { let x = go(false).0; (x, go(true).0) } else { let y = go(true).0; (go(false).0, y) }; r.push((y as f64 / x as f64, x, y)); }
    r.sort_by(|a, b| a.0.total_cmp(&b.0)); println!("{} even/now {:.3} [{:.3} {:.3}] now {} ms even {} ms", a[1], r[reps / 2].0, r[0].0, r[reps - 1].0, r[reps/2].1 / 1000000, r[reps/2].2 / 1000000);
}
