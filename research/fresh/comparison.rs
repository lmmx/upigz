//! Isolated paired first-pass test. No fresh or direct decoder in the timer.
use super::{finder, folded, gzip, replay, tokens, Carry, PAD, STORED_AFTER};
use replay::{TokenStream, WINDOW};
use std::{fs, hint::black_box, time::Instant};

pub fn compare() {
    let a: Vec<_> = std::env::args().collect();
    let mut bytes = fs::read(&a[1]).unwrap();
    let raw = fs::read(&a[2]).unwrap();
    let body = gzip::parse_header(&bytes, 0).unwrap();
    let end = bytes.len() - 8;
    bytes.resize(bytes.len() + PAD, 0);
    let starts = finder::Searches::new(&bytes, body as u64 * 8, end, end, 256 << 10, STORED_AFTER)
        .find_chunks(1, true)
        .unwrap()
        .unwrap();
    let mut base = tokens::TokenDecoder::try_new().unwrap();
    let mut alt = folded::TokenDecoder::try_new().unwrap();
    let mut br = tokens::RingLinear::try_new().unwrap();
    let mut ar = folded::RingLinear::try_new().unwrap();
    let (mut bt, mut at) = (TokenStream::default(), TokenStream::default());
    let (mut bp, mut ap) = (Box::new([0; WINDOW]), Box::new([0; WINDOW]));
    let mut carry = Carry::try_new(body).unwrap();
    let mut pos = 0;
    let mut out = Vec::new();
    for round in 0..=8 {
        for (i, pair) in starts.windows(2).enumerate() {
            let is_alt = (i + round) % 2 == 0;
            for (j, other) in [is_alt, !is_alt, !is_alt, is_alt].into_iter().enumerate() {
                let mut run = || {
                    if other {
                        alt.start(&bytes, pair[0], pair[1], &mut at, &mut ar, &mut ap)
                    } else {
                        base.start(&bytes, pair[0], pair[1], &mut bt, &mut br, &mut bp)
                    }
                };
                if round == 0 {
                    run().unwrap();
                } else {
                    let t = Instant::now();
                    black_box(run()).unwrap();
                    let ns = t.elapsed().as_nanos();
                    println!("{round},{i},{j},{},{ns}", u8::from(other));
                }
            }
            assert_eq!(bt.lits, at.lits);
            assert_eq!(bt.cmds, at.cmds);
            assert_eq!(bt.pending_lit_run, at.pending_lit_run);
            assert_eq!(bt.out_len, at.out_len);
            assert_eq!(bt.end_bitpos, at.end_bitpos);
            assert_eq!(bt.finished, at.finished);
            assert_eq!(bt.blocks, at.blocks);
            assert!(bp == ap);
            if round == 0 {
                assert!(bt.end_bitpos == pair[1] || (pair[1] == u64::MAX && bt.finished));
                at.finalize_cmds().unwrap();
                let (window, hist) = carry.try_pass(&ap, &at, None).unwrap();
                out.resize(at.out_len, 0);
                let crc = replay::replay(&at, &window, hist, &mut out).unwrap();
                carry.checksum(crc, at.out_len);
                assert!(out == raw[pos..pos + at.out_len]);
                pos += at.out_len;
            }
        }
        assert_eq!(pos, raw.len());
    }
    assert_eq!(carry.crc.finalize(), crc32fast::hash(&raw));
}
