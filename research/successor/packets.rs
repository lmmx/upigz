// Append only to a scratch copy of replay.rs.
#[cfg(test)]
mod successor_packet {
    use super::*;

    #[test]
    fn all_run_tuples_and_live_dependencies() {
        const START: usize = WINDOW + 3;
        const END: usize = START + PACKET;
        let mut out = (0..END + 32)
            .map(|i| (i ^ (i >> 8)) as u8)
            .collect::<Vec<_>>();
        let mut reference = out.clone();
        let lits = std::array::from_fn::<_, 69, _>(|i| (i * 241 + 3) as u8);
        let lens = [
            3, 8, 9, 31, 32, 63, 64, 65, 127, 128, 129, 193, 255, 256, 257, 258,
        ];
        let distances = [
            1, 2, 3, 7, 8, 9, 15, 16, 31, 32, 63, 64, 65, 257, 258, WINDOW,
        ];
        for runs in 0..=u16::MAX {
            let mut cmds = [0u32; 5];
            let mut p = START;
            let mut l = 5;
            let mut mix = (runs as usize).wrapping_mul(0x9e3779b1);
            for k in 0..4 {
                let n = ((runs >> (k * 4)) & 15) as usize;
                let len = lens[mix & 15];
                let dist = distances[(mix >> 4) & 15];
                mix >>= 8;
                cmds[1 + k] = ((n << 23) | ((len - 3) << 15) | (dist - 1)) as u32;
                reference[p..p + n].copy_from_slice(&lits[l..l + n]);
                p += n;
                l += n;
                for _ in 0..len {
                    reference[p] = reference[p - dist];
                    p += 1;
                }
            }
            let (mut o, mut lp, mut ci) = (START, 5, 1);
            out[START..END].fill((runs as u8) ^ 0xac);
            assert!(replay_four(
                &mut out, &mut o, &lits, &mut lp, &cmds, &mut ci, END
            ));
            assert_eq!((o, lp, ci), (p, l, 5));
            assert_eq!(&out[..o], &reference[..p]);
            assert_eq!(&out[END..], &reference[END..]);
        }
        println!("four-command packets 65536, prior emissions, overlap, full distances and span canaries");
    }

    #[test]
    fn refusal_is_atomic() {
        let mut out = vec![0x5a; WINDOW + PACKET];
        let lits = [0xa5; 64];
        let mut refuse = |cmds: &[u32], literal_len, end| {
            let (mut o, mut lp, mut ci) = (WINDOW, 0, 0);
            assert!(!replay_four(
                &mut out,
                &mut o,
                &lits[..literal_len],
                &mut lp,
                cmds,
                &mut ci,
                end
            ));
            assert_eq!((o, lp, ci), (WINDOW, 0, 0));
            assert!(out.iter().all(|&x| x == 0x5a));
        };
        refuse(&[0; 3], 64, WINDOW + PACKET);
        refuse(&[0; 4], 63, WINDOW + PACKET);
        refuse(&[0; 4], 64, WINDOW + PACKET - 1);
        for k in 0..4 {
            for n in 16..=511 {
                let mut cmds = [0; 4];
                cmds[k] = n << 23;
                refuse(&cmds, 64, WINDOW + PACKET);
            }
        }
        println!("atomic fallbacks 1987, including the literal-only tag in every lane");
    }
}
