use super::*;

// Assign canonical codes from lengths independently of the production builder.
fn canonical(lens: &[u8]) -> Vec<(usize, u32)> {
    let mut words = vec![(0, 0); lens.len()];
    let mut next = 0usize;
    for bits in 1..=15 {
        next <<= 1;
        for (sym, &len) in lens.iter().enumerate() {
            if u32::from(len) == bits {
                words[sym] = (next.reverse_bits() >> (usize::BITS - bits), bits);
                next += 1;
            }
        }
    }
    assert_eq!(next, 1 << 15);
    words
}

#[test]
fn every_index_against_two_independent_codes() {
    let mut state = 0x3711a5a9u32;
    let mut pick = |n| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as usize % n
    };
    let mut lit = [INVALID; LIT_ENOUGH];
    let mut pairs = [0u64; 3];
    let mut symbols = [false; 256];
    let mut subtables = 0;
    for _ in 0..4096 {
        let leaves = 2 + pick(285);
        let mut tree = vec![0u8];
        while tree.len() < leaves {
            let i = pick(tree.len());
            if tree[i] < 15 {
                tree[i] += 1;
                tree.push(tree[i]);
            }
        }
        let mut ids = (0..286usize).collect::<Vec<_>>();
        ids.swap(0, 256);
        let mut lens = [0u8; 286];
        for i in 0..leaves {
            if i != 0 {
                ids.swap(i, i + pick(286 - i));
            }
            lens[ids[i]] = tree[i];
        }
        let words = canonical(&lens);
        let mut reference = [None; 1 << LB];
        for (sym, &(code, bits)) in words.iter().enumerate() {
            if (1..=LB).contains(&bits) {
                for idx in (code..reference.len()).step_by(1 << bits) {
                    assert!(reference[idx].replace((sym, bits)).is_none());
                }
            }
        }
        build_opt(&mut lit, &lens, LB, token_entry, Allow::OneBit).unwrap();
        let before = lit;
        join_literals(&mut lit);
        assert_eq!(before[1 << LB..], lit[1 << LB..]);
        for (idx, &entry) in reference.iter().enumerate() {
            let mut expected = before[idx];
            if let Some((first, d)) = entry {
                if first < 256 {
                    expected = LIT | ((first as u32) << 16) | ((first as u32) << 8) | d;
                    if (4..=6).contains(&d) {
                        if let Some((second, e)) = reference[idx >> d] {
                            if second < 256 && d + e <= LB {
                                expected = LIT
                                    | PAIR
                                    | ((second as u32) << 24)
                                    | ((first as u32) << 16)
                                    | ((first as u32) << 8)
                                    | (d + e);
                                pairs[d as usize - 4] += 1;
                                symbols[second] = true;
                            }
                        }
                    }
                } else {
                    let bias = if first == 256 { 0 } else { 3 << 16 };
                    assert_eq!(expected, lit_entry(first, d) - bias);
                }
            } else {
                subtables += 1;
                assert_eq!(expected & (SUB | EXC), SUB | EXC);
            }
            assert_eq!(lit[idx], expected);
        }
    }
    assert!(pairs.iter().all(|&n| n > 0));
    assert!(symbols.into_iter().all(|seen| seen));
    assert!(subtables > 0);
    println!("root indices 8388608, joined by width {pairs:?}, subtable indices {subtables}");
}

#[test]
fn every_second_byte_near_slow_tail_and_rewind() {
    let mut decoder = TokenDecoder::new();
    let mut ring = RingLinear::new();
    let mut tok = TokenStream::default();
    for symbol in 0..256 {
        let mut lens = [0u8; 257];
        lens[256] = 5;
        for i in 0..31 {
            lens[(symbol + i) % 256] = 5;
        }
        build_opt(&mut decoder.lit[..], &lens, LB, token_entry, Allow::OneBit).unwrap();
        join_literals(&mut decoder.lit);
        let codes = canonical(&lens);
        for start in 0..8 {
            // 21 bytes force the slow entry (less than 22) and cover every
            // eight-byte refill through the final symbol at bit 42.
            for pad in [13, 32] {
                let mut bits = 0u64;
                let mut pos = start;
                let expected = [
                    (symbol + 1) % 256,
                    symbol,
                    symbol,
                    symbol,
                    symbol,
                    symbol,
                    symbol,
                ];
                for &v in expected.iter().chain([256].iter()) {
                    bits |= (codes[v].0 as u64) << pos;
                    pos += codes[v].1;
                }
                let mut input = bits.to_le_bytes().to_vec();
                input.resize(8 + pad, 0);
                let mut b = Bits::at(&input, start as u64).unwrap();
                tok.clear();
                ring.o = REWIND_AT - 1;
                ring.total_out = ring.o - WINDOW;
                let run = decoder
                    .body::<true>(&mut b, &mut tok, &mut ring, 0)
                    .unwrap();
                assert_eq!(run, 7);
                assert_eq!(tok.lits, expected.map(|v| v as u8));
                assert_eq!(b.bitpos(), u64::from(pos));
                assert_eq!(ring.len(), REWIND_AT - 1 - WINDOW + 7);
                assert_eq!(&ring.buf[ring.o - 7..ring.o], expected.map(|v| v as u16));
            }
        }
    }
    println!("literal tails 4096, all byte values, alignments, slow and fast entries");
}

#[test]
fn all_legal_command_offsets_fit_their_fields() {
    for bits in 1..=15 {
        for (codes, ordinary, offset, bias, limit) in [
            (
                257..=285,
                lit_entry as fn(usize, u32) -> u32,
                token_entry as fn(usize, u32) -> u32,
                3usize,
                256,
            ),
            (0..=29, dist_entry, offset_entry, 1, WINDOW),
        ] {
            for sym in codes {
                let e = offset(sym, bits);
                let raw = ordinary(sym, bits);
                assert_eq!(e & EXC, 0);
                assert_eq!(e & 0xffff, raw & 0xffff);
                for x in 0..1u64 << ((raw & 31) - bits) {
                    let saved = (x << bits) | ((1 << bits) - 1);
                    let z = (e >> 16) as usize + extra_fast(saved, e);
                    assert!(z < limit);
                    assert_eq!(z + bias, (raw >> 16) as usize + x as usize);
                    assert_eq!(extra(saved, e), x as usize);
                }
            }
        }
        for sym in [256, 286, 287] {
            assert_eq!(token_entry(sym, bits), lit_entry(sym, bits));
        }
        for sym in [30, 31] {
            assert_eq!(offset_entry(sym, bits), dist_entry(sym, bits));
        }
    }
}
