//! Test-only hook for the parallel decoder. Built exclusively in scratch copies.
use super::*;
use crate::spec;

fn compare(tok: &TokenStream, phi: &[u16; WINDOW], expected: &spec::Run) {
    assert_eq!(tok.end_bitpos, expected.end_bitpos);
    assert_eq!(tok.finished, expected.finished);
    assert_eq!(tok.blocks, expected.blocks.len());
    assert_eq!(tok.out_len + WINDOW, expected.out.len());
    let mut history: Vec<u16> = (0..WINDOW).map(|i| 256 + i as u16).collect();
    let mut lp = 0;
    for &word in &tok.cmds {
        let run = if word >= LIT_ONLY_TAG {
            word & MAX_LIT_ONLY
        } else {
            word >> 23
        } as usize;
        history.extend(tok.lits[lp..lp + run].iter().map(|&x| u16::from(x)));
        lp += run;
        if word < LIT_ONLY_TAG {
            let d = (word & 32767) as usize + 1;
            for _ in 0..((word >> 15) & 255) + 3 {
                history.push(history[history.len() - d]);
            }
        }
    }
    assert_eq!(tok.lits.len() - lp, tok.pending_lit_run as usize);
    history.extend(tok.lits[lp..].iter().map(|&x| u16::from(x)));
    assert!(history == expected.out);
    assert_eq!(phi[..], expected.out[tok.out_len..]);
}

#[test]
fn speculative_symbols() {
    let mut spec = spec::Spec::default();
    let mut dec = TokenDecoder::new();
    let mut dec2 = TokenDecoder::new();
    let mut ring = RingLinear::new();
    let mut other = RingLinear::new();
    let mut phi = Box::new([0; WINDOW]);
    let mut tok = TokenStream::default();
    let (mut starts, mut resumes, mut markers, mut short, mut matches) = (0, 0, 0, 0, 0);
    let mut state = 0x11980f479bu64;
    let mut random = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    const CASES: usize = 512;
    for case in 0..CASES {
        let n = 1 + random() as usize % 230_000;
        let alphabet = 2 + (random() % 41) as u8;
        let mut input = Vec::with_capacity(n);
        while input.len() < n {
            let x = random() as u8;
            match case % 5 {
                0 => input.push(x),
                1 => input.push(x % alphabet),
                2 => input.extend(std::iter::repeat(x).take(1 + random() as usize % 290)),
                _ => {
                    let d = if case % 5 == 3 {
                        1 + random() as usize % 17
                    } else {
                        1 + random() as usize % 32768
                    };
                    if input.len() < d || x < 39 {
                        input.push(x % alphabet);
                    } else {
                        for _ in 0..1 + random() as usize % 500 {
                            input.push(input[input.len() - d]);
                        }
                    }
                }
            }
        }
        input.truncate(n);
        let mut data = miniz_oxide::deflate::compress_to_vec(&input, (case % 11) as u8);
        data.resize(data.len() + 16, 0);
        let full = spec.run(&data, 0, n + 1, u64::MAX).unwrap();
        assert_eq!(full.out.len(), n + WINDOW);
        assert!(full.finished);
        assert!(full.out[WINDOW..]
            .iter()
            .copied()
            .eq(input.iter().copied().map(u16::from)));
        for &(bp, at) in &full.blocks {
            starts += 1;
            short += (at < WINDOW) as usize;
            // Start stops on the next block. Resume with different scratch.
            let part = spec.run(&data, bp, n + 1, bp + 1).unwrap();
            dec.start(&data, bp, bp + 1, &mut tok, &mut ring, &mut phi)
                .unwrap();
            compare(&tok, &phi, &part);
            let suffix = spec.run(&data, bp, n + 1, u64::MAX).unwrap();
            matches += suffix.matches;
            markers += suffix.marker_matches;
            if !tok.finished {
                resumes += 1;
                other.reload_from_phi(&phi, tok.out_len);
                dec2.go_on(&data, u64::MAX, &mut tok, &mut other, &mut phi)
                    .unwrap();
                compare(&tok, &phi, &suffix);
            }
            tok.finalize_cmds().unwrap();
            compare(&tok, &phi, &suffix);
            for (i, &v) in suffix.out[WINDOW..].iter().enumerate() {
                let x = if v < 256 {
                    v as u8
                } else {
                    input[at.checked_sub(WINDOW - (v as usize - 256)).unwrap()]
                };
                assert_eq!(x, input[at + i]);
            }
        }
    }
    assert!(resumes > 0 && markers > 0 && short > 0);
    println!("symbols cases={CASES} starts={starts} short={short} resumed={resumes} matches={matches} marker_matches={markers}");
}
