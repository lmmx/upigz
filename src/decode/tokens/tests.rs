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
                    assert_eq!(expected, lit_entry(first, d));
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
            for pad in [13, 20, 21, 22, 32] {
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
    println!("literal tails 10240, all byte values, alignments, slow and fast entries");
}

#[test]
fn longest_lengths_and_distances_across_reloads() {
    let mut decoder = TokenDecoder::new();
    let mut ring = RingLinear::new();
    let mut tok = TokenStream::default();
    let mut lens = [0u8; 286];
    for (i, n) in lens[..14].iter_mut().enumerate() {
        *n = (i + 1) as u8;
    }
    lens[256] = 15;
    lens[284] = 15;
    let lit = canonical(&lens);
    // Two eleven-bit literals, a fifteen-bit length with five
    // extras, and either the longest root or subtable distance.
    for width in [8, 15] {
        let mut lengths = [0u8; 30];
        for (i, n) in lengths[..width - 1].iter_mut().enumerate() {
            *n = (i + 1) as u8;
        }
        lengths[28..].fill(width as u8);
        let dist = canonical(&lengths);
        build_opt(
            &mut decoder.dist[..],
            &lengths,
            DB,
            dist_entry,
            Allow::OneBit,
        )
        .unwrap();
        for start in 0usize..8 {
            let mut bytes = [0u8; 128];
            let mut end = start;
            let mut emit = |(bits, width): (usize, u32)| {
                for k in 0..width {
                    bytes[end / 8] |= (((bits >> k) & 1) as u8) << (end % 8);
                    end += 1;
                }
            };
            for _ in 0..6 {
                emit(lit[10]);
                emit(lit[10]);
                emit(lit[284]);
                emit((31, 5));
                emit(dist[29]);
                emit((8191, 13));
            }
            emit(lit[256]);
            for pad in [16, 21, 22, 32] {
                let input = &bytes[..end.div_ceil(8) + pad];
                for paired in [false, true] {
                    build_opt(&mut decoder.lit[..], &lens, LB, token_entry, Allow::OneBit).unwrap();
                    tok.clear();
                    ring.reset();
                    let mut b = Bits::at(input, start as u64).unwrap();
                    let run = if paired {
                        join_literals(&mut decoder.lit);
                        decoder.body::<true>(&mut b, &mut tok, &mut ring, 0)
                    } else {
                        decoder.body::<false>(&mut b, &mut tok, &mut ring, 0)
                    }
                    .unwrap();
                    assert_eq!(run, 0);
                    assert_eq!(b.bitpos(), end as u64);
                    assert_eq!(tok.lits, [10; 12]);
                    assert_eq!(tok.cmds, [(2 << 23) | (255 << 15) | 32767; 6]);
                    assert_eq!(ring.len(), 6 * 260);
                    for (i, &sym) in ring.buf[WINDOW..ring.o].iter().enumerate() {
                        assert_eq!(sym, if i % 260 < 2 { 10 } else { 256 + i as u16 });
                    }
                }
            }
        }
    }
}

#[test]
fn initialized_literal_space_never_escapes_a_stripe() {
    let mut decoder = TokenDecoder::new();
    let mut ring = RingLinear::new();
    ring.reset();
    let mut tok = TokenStream::default();
    let mut lens = [0u8; 257];
    lens[..31].fill(5);
    lens[256] = 5;
    build_opt(&mut decoder.lit[..], &lens, LB, token_entry, Allow::OneBit).unwrap();
    join_literals(&mut decoder.lit);
    // 0 has the all-zero word. EOB has the all-one word.
    // Pass the maximum literal-only command and more than 128 rewinds.
    let n = MAX_LIT_ONLY as usize + 517;
    let mut bytes = vec![0u8; (5 * n + 5).div_ceil(8) + 16];
    for bit in 5 * n..5 * n + 5 {
        bytes[bit / 8] |= 1 << (bit % 8);
    }
    let mut b = Bits::at(&bytes, 0).unwrap();
    tok.pending_lit_run = decoder
        .body::<true>(&mut b, &mut tok, &mut ring, 0)
        .unwrap();
    tok.finalize_cmds().unwrap();
    assert_eq!(tok.cmds, [LIT_ONLY_TAG | MAX_LIT_ONLY, LIT_ONLY_TAG | 517]);
    assert_eq!(b.bitpos(), (5 * n + 5) as u64);
    assert_eq!(tok.lits.len(), n);
    assert!(tok.lits.iter().all(|&x| x == 0));
    assert_eq!(ring.len(), n);
    assert_eq!(ring.buf.len(), 3 * WINDOW);
    assert_eq!(ring.buf.capacity(), 3 * WINDOW);
    assert!(ring.buf[ring.o - WINDOW..ring.o].iter().all(|&x| x == 0));
}
