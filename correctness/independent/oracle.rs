// Strict differential helper. Each transaction has input and reference bytes supplied by the Python controller.
// Unknown outcome (0xffff_ffff) means the oracle rejected the member chain, so a decoder error is required.
use std::io::{self, Read, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use upigz_m3a_repaired::{decode_fresh, decode_stream, pad_input, Repairs, Scratch};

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

struct Fault {
    left: usize,
    unwind: bool,
}
impl Write for Fault {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        if self.left == 0 {
            if self.unwind {
                panic!("sink injection")
            }
            return Err(io::Error::other("sink injection"));
        }
        let n = b.len().min(self.left).min(251);
        self.left -= n;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn main() {
    let mut counts = [0usize; 5];
    let mut scratch = Scratch::default();
    let old = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        if p.payload().downcast_ref::<&str>() != Some(&"sink injection") {
            old(p);
        }
    }));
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
        if mode & 4 != 0 {
            repairs.stored_after = Some(mode as usize >> 8);
        }
        if mode & 16 != 0 {
            repairs.strict_codes = false;
        }
        let got = decode_fresh(&padded, gz.len(), t, k, repairs);
        let cap = [0, t + 2, 1, 5, 2, t, 9][total as usize % 7];
        let needs_worker = got
            .as_ref()
            .is_ok_and(|(_, st)| st.chunks_found > st.stretches);
        if mode & 8 != 0 && (allowed || !needs_worker) {
            assert!(oracle.as_ref().unwrap().len() > 1037);
            for unwind in [false, true] {
                let fault = Fault { left: 1037, unwind };
                let attempt = catch_unwind(AssertUnwindSafe(|| {
                    decode_stream(&padded, gz.len(), t, k, cap, fault, &mut scratch, repairs)
                }));
                if unwind {
                    let pay = attempt.expect_err("sink panic should propagate");
                    assert_eq!(pay.downcast_ref::<&str>(), Some(&"sink injection"));
                    counts[4] += 1;
                } else {
                    assert_eq!(attempt.unwrap(), Err("sink write failed"));
                    counts[3] += 1;
                }
            }
        }
        let mut out = Vec::new();
        let stream = decode_stream(
            &padded,
            gz.len(),
            t,
            k,
            cap,
            &mut out,
            &mut scratch,
            repairs,
        );
        match (&oracle, stream) {
            (Some(want), Ok(st)) => {
                assert!(allowed || !needs_worker);
                assert!(want == &out, "stream mismatch request {total}");
                assert_eq!(st, got.as_ref().unwrap().1, "stats request {total}");
                counts[0] += 1;
            }
            (None, Err("no thread could be started")) if !allowed => counts[2] += 1,
            (None, Err(e)) => {
                assert_ne!(e, "no thread could be started");
                counts[1] += 1;
            }
            (Some(_), Err("no thread could be started")) if !allowed && needs_worker => {
                counts[2] += 1
            }
            (_, res) => {
                panic!("unexpected streaming result at {total}, t={t} k={k} cap={cap}: {res:?}")
            }
        }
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
    assert_eq!(counts[..3].iter().sum::<usize>(), total as usize);
    eprintln!(
        "stream exact={} rejected={} no_worker={} sink_error={} sink_panic={}",
        counts[0], counts[1], counts[2], counts[3], counts[4]
    );
    println!("done {total}");
}
