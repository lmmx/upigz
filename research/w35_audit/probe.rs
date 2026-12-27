// External client only. Run against an archived candidate via probe.sh.
use upigz_w5_candidate::*;

fn main() {
    for file in std::env::args().skip(1) {
        let input = std::fs::read(&file).unwrap();
        let n = input.len();
        let padded = pad_input(&input);
        for t in [1, 3] {
            let fresh = decode_fresh_w5_candidate(&padded, n, t, 65536).map(|(out, len, _)| {
                assert_eq!(len as usize, out.len());
                if file == "reset.gz" {
                    assert_eq!(out, b"AAAA");
                }
                if file == "replan.gz" {
                    assert_eq!(out, std::fs::read("expected").unwrap());
                }
                if file == "threshold.gz" {
                    assert_eq!(out[0], b'A');
                    assert_eq!(out.len(), 131014);
                    assert!(out[1..].iter().all(|&x| x == 0));
                }
                len
            });
            let mut sink = Vec::new();
            let stream = decode_stream_w5_candidate(
                &padded,
                n,
                t,
                65536,
                &mut sink,
                &mut CandidatePools::default(),
            )
            .map(|(len, _)| len);
            println!(
                "{file} t={t} fresh={fresh:?} stream={stream:?} wrote={}",
                sink.len()
            );
            match file.as_str() {
                "reset.gz" => {
                    assert_eq!(fresh.unwrap(), 4);
                    assert!(stream.is_err());
                    assert_eq!(sink, b"A");
                }
                "threshold.gz" | "late.gz" => {
                    assert_eq!(fresh.is_ok(), t == 3);
                    assert!(stream.is_err());
                }
                "replan.gz" => {
                    let expected = std::fs::read("expected").unwrap();
                    assert_eq!(sink, expected);
                    assert_eq!(fresh.unwrap(), expected.len() as u64);
                    assert_eq!(stream.unwrap(), expected.len() as u64);
                }
                "fake_header.gz" => {
                    assert_eq!(fresh.unwrap(), 20);
                    assert_eq!(stream.unwrap(), 20);
                }
                _ => {
                    assert!(fresh.is_err() && stream.is_err());
                    if file == "bad_crc.gz" {
                        assert_eq!(sink, [6]);
                    }
                }
            }
        }
    }
}
