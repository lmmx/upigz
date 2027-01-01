//! Keep several whole outputs alive across subsequent calls and grow them
//! after destroying the originating decoder. This is not a timing harness.
#![forbid(unsafe_code)]
use std::{env, fs, path::Path};
use upigz::{Decoder, Input};

fn memory() -> (usize, usize, usize) {
    let status = fs::read_to_string("/proc/self/status").unwrap();
    let rollup = fs::read_to_string("/proc/self/smaps_rollup").unwrap();
    let field = |text: &str, k: &str| -> usize {
        text.lines()
            .find_map(|s| s.strip_prefix(k))
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
            .parse()
            .unwrap()
    };
    (
        field(&rollup, "Rss:"),
        field(&rollup, "AnonHugePages:"),
        field(&status, "VmHWM:"),
    )
}

fn main() {
    let args: Vec<_> = env::args().collect();
    let dir = Path::new(&args[1]);
    let inputs =
        ["wd-256", "silesia"].map(|name| Input::open(dir.join(format!("{name}.gz"))).unwrap());
    let refs = ["wd-256", "silesia"].map(|name| fs::read(dir.join(format!("{name}.raw"))).unwrap());
    let mut d = Decoder::new();
    let mut kept: Vec<(usize, Vec<u8>)> = Vec::new();
    for (round, t) in [20, 16, 10, 2].into_iter().enumerate() {
        let k = round % 2;
        d = d.threads(t);
        let mut v = d.decode(&inputs[k]).unwrap();
        assert!(v == refs[k]);
        assert_eq!(v.capacity(), refs[k].len() + 323);
        for (other, prior) in &kept {
            let a = prior.as_ptr() as usize;
            let b = v.as_ptr() as usize;
            assert!(a + prior.capacity() <= b || b + v.capacity() <= a);
            assert_eq!(prior[0], !refs[*other][0]);
            assert!(prior[1..] == refs[*other][1..]);
        }
        v[0] ^= 255;
        kept.push((k, v));
        let (rss, thp, hwm) = memory();
        println!("held {} {rss} {thp} {hwm}", kept.len());
    }
    drop(d);
    drop(inputs);
    for (k, mut v) in kept.into_iter().rev() {
        v[0] ^= 255;
        v.try_reserve_exact(65536).unwrap();
        v.extend_from_slice(&refs[k][..65536]);
        assert!(v[..refs[k].len()] == refs[k]);
        assert!(v[refs[k].len()..] == refs[k][..65536]);
        drop(v);
        let (rss, thp, hwm) = memory();
        println!("freed {k} {rss} {thp} {hwm}");
    }
}
