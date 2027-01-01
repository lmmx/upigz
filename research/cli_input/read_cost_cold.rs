use std::{
    fs::File, io::Read, os::unix::fs::FileExt, process::Command, sync::Mutex, time::Instant,
};
fn main() {
    let f = std::env::args().nth(1).unwrap();
    let n = File::open(&f).unwrap().metadata().unwrap().len() as usize;
    for (name, t, c) in [
        ("serial", 1, 0usize),
        ("4t-1m", 4, 1 << 20),
        ("4t-4m", 4, 4 << 20),
        ("4t-256k", 4, 1 << 18),
        ("4t-1m-serial64k", 4, 1 << 20),
    ] {
        let mut r = vec![];
        for _ in 0..9 {
            Command::new("python3")
                .args([
                    "-c",
                    &format!("import os;fd=os.open('{f}',0);os.posix_fadvise(fd,0,0,4)"),
                ])
                .status()
                .unwrap();
            let mut file = File::open(&f).unwrap();
            let s = Instant::now();
            if c == 0 {
                let mut x = Vec::with_capacity(n + 16);
                file.read_to_end(&mut x).unwrap();
                std::hint::black_box(&x);
            } else {
                let mut x = vec![0u8; n + 16];
                let q = Mutex::new(x[..n].chunks_mut(c).enumerate());
                let w = || loop {
                    let Some((k, p)) = q.lock().unwrap().next() else {
                        break;
                    };
                    if name.ends_with("64k") {
                        for (j, pp) in p.chunks_mut(65536).enumerate() {
                            file.read_exact_at(pp, (k * c + j * 65536) as u64).unwrap()
                        }
                    } else {
                        file.read_exact_at(p, (k * c) as u64).unwrap()
                    }
                };
                std::thread::scope(|sc| {
                    for _ in 1..t {
                        sc.spawn(&w);
                    }
                    w();
                });
            }
            r.push(s.elapsed().as_micros())
        }
        r.sort();
        println!("{name:16} {} (min {})", r[4], r[0]);
    }
}
