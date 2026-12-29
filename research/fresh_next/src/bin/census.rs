#![forbid(unsafe_code)]
//! Retention census on exact, deterministic compressed cuts. No timings.
use fresh_next::pay_once_kernels::*;
use upigz_w5_candidate::{
    pad_input,
    repairs::repaired_gzip::{parse_header_bounded, verify_trailer_bounded},
};

const FORMATS: [(usize, usize); 5] = [(15, 5), (15, 6), (15, 7), (14, 6), (13, 6)];

fn main() {
    let a: Vec<_> = std::env::args().collect();
    let [_, file, kib, reference] = a.as_slice() else {
        panic!("FILE KiB REF")
    };
    let raw = std::fs::read(reference).unwrap();
    let gz = std::fs::read(file).unwrap();
    let mut bp = parse_header_bounded(&gz, 0, gz.len()).unwrap() as u64 * 8;
    let end = gz.len() - 8;
    let padded = pad_input(&gz);
    drop(gz);
    let cb: usize = kib.parse::<usize>().unwrap() * 1024;
    let mut p1 = Pass1Worker::new();
    let mut tok = TokenBuf::with_chunk_cap(cb);
    let (mut prev, mut next) = (Box::new([0u8; WINDOW]), Box::new([0u8; WINDOW]));
    let mut hist = 0;
    let mut n = 0;
    let mut output = vec![0u8; raw.len()];
    let mut h = crc32fast::Hasher::new();
    let mut index = 0;
    loop {
        p1.start_held(&padded, end, bp, bp + 8 * cb as u64, &mut tok)
            .unwrap();
        tok.finalize_cmds();
        let mut fits = [0usize; FORMATS.len()];
        let mut literals = [0usize; 10];
        let mut matches = [0usize; 9];
        let mut same_distance = 0;
        let mut last_d = 0;
        let mut literal_count = 0;
        for &v in &tok.cmds {
            if v >= LIT_ONLY_TAG {
                literals[9] += 1;
                literal_count += (v & MAX_LIT_ONLY) as usize;
                continue;
            }
            let run = (v >> 23) as usize;
            let m = ((v >> 15) & 255) as usize;
            let d = (v & 0x7fff) as usize + 1;
            literal_count += run;
            literals[run.min(8)] += 1;
            matches[m.checked_ilog2().map_or(0, |x| x as usize + 1)] += 1;
            if last_d == d {
                same_distance += 1;
            }
            last_d = d;
            for (idx, (ds, ls)) in FORMATS.into_iter().enumerate() {
                // Remaining high bits encode the literal count. Reserve
                // all ones in this field for an escaped u32 command.
                if d <= 1 << ds && m < 1 << ls && run < (1 << (24 - ds - ls)) - 1 {
                    fits[idx] += 1;
                }
            }
        }
        assert_eq!(literal_count, tok.lits_len);
        let to = n + tok.out_len;
        let crc = replay_tokens_k4(&tok, &prev, hist, &mut output[n..to]).unwrap();
        h.combine(&crc32fast::Hasher::new_with_initial_len(
            crc,
            tok.out_len as u64,
        ));
        hist = p1.resolve_held(&prev, hist, &mut next);
        std::mem::swap(&mut prev, &mut next);
        assert_eq!(&prev[WINDOW - hist..], &raw[to - hist..to]);
        assert_eq!(&output[n..to], &raw[n..to]);
        assert!(tok.end_bitpos > bp);
        println!(
            r#"{{"index":{index},"from_bit":{bp},"to_bit":{},"bytes":{},"literal_bytes":{},"commands":{},"same_distance":{same_distance},"lit_runs":{literals:?},"lengths":{matches:?},"fits":{fits:?},"lit_cap":{},"cmd_cap":{}}}"#,
            tok.end_bitpos,
            tok.out_len,
            tok.lits_len,
            tok.cmds.len(),
            tok.lits.capacity(),
            tok.cmds.capacity()
        );
        n = to;
        index += 1;
        bp = tok.end_bitpos;
        if tok.finished {
            break;
        }
    }
    assert_eq!(bp, 8 * end as u64);
    assert_eq!(n, raw.len());
    verify_trailer_bounded(&padded, end, end + 8, h.finalize(), n as u32).unwrap();
}
