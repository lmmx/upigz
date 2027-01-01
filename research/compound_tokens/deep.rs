//! Private comparison of exit transcripts under truncation, unaligned input and secondary codes.
use super::{
    baseline_tokens as old,
    replay::{TokenStream, WINDOW},
    tokens as new,
};

#[test]
fn deep_boundary() {
    let mut a = old::TokenDecoder::new();
    let mut b = new::TokenDecoder::new();
    let (mut ra, mut rb) = (old::RingLinear::new(), new::RingLinear::new());
    let (mut pa, mut pb) = (Box::new([0u16; WINDOW]), Box::new([0u16; WINDOW]));
    let mut counts = [0usize; 7];
    for offset in -5..=5 {
        for phase in 0..3 {
            for kind in 0..4 {
                let bytes = std::fs::read(format!("{offset}-{phase}-{kind}")).unwrap();
                // A stored header aligns to an absolute byte, so test it at its generated offset.
                for shift in 0..if kind == 3 { 1 } else { 8 } {
                    let mut full = vec![0u8; bytes.len() + 64];
                    for (i, &byte) in bytes.iter().enumerate() {
                        let bits = u16::from(byte) << shift;
                        full[i] |= bits as u8;
                        full[i + 1] |= (bits >> 8) as u8;
                    }
                    for pad in [-9, -3, -1, 0, 7, 8, 14, 15, 16, 30, 31, 47, 48, 49, 64] {
                        let context = (offset, phase, kind, shift, pad);
                        let input = &full[..bytes.len().checked_add_signed(pad).unwrap()];
                        let (mut ta, mut tb) = (TokenStream::default(), TokenStream::default());
                        let r = a.start(input, shift, u64::MAX, &mut ta, &mut ra, &mut pa);
                        let q = b.start(input, shift, u64::MAX, &mut tb, &mut rb, &mut pb);
                        assert_eq!(r, q, "status {context:?}");
                        assert!(ta.lits == tb.lits && ta.cmds == tb.cmds, "tape {context:?}");
                        let state = |t: &TokenStream| {
                            (
                                t.blocks,
                                t.lits.capacity(),
                                t.cmds.capacity(),
                                t.out_len,
                                t.finished,
                                t.end_bitpos,
                                t.pending_lit_run,
                            )
                        };
                        assert_eq!(state(&ta), state(&tb), "state {context:?}");
                        let slides = old::slides();
                        let req = old::take_requests();
                        assert_eq!(slides, new::slides(), "slides {context:?}");
                        assert_eq!(req, new::take_requests(), "growth {context:?}");
                        counts[0] += 1;
                        counts[5] += slides.len();
                        counts[6] += req.len();
                        match r {
                            Ok(()) => {
                                counts[1] += 1;
                                assert!(ta.finished && pa == pb, "history {context:?}");
                                let m = match kind {
                                    0 => 257,
                                    1 => 12,
                                    3 => 3,
                                    _ => panic!("accepted invalid distance"),
                                };
                                assert_eq!(ta.out_len, (65214 + offset + m) as usize);
                            }
                            Err("input overrun") => counts[2] += 1,
                            Err("invalid distance code") => counts[3] += 1,
                            Err(_) => counts[4] += 1,
                        }
                        if pad == 64 {
                            assert_eq!(
                                r,
                                if kind == 2 {
                                    Err("invalid distance code")
                                } else {
                                    Ok(())
                                },
                                "padded {context:?}"
                            );
                        }
                    }
                }
            }
        }
    }
    assert_eq!(counts[0], 11 * 3 * 25 * 15);
    assert!(counts[1..4].iter().all(|x| *x > 0));
    assert_eq!(counts[4], 0);
    println!(
        "deep cases, success, overrun, invalid distance, other, slides, reservations {counts:?}"
    );
}
