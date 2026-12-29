//! One thread, old decoder against new, whole output against whole output and bounded against bounded
//! (2026-12-29-v0.1.0-release.md). Built with the repository's .cargo/config.toml and profile, and the paths
//! below pointed at harness/src and src/decode. Arguments: ROUNDS FILE...

#![allow(dead_code, unexpected_cfgs)]
#[path = "/home/user/upigz/src/decode/mod.rs"]
mod decode;
#[path = "/home/user/upigz/harness/src/fast.rs"]
mod fast;
#[path = "/home/user/upigz/harness/src/par.rs"]
mod par;
use std::io::Write;
use std::time::Instant;
struct Null(crc32fast::Hasher);
impl Write for Null {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        std::hint::black_box(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
fn body(g: &[u8]) -> usize {
    let mut p = 10;
    if g[3] & 8 != 0 {
        while g[p] != 0 {
            p += 1
        }
        p += 1
    }
    p
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let rounds: usize = a[1].parse().unwrap();
    println!(
        "{:22} {:>9} {:>9} {:>7} | {:>9} {:>9} {:>7}",
        "file", "whole old", "whole new", "ratio", "bound old", "bound new", "ratio"
    );
    for f in &a[2..] {
        let g = std::fs::read(f).unwrap();
        let n = g.len();
        let mut p = g.clone();
        p.resize(n + 64, 0);
        let bd = body(&g);
        let want = u32::from_le_bytes(g[n - 4..].try_into().unwrap());
        let wc = u32::from_le_bytes(g[n - 8..n - 4].try_into().unwrap());
        let mut z: [Vec<f64>; 4] = Default::default();
        let mut bad = [false; 4];
        for r in 0..=rounds {
            for q in 0..4 {
                let k = if r % 2 == 0 { q } else { 3 - q };
                if bad[k] {
                    continue;
                }
                let t0 = Instant::now();
                let ok = match k {
                    0 => {
                        let mut d = fast::Decoder::default();
                        let mut b = vec![0u8; want as usize + (1 << 17)];
                        let o = d.run::<u8>(&p, bd as u64 * 8, &mut b, 0, u64::MAX).unwrap();
                        let mut h = crc32fast::Hasher::new();
                        h.update(&b[..o.o]);
                        h.finalize() == wc
                    }
                    1 => {
                        let (o, _) = decode::decode_fresh(
                            &p,
                            n,
                            1,
                            if n < 2 << 20 {
                                64 << 10
                            } else if n < 6 << 20 {
                                256 << 10
                            } else {
                                1 << 20
                            },
                        )
                        .unwrap();
                        o.len() as u32 == want
                    }
                    2 => std::panic::catch_unwind(|| {
                        par::stream(&p, bd, n - 8, 1, 1 << 20, 3, Null(crc32fast::Hasher::new()))
                            .map(|s| s.crc == wc)
                            .unwrap_or(false)
                    })
                    .unwrap_or(false),
                    _ => {
                        decode::decode_stream(
                            &p,
                            n,
                            1,
                            1 << 20,
                            3,
                            Null(crc32fast::Hasher::new()),
                            &mut Default::default(),
                            false,
                        )
                        .unwrap()
                        .out_bytes as u32
                            == want
                    }
                };
                let t = t0.elapsed().as_secs_f64() * 1e3;
                if !ok {
                    bad[k] = true;
                    continue;
                }
                if r > 0 {
                    z[k].push(t)
                }
            }
        }
        let m: Vec<f64> = z
            .iter_mut()
            .map(|v| {
                if v.is_empty() {
                    return f64::NAN;
                }
                v.sort_by(f64::total_cmp);
                v[v.len() / 2]
            })
            .collect();
        println!(
            "{:22} {:9.1} {:9.1} {:7.3} | {:9.1} {:9.1} {:7.3}",
            f.rsplit('/').next().unwrap(),
            m[0],
            m[1],
            m[1] / m[0],
            m[2],
            m[3],
            m[3] / m[2]
        );
    }
}
