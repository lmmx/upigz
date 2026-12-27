//! Disjoint extra services: M1 controls, W5 fresh direct, warm Vec refill and CRC combine.
//! Also count M0 marker groups at their exact eight-word resolution.
#![forbid(unsafe_code)]
#[allow(dead_code)]
mod sha256;
use std::hint::black_box;
use std::time::Instant;
use upigz_integration_candidate::{
    fast_bce,
    m1::{
        m1_lin::{Pass2Decoder, WinState},
        tokens::{RingLinear, TokenDecoder},
    },
};
use upigz_w5_candidate::{lowthread::direct_1t::DirectDecoder, pad_input};

fn timed<T>(id: usize, k: &str, reps: usize, mut f: impl FnMut() -> T) -> T {
    if reps == 0 {
        return f();
    }
    let start = Instant::now();
    let mut value = black_box(f());
    let loops = (150000 / start.elapsed().as_nanos().max(1)).clamp(1, 2048);
    let mut data = vec![];
    black_box(f());
    for _ in 0..reps {
        let s = Instant::now();
        for _ in 0..loops {
            value = black_box(f());
        }
        data.push(s.elapsed().as_nanos());
    }
    print!("ns {id} {k} {loops}");
    for v in data {
        print!(" {v}");
    }
    println!();
    value
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let [_, file, descriptor, reps] = args.as_slice() else {
        panic!("FILE CHUNKS REPS")
    };
    let raw = std::fs::read(file).unwrap();
    let reps: usize = reps.parse().unwrap();
    if reps > 0 {
        let allowed = include!("train.rs");
        assert!(
            allowed.contains(&sha256::sha256_bytes(&raw).as_str()),
            "refuse timing outside calibration"
        );
    }
    let data = pad_input(&raw);
    let mut win = Box::<WinState>::default();
    let mut next = Box::<WinState>::default();
    let mut hash = sha256::Sha256::new();
    let mut once = true;
    for (id, line) in std::fs::read_to_string(descriptor)
        .unwrap()
        .lines()
        .enumerate()
    {
        let a: Vec<u64> = line
            .split_whitespace()
            .map(|s| s.parse().unwrap())
            .collect();
        let (start, end, len) = (a[0], a[1], a[2] as usize);
        let mut words: Vec<_> = (256u16..256 + 32768u16).collect();
        let r = fast_bce::Decoder::default()
            .run::<u16>(&data, start, &mut words, 32768, end)
            .unwrap();
        assert_eq!(r.o, len + 32768);
        let slice = &words[32768..r.o];
        let mut prior = false;
        let mut slow = 0;
        let mut changes = 0;
        let mut markers = 0;
        for g in slice.chunks_exact(8) {
            let n = g.iter().filter(|x| **x >= 256).count();
            markers += n;
            changes += usize::from((n > 0) != prior);
            slow += usize::from(n > 0);
            prior = n > 0;
        }
        let flips = words[len..len + 32768]
            .windows(2)
            .filter(|x| (x[0] < 256) != (x[1] < 256))
            .count();
        println!("markers {id} {slow} {changes} {markers} {flips}");
        drop(words);
        let mut ring = RingLinear::default();
        let mut decoder = TokenDecoder::default();
        let mut phi = Box::new([0u16; 32768]);
        let result = timed(id, "m1_p1", reps, || {
            decoder
                .run_linring(&data, start, end, &mut ring, &mut phi)
                .unwrap()
        });
        assert_eq!(result.out_len, len);
        timed(id, "m1_win", reps, || {
            win.resolve_into(&phi, black_box(&mut next))
        });
        // This is the resize policy of W3 M3a's stream pool, not a fresh allocation.
        let mut out = vec![0; len];
        timed(id, "refill", reps, || {
            out.clear();
            out.resize(len, 0);
            black_box(&out);
        });
        let mut dec = Pass2Decoder::default();
        let (written, stop, crc) = timed(id, "m1_p2", reps, || {
            dec.decode_known_window_stripe(&data, start, end, &win, &mut out, true)
                .unwrap()
        });
        assert_eq!((written, stop, crc), (len, end, crc32fast::hash(&out)));
        let rhs = crc32fast::Hasher::new_with_initial_len(crc, len as u64);
        timed(id, "combine", reps, || {
            let mut h = crc32fast::Hasher::new_with_initial_len(0x123456, 32768);
            h.combine(black_box(&rhs));
            h.finalize()
        });
        hash.update(&out);
        std::mem::swap(&mut next, &mut win);
        if once && r.finished {
            let mut decoder = DirectDecoder::new();
            let mut dest = vec![0; len + 65536];
            let (_, w, cs) = timed(id, "direct_prealloc", reps, || {
                decoder
                    .decode_member_prealloc::<false>(
                        &data,
                        start as usize / 8,
                        raw.len(),
                        &mut dest,
                        0,
                    )
                    .unwrap()
            });
            assert_eq!((w, cs), (len, crc));
            assert_eq!(out, dest[..len]);
        }
        once = false;
    }
    println!("digest {}", hash.finalize_hex());
}
