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
