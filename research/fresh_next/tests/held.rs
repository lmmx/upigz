#![forbid(unsafe_code)]
//! Compare the retained builder with an independent scalar tail, including
//! split windows and pending copies. No benchmarking or global scheduler.
use fresh_next::pay_once_kernels::*;
use upigz_integration_candidate::bitwriter::{wrap_gzip, BitWriter, GzipOpts};
use upigz_w5_candidate::pad_input;

#[test]
fn held_suffix_matches_scalar_on_both_laps() {
    let mut worker = Pass1Worker::new();
    let incoming = std::array::from_fn(|i| (i * 113 + 17) as u8);
    let mut out = Box::new([0u8; WINDOW]);
    let mut reference = out.clone();
    for step in [0, 1, 2, 11, 16, 17, 997] {
        for (i, x) in worker.ring.buf.iter_mut().enumerate() {
            *x = if step != 0 && i % step == 0 {
                SYM_BASE | ((i * 101) % WINDOW) as u16
            } else {
                (i * 97 + 55) as u8 as u16
            };
        }
        for offset in [
            0,
            1,
            2,
            15,
            16,
            17,
            255,
            256,
            257,
            WINDOW - 1,
            WINDOW,
            WINDOW + 1,
            2 * WINDOW - 1,
            2 * WINDOW,
            2 * WINDOW + 1,
            2 * WINDOW + 259,
            RING_TOTAL_ELEMS,
        ] {
            worker.ring.o = offset;
            for (hist, produced) in [
                (0, 0),
                (0, 3),
                (19, 0),
                (0, WINDOW - 1),
                (1, WINDOW - 1),
                (WINDOW, 12),
                (232, 100000),
            ] {
                worker.ring.total_out = produced;
                let n = (hist + produced).min(WINDOW);
                // Index from the actual end, including the overshoot before folding.
                out.fill(29);
                reference.fill(29);
                for j in 1..=n {
                    let pos = if j <= offset {
                        offset - j
                    } else {
                        offset + RING_REWIND_AT - j
                    };
                    let v = worker.ring.buf[pos];
                    reference[WINDOW - j] = if v < 256 {
                        v as u8
                    } else {
                        incoming[v as usize - WINDOW]
                    };
                }
                assert_eq!(worker.resolve_held(&incoming, hist, &mut out), n);
                assert!(out == reference, "offset={offset} period={step} size={n}");
            }
        }
    }
}

#[test]
fn resume_live_history_on_another_thread() {
    let mut w = BitWriter::new();
    let mut expected: Vec<_> = (0..WINDOW).map(|i| (i * 37) as u8).collect();
    w.stored_block(false, &expected);
    w.put_bits(3, 3);
    for d in [32768, 257, 17, 1, 2, 3, 15, 16, 8192, 32768]
        .into_iter()
        .cycle()
        .take(1024)
    {
        w.fixed_match(258, d);
        for _ in 0..258 {
            expected.push(expected[expected.len() - d]);
        }
    }
    w.fixed_lit(256);
    let gz = wrap_gzip(&w.finish(), &expected, &GzipOpts::default());
    let input = pad_input(&gz);
    let mut worker = Box::<Pass1Worker>::default();
    let mut tok = TokenBuf::with_chunk_cap(16384);
    worker
        .start_held(&input, gz.len() - 8, 80, 81, &mut tok)
        .unwrap();
    assert!(!tok.finished);
    assert_eq!(tok.out_len, WINDOW);
    let (worker, mut tok) = std::thread::spawn(move || {
        worker
            .resume_held(&input, gz.len() - 8, u64::MAX, &mut tok)
            .unwrap();
        (worker, tok)
    })
    .join()
    .unwrap();
    assert!(tok.finished);
    tok.finalize_cmds();
    let mut tail = [0u8; WINDOW];
    assert_eq!(worker.resolve_held(&[0; WINDOW], 0, &mut tail), WINDOW);
    assert_eq!(tail, expected[expected.len() - WINDOW..]);
    let mut actual = vec![0u8; tok.out_len];
    let crc = replay_tokens_k4(&tok, &[0; WINDOW], 0, &mut actual).unwrap();
    assert_eq!(crc, crc32fast::hash(&expected));
    assert!(actual == expected);
}
