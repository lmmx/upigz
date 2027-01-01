//! Offline chunk-cost & finder probe (compiled into a disposable copy of 0.1.5 `src/decode/`).
//! Never a production or benchmark arm.
use super::{finder, gzip, replay, stream, Carry, PAD, STORED_AFTER};
use replay::{TokenStream, REPLAY_BUF_LEN, WINDOW};
use std::{fs, time::Instant};

pub fn run_chunk_probe(path: &str, chunk_bytes: usize, one_member: bool, rounds: usize) {
    let mut input = fs::read(path).unwrap();
    let body = gzip::parse_header(&input, 0).unwrap();
    let end = input.len() - 8;
    let comp_len = input.len();
    input.resize(input.len() + PAD, 0);

    let searches = finder::Searches::new(
        &input,
        body as u64 * 8,
        end,
        end,
        chunk_bytes,
        STORED_AFTER,
    );

    // Measure finder breakdown: with vs without one_member (another_member scan)
    let mut f_no_om = Vec::new();
    let mut f_with_om = Vec::new();
    for _ in 0..3 {
        let t0 = Instant::now();
        let s1 = searches.find_chunks(1, false).unwrap().unwrap();
        f_no_om.push(t0.elapsed().as_nanos() as u64);
        let t1 = Instant::now();
        let s2 = searches.find_chunks(1, one_member).unwrap();
        f_with_om.push(t1.elapsed().as_nanos() as u64);
        if let Some(s2) = s2 {
            assert_eq!(s1, s2);
        }
    }
    f_no_om.sort();
    f_with_om.sort();
    let starts = searches.find_chunks(1, false).unwrap().unwrap();
    let n_chunks = starts.len() - 1;

    let mut p1 = stream::Pass1Scratch::try_new().unwrap();
    let mut tok = TokenStream::default();
    let mut phi = Box::new([0u16; WINDOW]);
    let mut out = Vec::new();
    let mut head = vec![0u8; REPLAY_BUF_LEN];

    let mut p1_ns = vec![Vec::with_capacity(rounds); n_chunks];
    let mut pass_ns = vec![Vec::with_capacity(rounds); n_chunks];
    let mut rp_ns = vec![Vec::with_capacity(rounds); n_chunks];
    let mut hd_ns = vec![Vec::with_capacity(rounds); n_chunks];
    let mut out_lens = vec![0usize; n_chunks];
    let mut comp_lens = vec![0u64; n_chunks];
    let mut blocks_cnt = vec![0u32; n_chunks];
    let mut lits_cnt = vec![0usize; n_chunks];
    let mut cmds_cnt = vec![0usize; n_chunks];
    let mut fp_recoveries = 0usize;

    for r in 0..=rounds {
        let mut carry = Carry::try_new(body).unwrap();
        let mut spare = Box::new([0u8; WINDOW]);
        let mut total_out = 0u64;
        let mut idx = 0usize;
        let mut next_target = starts[1];
        let mut cur_start = starts[0];
        let mut k = 0usize;
        loop {
            let t0 = Instant::now();
            p1.start(&input, cur_start, next_target, &mut tok, &mut phi)
                .unwrap();
            while !tok.finished && tok.end_bitpos != next_target && k + 1 < n_chunks {
                // False positive recovery: chain forward
                fp_recoveries += if r == 0 { 1 } else { 0 };
                k += 1;
                next_target = starts[k + 1];
                if tok.end_bitpos < next_target {
                    p1.go_on(&input, next_target, &mut tok, &mut phi).unwrap();
                } else {
                    break;
                }
            }
            let d_p1 = t0.elapsed().as_nanos() as u64;
            let t1 = Instant::now();
            tok.finalize_cmds().unwrap();
            let (win, hist) = carry.try_pass(&phi, &tok, Some(spare)).unwrap();
            let d_pass = t1.elapsed().as_nanos() as u64;
            let len = tok.out_len;
            out.resize(len, 0);
            let t2 = Instant::now();
            let crc = replay::replay(&tok, &win, hist, &mut out).unwrap();
            let d_rp = t2.elapsed().as_nanos() as u64;
            let t3 = Instant::now();
            let hcrc = replay::replay_to_sink(&tok, &win, hist, &mut head, &mut std::io::sink()).unwrap();
            let d_hd = t3.elapsed().as_nanos() as u64;
            assert_eq!(crc, hcrc);
            carry.checksum(crc, len);
            total_out += len as u64;
            if r == 0 {
                if idx < n_chunks {
                    out_lens[idx] = len;
                    comp_lens[idx] = (tok.end_bitpos - cur_start) / 8;
                    blocks_cnt[idx] = tok.blocks as u32;
                    lits_cnt[idx] = tok.lits.len();
                    cmds_cnt[idx] = tok.cmds.len();
                }
            } else if idx < n_chunks {
                p1_ns[idx].push(d_p1);
                pass_ns[idx].push(d_pass);
                rp_ns[idx].push(d_rp);
                hd_ns[idx].push(d_hd);
            }
            spare = win;
            idx += 1;
            if tok.finished {
                break;
            }
            k += 1;
            if k >= n_chunks {
                break;
            }
            cur_start = tok.end_bitpos;
            next_target = starts[k + 1];
        }
        gzip::verify_trailer(&input[..end + 8], end, carry.crc.finalize(), total_out as u32)
            .unwrap();
        if r == 0 {
            let kept = idx;
            p1_ns.truncate(kept);
            pass_ns.truncate(kept);
            rp_ns.truncate(kept);
            hd_ns.truncate(kept);
            out_lens.truncate(kept);
            comp_lens.truncate(kept);
            blocks_cnt.truncate(kept);
            lits_cnt.truncate(kept);
            cmds_cnt.truncate(kept);
            println!(
                "{{\"type\":\"meta\",\"path\":\"{}\",\"chunk_bytes\":{},\"comp_bytes\":{},\"decoded_bytes\":{},\"found_chunks\":{},\"kept_chunks\":{},\"fp_recoveries\":{},\"finder_no_om_ns\":{},\"finder_with_om_ns\":{},\"om_overhead_ns\":{}}}",
                path,
                chunk_bytes,
                comp_len,
                total_out,
                n_chunks,
                kept,
                fp_recoveries,
                f_no_om[1],
                f_with_om[1],
                f_with_om[1].saturating_sub(f_no_om[1])
            );
        }
    }
    let med = |v: &mut Vec<u64>| -> u64 {
        v.sort();
        v[v.len() / 2]
    };
    for i in 0..out_lens.len() {
        if p1_ns[i].is_empty() {
            continue;
        }
        println!(
            "{{\"type\":\"chunk\",\"i\":{},\"comp\":{},\"out\":{},\"blocks\":{},\"lits\":{},\"cmds\":{},\"p1_ns\":{},\"pass_ns\":{},\"rp_ns\":{},\"hd_ns\":{}}}",
            i,
            comp_lens[i],
            out_lens[i],
            blocks_cnt[i],
            lits_cnt[i],
            cmds_cnt[i],
            med(&mut p1_ns[i]),
            med(&mut pass_ns[i]),
            med(&mut rp_ns[i]),
            med(&mut hd_ns[i])
        );
    }
}
