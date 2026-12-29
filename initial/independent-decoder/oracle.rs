// Strict differential helper. Each transaction has input and reference bytes supplied by the Python controller.
// Unknown outcome (0xffff_ffff) means the oracle rejected the member chain, so a decoder error is required.
use std::io::{self, Read};
use upigz_m3a_repaired::{decode_fresh, pad_input, Repairs};

fn u32r(input: &mut impl Read) -> u32 {
    let mut b = [0u8; 4];
    input.read_exact(&mut b).unwrap();
    u32::from_le_bytes(b)
}
fn buf(input: &mut impl Read, n: u32) -> Vec<u8> {
    let mut out = vec![0u8; n as usize];
    input.read_exact(&mut out).unwrap();
    out
}

fn main() {
    let probe = std::thread::Builder::new().spawn(|| 1u8);
    let allowed = probe.is_ok();
    if let Ok(h) = probe {
        assert_eq!(h.join().unwrap(), 1);
    }
    println!("spawn={allowed}");
    let mut input = io::stdin().lock();
    let mut total = 0u64;
    loop {
        let n = u32r(&mut input);
        if n == u32::MAX {
            break;
        }
        let raw_len = u32r(&mut input);
        let t = u32r(&mut input) as usize;
        let k = u32r(&mut input) as usize;
        let mode = u32r(&mut input);
        let padding = u32r(&mut input);
        let members = u32r(&mut input) as usize;
        let gz = buf(&mut input, n);
        let oracle = if raw_len == u32::MAX {
            None
        } else {
            Some(buf(&mut input, raw_len))
        };
        let mut padded = pad_input(&gz);
        if padding != 0 {
            match padding {
                1 => padded[gz.len()..].fill(0xff),
                2 => padded[gz.len()..gz.len() + 3].copy_from_slice(&[0x1f, 0x8b, 8]),
                3 => {
                    padded.pop();
                }
                _ => panic!(),
            }
        }
        let mut repairs = Repairs::default();
        if mode & 1 != 0 {
            repairs.member_horizon = false;
        }
        if mode & 2 != 0 {
            repairs.stored_after = None;
        }
        let got = decode_fresh(&padded, gz.len(), t, k, repairs);
        match (oracle, got) {
            (Some(want), Ok((actual, st))) => {
                assert!(want == actual, "mismatched bytes at request {total}");
                assert_eq!(st.members, members,"member count at {total}");
                assert_eq!(st.out_bytes, want.len() as u64,"output count at {total}");
                assert!(st.chunks_found>=st.chunks_kept && st.chunks_kept>=st.stretches && st.stretches>=st.members);
                println!("ok {} {} {} {} {}", st.members, st.stretches, st.chunks_found, st.chunks_kept, st.fp_recoveries)
            }
            (None, Err(e)) => println!("error {e}"),
            (Some(_),Err(e)) => panic!("valid stream rejected at {total} {t}T {k}B mode={mode} pad={padding} n={n}: {e}"),
            (None, Ok((out, st))) => panic!("invalid stream accepted at {total}: {t}T {k}B mode={mode} pad={padding} n={n} out={} {st:?}",out.len()),
        }
        total += 1;
    }
    println!("done {total}");
}
