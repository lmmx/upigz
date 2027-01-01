use std::{fs::File, io::Read, os::unix::fs::FileExt, sync::Mutex, time::Instant};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let f = &a[1];
    let n = File::open(f).unwrap().metadata().unwrap().len() as usize;
    let arms: [(&str, usize, usize, bool); 8] = [
        ("serial", 1, 0, false),
        ("p2-1m", 2, 1 << 20, false),
        ("p4-256k", 4, 1 << 18, false),
        ("p4-1m", 4, 1 << 20, false),
        ("p4-4m", 4, 4 << 20, false),
        ("p4-1m-bounce", 4, 1 << 20, true),
        ("p3-1m", 3, 1 << 20, false),
        ("p1-1m", 1, 1 << 20, false),
    ];
    let mut r = vec![vec![]; 8];
    let mut d = vec![vec![]; 8];
    for i in 0..15 {
        for j in 0..8 {
            let j = (i + j) % 8;
            let (_, t, c, b) = arms[j];
            let s = Instant::now();
            let mut file = File::open(f).unwrap();
            let v;
            if c == 0 {
                let mut x = Vec::new();
                x.try_reserve_exact(n + 16).unwrap();
                file.read_to_end(&mut x).unwrap();
                x.extend_from_slice(&[0; 16]);
                v = x
            } else {
                let mut x = vec![0u8; n + 16];
                {
                    let q = Mutex::new(x[..n].chunks_mut(c).enumerate());
                    let w = || {
                        let mut bb = if b { vec![0u8; 1 << 17] } else { vec![] };
                        loop {
                            let Some((k, p)) = q.lock().unwrap().next() else {
                                break;
                            };
                            if b {
                                for (m, pp) in p.chunks_mut(1 << 17).enumerate() {
                                    let l = pp.len();
                                    file.read_exact_at(&mut bb[..l], (k * c + (m << 17)) as u64)
                                        .unwrap();
                                    pp.copy_from_slice(&bb[..l]);
                                }
                            } else {
                                file.read_exact_at(p, (k * c) as u64).unwrap()
                            }
                        }
                    };
                    std::thread::scope(|sc| {
                        for _ in 1..t {
                            sc.spawn(&w);
                        }
                        w();
                    });
                }
                v = x
            }
            r[j].push(s.elapsed().as_micros());
            std::hint::black_box(&v);
            let s = Instant::now();
            drop(v);
            d[j].push(s.elapsed().as_micros());
        }
    }
    for j in 0..8 {
        r[j].sort();
        d[j].sort();
        println!(
            "{:14} read {:6} min {:6}  drop {}",
            arms[j].0, r[j][7], r[j][0], d[j][7]
        );
    }
}
