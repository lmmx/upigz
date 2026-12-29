// Byte and path parity with fb898e1, outside timing. The caller supplies
// gzip -dc output independently confirmed against the pinned SHA-256.
use std::fs;
use upigz_m3a_repaired as selected;

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let compressed = fs::read(&args[1]).unwrap();
    let padded = selected::pad_input(&compressed);
    let len = compressed.len();
    let expected = fs::read(&args[2]).unwrap();
    let fresh = args[3].parse::<usize>().unwrap() << 10;
    let members = args[4].parse::<usize>().unwrap();
    let mut prior = local_base::Scratch::default();
    let mut current = selected::Scratch::default();
    for threads in [20, 4, 10] {
        let stream = if members == 1 && len >= 6 << 20 && threads >= 10 {
            256 << 10
        } else {
            1 << 20
        };
        macro_rules! check {
            ($decoder:ident, $scratch:ident) => {{
                let repairs = $decoder::Repairs::default();
                let (out, fresh_stats) =
                    $decoder::decode_fresh(&padded, len, threads, fresh, repairs).unwrap();
                assert!(out == expected);
                drop(out);
                let mut out = Vec::with_capacity(expected.len());
                let stream_stats = $decoder::decode_stream(
                    &padded,
                    len,
                    threads,
                    stream,
                    threads + 2,
                    &mut out,
                    &mut $scratch,
                    repairs,
                )
                .unwrap();
                assert!(out == expected);
                for counts in [fresh_stats, stream_stats] {
                    assert_eq!(counts.members, members);
                    assert_eq!(counts.out_bytes, expected.len() as u64);
                }
                format!("{fresh_stats:?} / {stream_stats:?}")
            }};
        }
        let before = check!(local_base, prior);
        let now = check!(selected, current);
        assert_eq!(before, now);
        println!("{threads}T fresh={fresh} stream={stream} {now}");
    }
}
