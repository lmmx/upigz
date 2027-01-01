//! Branch outcomes in order, through a fixed TAGE predictor and through two-bit counters. Research only.
use std::cell::RefCell;
pub const NAMES: [&str; 24] = ["literal 1","literal 2","literal 3","long or special code","long code is a literal","distance has a long code","refill before distance","refill, long distance","copy: distance >= 16","copy: another 64","copy: distance >= 8","copy: another 8","copy: distance 1","copy: another 1","literal run too long","ring is full","header: a length","header: repeat","header: short zeros","three literals at once","two literals at once","match first","spare1","spare2"];
const H: [u32; 8] = [4, 7, 11, 18, 30, 49, 80, 128];
const B: u32 = 11;
#[derive(Clone, Copy, Default)]
struct E { tag: u16, ctr: i8, u: u8 }
pub struct Sim { base: [i8; 32], t: Vec<Vec<E>>, h: u128, two: [u8; 32], pub n: [u64; 32], pub taken: [u64; 32], pub miss: [u64; 32], pub miss2: [u64; 32], tick: u32, seed: u32 }
impl Sim {
    pub fn new() -> Self { Sim { base: [0; 32], t: vec![vec![E::default(); 1 << B]; 8], h: 0, two: [1; 32], n: [0; 32], taken: [0; 32], miss: [0; 32], miss2: [0; 32], tick: 0, seed: 1 } }
    pub fn br(&mut self, s: usize, c: bool) {
        self.n[s] += 1; self.taken[s] += c as u64;
        if (self.two[s] >= 2) != c { self.miss2[s] += 1; }
        self.two[s] = if c { (self.two[s] + 1).min(3) } else { self.two[s].saturating_sub(1) };
        let mut ix = [0usize; 8]; let mut tg = [0u16; 8];
        let (mut hit, mut alt) = (8usize, 8usize);
        for i in 0..8 {
            let m = if H[i] == 128 { self.h } else { self.h & ((1u128 << H[i]) - 1) };
            let x = ((m as u64) ^ (s as u64) << 57 ^ (i as u64) << 50).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ ((m >> 64) as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
            let x = (x ^ x >> 31).wrapping_mul(0xD6E8_FEB8_6659_FD93); let x = x ^ x >> 32;
            ix[i] = (x & ((1 << B) - 1)) as usize; tg[i] = (x >> 20) as u16 & 0xfff | 0x1000;
            if self.t[i][ix[i]].tag == tg[i] { alt = hit; hit = i; }
        }
        let basep = self.base[s] >= 0;
        let altp = if alt < 8 { self.t[alt][ix[alt]].ctr >= 0 } else { basep };
        let p = if hit < 8 { let e = self.t[hit][ix[hit]]; if e.u == 0 && (e.ctr == 0 || e.ctr == -1) { altp } else { e.ctr >= 0 } } else { basep };
        if p != c { self.miss[s] += 1; }
        if hit < 8 {
            let e = &mut self.t[hit][ix[hit]]; let own = e.ctr >= 0;
            if own != altp { if own == c { e.u = (e.u + 1).min(3) } else { e.u = e.u.saturating_sub(1) } }
            e.ctr = if c { (e.ctr + 1).min(3) } else { (e.ctr - 1).max(-4) };
        } else { self.base[s] = if c { (self.base[s] + 1).min(1) } else { (self.base[s] - 1).max(-2) }; }
        if p != c && hit != 7 {
            let from = if hit == 8 { 0 } else { hit + 1 };
            self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let from = if self.seed >> 31 == 1 && from < 7 { from + 1 } else { from };
            let mut done = false;
            for i in from..8 { let e = &mut self.t[i][ix[i]]; if e.u == 0 { *e = E { tag: tg[i], ctr: if c { 0 } else { -1 }, u: 0 }; done = true; break; } }
            if !done { for i in from..8 { self.t[i][ix[i]].u -= 1.min(self.t[i][ix[i]].u); } }
        }
        self.tick += 1; if self.tick == 1 << 19 { self.tick = 0; for t in &mut self.t { for e in t { e.u >>= 1; } } }
        self.h = self.h << 1 | c as u128;
    }
}
pub struct All { pub sims: Vec<Sim>, pub turns: u64, pub runs: [u64; 8] }
thread_local! { pub static A: RefCell<All> = RefCell::new(All { sims: (0..4).map(|_| Sim::new()).collect(), turns: 0, runs: [0; 8] }); }
/// A branch of the decoder as it is, in every design that keeps it
pub fn br(s: usize, c: bool) -> bool { A.with(|a| for m in &mut a.borrow_mut().sims { m.br(s, c) }); c }
/// One of the three literal tests: only the decoder as it is makes them (design 0)
pub fn lit(s: usize, c: bool) -> bool { A.with(|a| a.borrow_mut().sims[0].br(s, c)); c }
/// A turn's leading literals, up to 3, and the tests the other designs make in their place
pub fn turn(n: usize) { A.with(|a| { let mut a = a.borrow_mut(); a.turns += 1; a.runs[n] += 1;
    a.sims[1].br(19, n == 3);                                   // C12: all three at once
    a.sims[2].br(0, n >= 1); if n >= 1 { a.sims[2].br(19, n == 3); }   // the last two at once
    a.sims[3].br(20, n >= 2); if n >= 2 { a.sims[3].br(2, n == 3); }   // the first two at once
}) }
