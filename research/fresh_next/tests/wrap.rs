#![forbid(unsafe_code)]
//! Opt-in due to the real memory demand of a contiguous 4 GiB result.
use fresh_next::pay_once::decode_fresh_pay_once_stats;
use upigz_w5_candidate::pad_input;

#[test]
#[ignore = "run with WRAP_GZ from wrap.py and at least 12 GiB free"]
fn real_isize_wrap() {
    let gz = std::fs::read(std::env::var("WRAP_GZ").unwrap()).unwrap();
    let p = pad_input(&gz);
    for t in [10, 20] {
        let (out, s) = decode_fresh_pay_once_stats(&p, gz.len(), t, 256 * 1024).unwrap();
        let n = 1usize << 32;
        assert_eq!(out.len(), n + 123);
        assert!(out[..n].iter().all(|&b| b == b'z'));
        assert_eq!(&out[n..], &[b'!'; 123]);
        assert_eq!(s.members, 1);
        assert!(s.spills > 0);
        println!("{t} threads {s:?}");
    }
}

#[test]
fn long_literal_run_and_exact_max_distance() {
    use upigz_integration_candidate::bitwriter::{wrap_gzip, BitWriter, GzipOpts};
    let mut w = BitWriter::new();
    // Force a continuation with a stored run, a >23-bit literal run,
    // and a final match at the largest representable distance.
    let mut raw: Vec<u8> = (0..32768usize).map(|x| (x * 47) as u8).collect();
    w.stored_block(false, &raw);
    w.put_bits(3, 3);
    for i in 0..(1 << 23) + 373usize {
        let x = (i.wrapping_mul(119) >> 4) as u8;
        w.fixed_lit(x as u16);
        raw.push(x);
    }
    w.fixed_match(258, 32768);
    let from = raw.len() - 32768;
    raw.extend_from_within(from..from + 258);
    w.fixed_lit(256);
    let gz = wrap_gzip(&w.finish(), &raw, &GzipOpts::default());
    let input = pad_input(&gz);
    use fresh_next::pay_once_kernels::*;
    let mut phi = Box::new([0; WINDOW]);
    let mut tok = TokenBuf::with_chunk_cap(65536);
    let mut w = Pass1Worker::new();
    w.run_start(&input, gz.len() - 8, 80, 81, &mut tok, &mut phi)
        .unwrap();
    assert!(!tok.finished);
    // Recovery may transfer the continuation to a different worker.
    Pass1Worker::new()
        .run_continue(&input, gz.len() - 8, u64::MAX, &mut tok, &mut phi)
        .unwrap();
    assert!(tok.finished);
    tok.finalize_cmds();
    let mut out = vec![0; tok.out_len];
    let crc = replay_tokens_k4(&tok, &[0; WINDOW], 0, &mut out).unwrap();
    assert_eq!(crc, crc32fast::hash(&raw));
    assert!(out == raw);
    for t in [10, 20] {
        let (out, _) = decode_fresh_pay_once_stats(&input, gz.len(), t, 160 * 1024).unwrap();
        assert!(out == raw);
    }
}
