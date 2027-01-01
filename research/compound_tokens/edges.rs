//! Differential replay of synthetic token streams at the boundaries changed by R1.
#![forbid(unsafe_code)]
#![allow(dead_code)]
type Err = &'static str;
const OOM: Err = "out of memory";
mod new;
mod old;

use old::{LIT_ONLY_TAG, REPLAY_BUF_LEN, REPLAY_STRIPE, WINDOW};
use std::io::{self, Write};

struct Calls<'a> {
    raw: &'a [u8],
    at: usize,
    sizes: Vec<usize>,
    stop: usize,
}

impl Write for Calls<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        assert!(self.raw[self.at..].starts_with(bytes));
        self.sizes.push(bytes.len());
        if self.sizes.len() == self.stop {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        assert!(self.sizes.len() < self.stop);
        self.at += bytes.len();
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        panic!("unexpected flush");
    }
}

fn main() {
    let mut cases = 0;
    let mut matches = 0;
    let mut calls = 0;
    let mut win = [0u8; WINDOW];
    for (i, x) in win.iter_mut().enumerate() {
        *x = (i.wrapping_mul(71) ^ i.wrapping_shr(7)) as u8;
    }
    let ns = [0, 1, 7, 8, 9, 15, 16, 17, 31, 32, 33, 510];
    let ds = [
        1, 2, 3, 7, 8, 9, 15, 16, 17, 31, 32, 33, 63, 64, 65, 32767, 32768,
    ];
    let ls = [
        3, 7, 8, 9, 15, 16, 17, 31, 32, 33, 63, 64, 65, 127, 128, 129, 191, 192, 193, 223, 224,
        225, 255, 256, 257, 258,
    ];
    for edge in [WINDOW, 65536, REPLAY_STRIPE] {
        for delta in [
            -322isize, -65, -33, -32, -31, -16, -9, -8, -1, 0, 1, 8, 31, 32, 33, 322,
        ] {
            let prefix = edge.checked_add_signed(delta).unwrap();
            let mut lits: Vec<u8> = (0..prefix)
                .map(|i| (i ^ i.wrapping_mul(157).wrapping_shr(4)) as u8)
                .collect();
            let mut history = win.to_vec();
            history.extend_from_slice(&lits);
            let mut cmds = vec![LIT_ONLY_TAG | prefix as u32];
            let mut coverage = std::collections::BTreeSet::new();
            // Visit every literal-count, length and distance triple in several orders.
            for i in 0..ns.len() * ds.len() * ls.len() {
                let n = ns[(i + cases) % ns.len()];
                let d = ds[(i / ns.len() + 7 * (i % ns.len()) + cases) % ds.len()];
                let l = ls[(i / (ns.len() * ds.len()) + 5 * (i % (ns.len() * ds.len())) + cases)
                    % ls.len()];
                assert!(coverage.insert((n, d, l)));
                for k in 0..n {
                    let b = (i * 53 + k * 27 + cases) as u8;
                    history.push(b);
                    lits.push(b);
                }
                for _ in 0..l {
                    history.push(history[history.len() - d]);
                }
                cmds.push(((n as u32) << 23) | (((l - 3) as u32) << 15) | ((d - 1) as u32));
                matches += 1;
            }
            // Leave different numbers of literal bytes after the last match.
            let end = ns[(cases + 3) % ns.len()];
            if end != 0 {
                cmds.push(LIT_ONLY_TAG | end as u32);
                lits.extend(std::iter::repeat_n(29, end));
                history.extend(std::iter::repeat_n(29, end));
            }
            let raw = &history[WINDOW..];
            let crc = crc32fast::hash(raw);
            macro_rules! run {
                ($module:ident) => {{
                    let tok = $module::TokenStream {
                        lits: lits.clone(),
                        cmds: cmds.clone(),
                        out_len: raw.len(),
                        ..Default::default()
                    };
                    let hist = if prefix >= WINDOW && cases % 2 == 0 {
                        0
                    } else {
                        WINDOW
                    };
                    let mut buf = vec![0xa5; raw.len() + 512];
                    assert_eq!($module::replay(&tok, &win, hist, &mut buf), Ok(crc));
                    assert_eq!(&buf[..raw.len()], raw);
                    assert!(buf[raw.len()..].iter().all(|&v| v == 0xa5));
                    assert_eq!(
                        $module::replay(&tok, &win, hist, &mut buf[..raw.len() - 1]),
                        Err("output overrun")
                    );
                    let mut stripes = vec![0x5a; REPLAY_BUF_LEN];
                    let mut seen = Vec::new();
                    for stop in [1, 2, 3, 4, usize::MAX] {
                        let mut sink = Calls {
                            raw,
                            at: 0,
                            sizes: vec![],
                            stop,
                        };
                        let r = $module::replay_to_sink(&tok, &win, hist, &mut stripes, &mut sink);
                        if stop == usize::MAX {
                            assert_eq!(r, Ok(crc));
                            assert_eq!(sink.at, raw.len());
                        } else {
                            assert_eq!(r, Err("sink write failed"));
                        }
                        seen.push((sink.sizes, sink.at));
                    }
                    seen
                }};
            }
            let baseline = run!(old);
            assert_eq!(baseline, run!(new));
            calls += baseline.iter().map(|(s, _)| s.len()).sum::<usize>();
            cases += 1;
        }
    }
    println!("cases {cases}, matches {matches}, matched sink calls {calls}, exact worker bytes, poison suffix and CRC");
}
