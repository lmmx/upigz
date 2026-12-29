//! The comparison in 2026-12-29-v0.1.0-release.md: the crate's src/decode against research/m3a_repaired at 2e34f3b.
//! Built in a crate of its own, with that one as the dependency `r6` and the path below pointed at src/decode.
//! `files F...`, `fuzz SEED CASES` (seeds 11 and 12, 2,500 cases each).

#![allow(dead_code)]
#[path = "/home/user/upigz/src/decode/mod.rs"]
mod decode;
use r6::Repairs;
struct Rng(u64);
impl Rng {
    fn n(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn b(&mut self, n: usize) -> usize {
        (self.n() % n.max(1) as u64) as usize
    }
}
fn st(s: &r6::Stats) -> [u64; 6] {
    [
        s.members as u64,
        s.stretches as u64,
        s.chunks_found as u64,
        s.chunks_kept as u64,
        s.fp_recoveries as u64,
        s.out_bytes,
    ]
}
fn sd(s: &decode::Stats) -> [u64; 6] {
    [
        s.members as u64,
        s.stretches as u64,
        s.chunks_found as u64,
        s.chunks_kept as u64,
        s.fp_recoveries as u64,
        s.out_bytes,
    ]
}
fn same(p: &[u8], n: usize, t: usize, c: usize) -> bool {
    let (mut x, mut y) = (vec![], vec![]);
    let a = r6::decode_stream(
        p,
        n,
        t,
        c,
        t + 2,
        &mut x,
        &mut Default::default(),
        Repairs::default(),
    );
    let b = decode::decode_stream(p, n, t, c, t + 2, &mut y, &mut Default::default(), false);
    match (&a, &b) {
        (Ok(s), Ok(u)) => {
            assert!(x == y);
            assert_eq!(st(s), sd(u), "stream {t} {c}");
            true
        }
        (Err(x), Err(y)) => {
            if t == 1 {
                assert_eq!(x, y)
            };
            false
        }
        _ => panic!("stream {t} {c}: {a:?} {b:?}"),
    }
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    match a[1].as_str() {
        "files" => {
            for f in &a[2..] {
                let g = std::fs::read(f).unwrap();
                let n = g.len();
                let p = r6::pad_input(&g);
                for t in [1, 2, 4, 10, 20] {
                    for c in [65536, 262144, 1 << 20] {
                        assert!(same(&p, n, t, c));
                    }
                }
                println!("{f} same");
            }
        }
        "fuzz" => {
            let mut r = Rng(a[2].parse::<u64>().unwrap() * 0x9e3779b97f4a7c15 | 1);
            let cases: usize = a[3].parse().unwrap();
            let (mut v, mut e) = (0, 0);
            for _ in 0..cases {
                let mut g = vec![];
                for _ in 0..1 + r.b(3) * r.b(2) {
                    let k = r.b(300000);
                    let kind = r.b(4);
                    let mut raw = Vec::with_capacity(k);
                    while raw.len() < k {
                        match kind {
                            0 => raw.push(r.n() as u8),
                            1 => raw.extend(r.b(5000).to_string().bytes()),
                            2 => {
                                let x = r.n() as u8;
                                for _ in 0..r.b(300) {
                                    raw.push(x)
                                }
                            }
                            _ => {
                                let l = raw.len();
                                if l > 50 && r.b(3) > 0 {
                                    let d = 1 + r.b(l.min(32768));
                                    let q = r.b(200);
                                    for i in 0..q {
                                        let x = raw[l - d + i];
                                        raw.push(x)
                                    }
                                } else {
                                    raw.push(r.n() as u8)
                                }
                            }
                        }
                    }
                    g.extend([0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3]);
                    g.extend(miniz_oxide::deflate::compress_to_vec(&raw, r.b(10) as u8));
                    g.extend(crc32fast::hash(&raw).to_le_bytes());
                    g.extend((raw.len() as u32).to_le_bytes());
                }
                if r.b(2) == 0 {
                    for _ in 0..1 + r.b(3) {
                        let i = r.b(g.len());
                        g[i] ^= 1 << r.b(8)
                    }
                }
                if r.b(4) == 0 {
                    let q = 1 + r.b(g.len());
                    g.truncate(q)
                }
                let p = r6::pad_input(&g);
                let t = [1, 2, 3, 7][r.b(4)];
                let c = [4096, 16384, 65536, 262144][r.b(4)];
                if same(&p, g.len(), t, c) {
                    v += 1
                } else {
                    e += 1
                }
            }
            println!("{v} valid {e} refused, all alike");
        }
        _ => {}
    }
}
