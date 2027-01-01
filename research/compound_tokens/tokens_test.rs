//! Private differential check against #100. Never linked to the callers.
use super::{
    baseline_tokens as old,
    replay::{TokenStream, WINDOW},
    tokens as new, PAD,
};

fn draw(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

#[test]
fn compare_all_token_boundaries() {
    let mut a = old::TokenDecoder::new();
    let mut b = new::TokenDecoder::new();
    let (mut ra, mut rb) = (old::RingLinear::new(), new::RingLinear::new());
    let (mut ta, mut tb) = (TokenStream::default(), TokenStream::default());
    let (mut pa, mut pb) = (Box::new([0u16; WINDOW]), Box::new([0u16; WINDOW]));
    let mut state = 0x2044_1248_1434_08ae;
    let mut counts = [0u64; 6];
    for size in [
        19usize, 511, 512, 1023, 1024, 1025, 32767, 32768, 65213, 65214, 65536, 65800, 131071,
    ] {
        for form in 0..3 {
            let data: Vec<u8> = (0..size)
                .map(|i| match form {
                    0 => draw(&mut state) as u8,
                    1 => (draw(&mut state) % 17) as u8,
                    _ => {
                        if i % 317 < 17 {
                            (draw(&mut state) % 107) as u8
                        } else {
                            (i % 7) as u8
                        }
                    }
                })
                .collect();
            for level in [0, 1, 6, 9] {
                let bytes = miniz_oxide::deflate::compress_to_vec(&data, level);
                for shift in 0..8u64 {
                    let mut full = vec![0; bytes.len() + 1];
                    for (i, &v) in bytes.iter().enumerate() {
                        let value = u16::from(v) << shift;
                        full[i] |= value as u8;
                        full[i + 1] |= (value >> 8) as u8;
                    }
                    for item in 0..18 {
                        let mut inp = full.clone();
                        let len = bytes.len();
                        match item {
                            0 => inp.resize(len + PAD, 0),
                            1..=6 => inp.resize(len + [0, 7, 8, 15, 24, 31][item - 1], 0),
                            7..=11 => {
                                inp.truncate(len.saturating_sub([1, 3, 15, 24, len / 2][item - 7]))
                            }
                            _ => {
                                let idx = draw(&mut state) as usize % len;
                                inp[idx] ^= 1 << (draw(&mut state) & 7);
                                inp.resize(len + PAD, 0);
                            }
                        }
                        let at = (size, form, level, shift, item);
                        let mut r = a.start(&inp, shift, shift + 1, &mut ta, &mut ra, &mut pa);
                        let mut s = b.start(&inp, shift, shift + 1, &mut tb, &mut rb, &mut pb);
                        for step in 0..2 {
                            counts[0] += 1;
                            assert_eq!(r, s, "status {at:?} step {step}");
                            assert_eq!(ta.blocks, tb.blocks, "blocks {at:?}");
                            if r.is_err() {
                                counts[1] += 1;
                                if ta.lits != tb.lits || ta.cmds != tb.cmds {
                                    counts[2] += 1;
                                }
                                let retained = |tok: &TokenStream| {
                                    tok.capacity_bytes()
                                        <= (tok.lits.len() + 4 * tok.cmds.len())
                                            .saturating_mul(4)
                                            .max(4 << 20)
                                };
                                assert_eq!(retained(&ta), retained(&tb), "pool {at:?}");
                                break;
                            }
                            assert_eq!(
                                (ta.end_bitpos, ta.out_len, ta.pending_lit_run, ta.finished),
                                (tb.end_bitpos, tb.out_len, tb.pending_lit_run, tb.finished),
                                "state {at:?}"
                            );
                            assert!(
                                ta.lits == tb.lits && ta.cmds == tb.cmds && pa == pb,
                                "live state {at:?}"
                            );
                            if ta.capacity_bytes() != tb.capacity_bytes() {
                                counts[3] += 1;
                            }
                            if ta.finished {
                                counts[4] += 1;
                                if item == 0 && shift == 0 {
                                    assert_eq!(ta.out_len, size);
                                }
                                break;
                            }
                            assert_eq!(step, 0);
                            counts[5] += 1;
                            ra.reload_from_phi(&pa, ta.out_len);
                            rb.reload_from_phi(&pb, tb.out_len);
                            r = a.go_on(&inp, u64::MAX, &mut ta, &mut ra, &mut pa);
                            s = b.go_on(&inp, u64::MAX, &mut tb, &mut rb, &mut pb);
                        }
                    }
                }
            }
        }
    }
    println!("status checks, rejected, rejected tape differences, capacity differences on success, complete, reloads {counts:?}");
}
