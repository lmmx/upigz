//! Exercise batch limits and inherited literal counts on a continuation.
use super::{
    baseline_tokens as old,
    replay::{TokenStream, LIT_ONLY_TAG, MAX_LIT_ONLY, MAX_LIT_RUN, WINDOW},
    tokens as new,
};

/// One fixed block at an arbitrary bit offset. 'A' followed by copies of length 3 at distance 1.
fn block(offset: usize, lead: usize, matches: usize, bad: bool) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut bits = 0;
    let mut write = |word: u16, size: usize| {
        for i in (0..size).rev() {
            if bits % 8 == 0 {
                bytes.push(0u8);
            }
            *bytes.last_mut().unwrap() |= (((word >> i) & 1) as u8) << (bits % 8);
            bits += 1;
        }
    };
    write(0, offset);
    write(0b110, 3);
    for _ in 0..lead {
        write(0x30 + 65, 8);
    }
    for i in 0..matches {
        write(1, 7);
        write(if bad && i + 1 == matches { 30 } else { 0 }, 5);
    }
    write(0, 7);
    bytes
}

#[test]
fn pending_stripe() {
    let mut a = old::TokenDecoder::new();
    let mut b = new::TokenDecoder::new();
    let (mut ra, mut rb) = (old::RingLinear::new(), new::RingLinear::new());
    let (mut pa, mut pb) = (Box::new([0u16; WINDOW]), Box::new([0u16; WINDOW]));
    let mut counts = [0usize; 6];
    let mut max_tags = 0;
    for (offset, lead, matches, backed) in [0usize, 7]
        .into_iter()
        .flat_map(|r| {
            [0, 1, 2, 3, 1022, 1023, 1024, 1025]
                .into_iter()
                .flat_map(move |n| {
                    [1, 1023, 1024, 1025, 21738, 21739]
                        .into_iter()
                        .map(move |m| (r, n, m, false))
                })
        })
        .chain((0..8).map(|r| (r, r % 3, 1025, true)))
    {
        for bad in [false, true] {
            let mut src = block(offset, lead, matches, bad);
            for pad in [0, 64] {
                src.extend(vec![0u8; pad]);
                if backed && pad == 0 {
                    continue;
                }
                for pending in [
                    0,
                    509,
                    510,
                    511,
                    MAX_LIT_ONLY - 1,
                    MAX_LIT_ONLY,
                    MAX_LIT_ONLY + 1,
                    2 * MAX_LIT_ONLY + MAX_LIT_RUN,
                    2 * MAX_LIT_ONLY + MAX_LIT_RUN + 1,
                    u32::MAX - lead as u32,
                ] {
                    if backed && ![MAX_LIT_ONLY, MAX_LIT_ONLY + 1].contains(&pending) {
                        continue;
                    }
                    // For extreme states model only the pending counter, without four GiB
                    // of backing storage. 'backed' cases supply the actual eight MiB run.
                    let inherited = if backed { pending as usize } else { 0 };
                    let mut ta = TokenStream {
                        lits: vec![65; inherited],
                        pending_lit_run: pending,
                        end_bitpos: offset as u64,
                        out_len: inherited,
                        ..Default::default()
                    };
                    let mut tb = TokenStream {
                        lits: vec![65; inherited],
                        pending_lit_run: pending,
                        end_bitpos: offset as u64,
                        out_len: inherited,
                        ..Default::default()
                    };
                    pa.fill(65);
                    pb.fill(65);
                    ra.reload_from_phi(&pa, inherited);
                    rb.reload_from_phi(&pb, inherited);
                    let u = a.go_on(&src, u64::MAX, &mut ta, &mut ra, &mut pa);
                    let v = b.go_on(&src, u64::MAX, &mut tb, &mut rb, &mut pb);
                    assert_eq!(u, v);
                    assert_eq!(ta.cmds, tb.cmds);
                    assert!(ta.lits == tb.lits);
                    let status = |t: &TokenStream| {
                        (
                            t.pending_lit_run,
                            t.finished,
                            t.out_len,
                            t.end_bitpos,
                            t.blocks,
                            t.lits.capacity(),
                            t.cmds.capacity(),
                        )
                    };
                    assert_eq!(status(&ta), status(&tb));
                    let ledger = old::take_requests();
                    assert_eq!(ledger, new::take_requests());
                    counts[0] += 1;
                    counts[1] += ledger.len();
                    counts[2] += usize::from(backed);
                    match u {
                        Ok(()) => {
                            counts[3] += 1;
                            assert!(!bad && ta.finished && ta.pending_lit_run == 0);
                            assert!(pa == pb && pa.iter().all(|&x| x == 65));
                            assert_eq!(ta.out_len, inherited + lead + 3 * matches);
                            assert_eq!(ta.lits.len(), inherited + lead);
                            assert!(ta.lits.iter().all(|&x| x == 65));
                            let mut total = lead as u32 + pending;
                            let mut tags = 0;
                            while total > MAX_LIT_RUN {
                                let n = total.min(MAX_LIT_ONLY);
                                assert_eq!(ta.cmds[tags], LIT_ONLY_TAG | n);
                                tags += 1;
                                total -= n;
                            }
                            max_tags = max_tags.max(tags);
                            assert_eq!(ta.cmds.len(), tags + matches);
                            assert_eq!(ta.cmds[tags], total << 23);
                            assert!(ta.cmds[tags + 1..].iter().all(|&x| x == 0));
                        }
                        Err("input overrun") => {
                            assert_eq!(pad, 0);
                            counts[4] += 1;
                        }
                        Err("invalid distance code") => {
                            assert!(bad);
                            counts[5] += 1;
                        }
                        Err(e) => panic!("unexpected {e}"),
                    }
                }
            }
        }
    }
    assert_eq!(max_tags, 513);
    assert!(counts.iter().all(|&n| n > 0));
    println!("pending cases requests backed ok overrun invalid {counts:?} max_tags {max_tags}");
}
