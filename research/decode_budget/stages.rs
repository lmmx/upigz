//! Offline diagnostic for the two registered single-member inputs.
//! Compiled as a child of decode in a disposable copy. Never a benchmark arm.
use super::{finder, gzip, replay, stream, Carry, PAD, STORED_AFTER};
use replay::{TokenStream, REPLAY_BUF_LEN, WINDOW};
use std::{fs, hint::black_box, time::Instant};

/// Checks every worker and striped replay, then measures isolated service times.
/// This uses the actual 256 KiB chunk starts and refuses speculative recovery.
pub fn stages() {
    let args: Vec<_> = std::env::args().collect();
    let mut input = fs::read(&args[1]).unwrap();
    let raw = fs::read(&args[2]).unwrap();
    let rounds: usize = args[3].parse().unwrap();
    let body = gzip::parse_header(&input, 0).unwrap();
    let end = input.len() - 8;
    input.resize(input.len() + PAD, 0);
    let searches =
        finder::Searches::new(&input, body as u64 * 8, end, end, 256 << 10, STORED_AFTER);
    let mut p1 = stream::Pass1Scratch::try_new().unwrap();
    let mut tok = TokenStream::default();
    let mut phi = Box::new([0; WINDOW]);
    let mut out = Vec::new();
    let mut head = vec![0; REPLAY_BUF_LEN];
    let mut head_out = Vec::new();
    let mut bins = [0u64; 16];
    println!("round,chunk,out,lits,cmds,markers,p1_ns,pass_ns,replay_ns,head_ns,crc_ns,combine_ns");
    for round in 0..=rounds {
        let mut carry = Carry::try_new(body).unwrap();
        let mut spare = Box::new([0; WINDOW]);
        let f = Instant::now();
        let starts = searches.find_chunks(1, true).unwrap().unwrap();
        let finder = f.elapsed().as_nanos();
        let mut pos = 0;
        let mut sums = [0u128; 6];
        for (i, pair) in starts.windows(2).enumerate() {
            let start = Instant::now();
            p1.start(&input, pair[0], pair[1], &mut tok, &mut phi)
                .unwrap();
            let pa = start.elapsed().as_nanos();
            assert!(tok.end_bitpos == pair[1] || (pair[1] == u64::MAX && tok.finished));
            let start = Instant::now();
            tok.finalize_cmds().unwrap();
            let (win, hist) = carry.try_pass(&phi, &tok, Some(spare)).unwrap();
            let hand = start.elapsed().as_nanos();
            let len = tok.out_len;
            out.resize(len, 0);
            let t = Instant::now();
            let crc = replay::replay(&tok, &win, hist, &mut out).unwrap();
            let rp = t.elapsed().as_nanos();
            head_out.clear();
            let t = Instant::now();
            let hdr = if round == 0 {
                replay::replay_to_sink(&tok, &win, hist, &mut head, &mut head_out)
            } else {
                replay::replay_to_sink(&tok, &win, hist, &mut head, &mut std::io::sink())
            }
            .unwrap();
            let hd = t.elapsed().as_nanos();
            let t = Instant::now();
            let direct = crc32fast::hash(black_box(&out));
            let hash = t.elapsed().as_nanos();
            let t = Instant::now();
            carry.checksum(crc, len);
            let combine = t.elapsed().as_nanos();
            assert_eq!((crc, crc), (hdr, direct));
            if round == 0 {
                assert!(head_out == out && out == raw[pos..pos + len]);
                if !tok.finished {
                    assert_eq!(&carry.window[..], &raw[pos + len - WINDOW..pos + len]);
                }
                for &cmd in &tok.cmds {
                    if cmd >= replay::LIT_ONLY_TAG {
                        continue;
                    }
                    let l = ((cmd >> 15) & 255) + 3;
                    let d = (cmd & 32767) + 1;
                    let group = if d < 16 {
                        0
                    } else if d < 32 {
                        1
                    } else if d < 64 {
                        2
                    } else {
                        3
                    };
                    let n = if l <= 16 {
                        0
                    } else if l <= 32 {
                        1
                    } else if l <= 64 {
                        2
                    } else {
                        3
                    };
                    bins[group * 4 + n] += 1;
                }
            }
            let markers = phi.iter().filter(|&&x| x >= 256).count();
            if round != 0 {
                println!(
                    "{round},{i},{len},{},{},{markers},{pa},{hand},{rp},{hd},{hash},{combine}",
                    tok.lits.len(),
                    tok.cmds.len()
                );
                for (s, v) in sums.iter_mut().zip([pa, hand, rp, hd, hash, combine]) {
                    *s += v;
                }
            }
            pos += len;
            spare = win;
        }
        assert_eq!(pos, raw.len());
        assert!(tok.finished && tok.end_bitpos == end as u64 * 8);
        gzip::verify_trailer(&input[..end + 8], end, carry.crc.finalize(), pos as u32).unwrap();
        if round == 0 {
            eprintln!(
                "exact {} bytes, {} chunks, distance x length {bins:?}",
                pos,
                starts.len() - 1
            );
        } else {
            eprintln!("round {round}, finder1 {finder}, stages {sums:?}");
        }
    }
}
