//! Inserted in a private test export. Exercises the real ordered fresh pipeline.
use super::*;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

static WAITING: AtomicUsize = AtomicUsize::new(0);
static ACTION: AtomicUsize = AtomicUsize::new(0);
static OBSERVED: AtomicUsize = AtomicUsize::new(0);
static GO: AtomicUsize = AtomicUsize::new(0);

pub(super) fn park() {
    WAITING.fetch_add(1, SeqCst);
}

pub(super) fn back() {
    WAITING.fetch_sub(1, SeqCst);
}

pub(super) fn continuing() {
    GO.fetch_add(1, SeqCst);
}

pub(super) fn stall(start: u64) {
    if start != 0 {
        return;
    }
    let action = ACTION.load(SeqCst);
    if action == 0 {
        return;
    }
    // Nothing can commit before this job. All other workers must
    // reach the cap and sleep. No lock held by the test here.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while WAITING.load(SeqCst) < 3 {
        assert!(std::time::Instant::now() < deadline, "no waiters");
        std::thread::yield_now();
    }
    OBSERVED.store(WAITING.load(SeqCst), SeqCst);
    if action == 2 {
        panic!("injected worker unwind");
    }
}

fn stored() -> (Vec<u8>, Vec<u8>, Vec<u64>) {
    let mut input = Vec::new();
    let mut raw = Vec::new();
    let mut starts = Vec::new();
    for i in 0..53_u16 {
        starts.push(input.len() as u64 * 8);
        let len = if i % 7 == 0 { 32769 } else { i * 17 + 46 };
        input.push(u8::from(i == 52));
        input.extend(len.to_le_bytes());
        input.extend((!len).to_le_bytes());
        let bytes = (0..len).map(|j| (i + j) as u8);
        raw.extend(bytes.clone());
        input.extend(bytes);
    }
    starts.push(input.len() as u64 * 8);
    (super::super::pad(&input), raw, starts)
}

struct Trial<'a> {
    padded: &'a [u8],
    raw: &'a [u8],
    starts: &'a [u64],
    threads: usize,
    cap: usize,
    capacity: usize,
}
impl Trial<'_> {
    fn call(&self, scratch: &mut Scratch) -> Result<Stats, Err> {
        let mut stats = Stats::default();
        let mut carry = Carry::new(0);
        let mut out = vec![0x7c; self.capacity];
        let mut o = 0;
        let mut oom = false;
        let room = room_for(self.threads.min(self.cap).min(self.starts.len() - 1) - 1);
        pipeline_fresh(
            self.padded,
            self.starts,
            room.threads + 1,
            &room,
            self.cap,
            &mut out,
            &mut o,
            scratch,
            &mut carry,
            &mut stats,
            &mut oom,
        )?;
        assert!(!oom && carry.finished);
        assert_eq!(carry.at, *self.starts.last().unwrap());
        assert_eq!(carry.out_bytes, self.raw.len() as u64);
        assert_eq!(o, self.raw.len());
        assert_eq!(&out[..o], self.raw);
        assert_eq!(carry.crc.finalize(), crc32fast::hash(self.raw));
        assert_eq!(
            stats.chunks_kept + stats.fp_recoveries,
            self.starts.len() - 1
        );
        Ok(stats)
    }
}

#[test]
fn fresh_wake_progress() {
    let (input, raw, starts) = stored();
    let mut scratch = Scratch::default();
    let mut false_starts = starts.clone();
    // Lose every third true boundary, substituting a cut just inside
    // the previous block. Passing the cut requires a continuation.
    let mut lost = 0;
    for i in (1..starts.len() - 1).step_by(3) {
        false_starts[i] = starts[i - 1] + 40;
        lost += 1;
    }
    let mut bad = input.clone();
    bad[starts[0] as usize] = 7;
    let mut skewed = input.clone();
    skewed[(starts[7] / 8) as usize + 3] ^= 1;
    let mut counts = [0; 5];
    for threads in [1, 2, 4, 10, 16, 20] {
        for cap in [1, 2, 3, threads, threads + 2] {
            for capacity in [0, raw.len() / 2, raw.len()] {
                let case = Trial {
                    padded: &input,
                    raw: &raw,
                    starts: &starts,
                    threads,
                    cap,
                    capacity,
                };
                assert_eq!(case.call(&mut scratch).unwrap().fp_recoveries, 0);
                counts[0] += 1;
                let fp = Trial {
                    starts: &false_starts,
                    ..case
                };
                assert_eq!(fp.call(&mut scratch).unwrap().fp_recoveries, lost);
                counts[1] += 1;
                let damage = Trial {
                    padded: &skewed,
                    ..case
                };
                assert_eq!(damage.call(&mut scratch), Err("stored length mismatch"));
                counts[2] += 1;
                assert_eq!(case.call(&mut scratch).unwrap().fp_recoveries, 0);
                counts[3] += 1;
            }
        }
    }
    assert!(GO.load(SeqCst) >= lost * counts[1]);
    let case = Trial {
        padded: &input,
        raw: &raw,
        starts: &starts,
        threads: 4,
        cap: 5,
        capacity: raw.len(),
    };
    for _ in 0..8 {
        for a in [1, 2, 3] {
            OBSERVED.store(0, SeqCst);
            ACTION.store(a, SeqCst);
            match a {
                1 => assert!(case.call(&mut scratch).is_ok()),
                2 => assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                    || case.call(&mut scratch)
                ))
                .is_err()),
                _ => assert_eq!(
                    Trial {
                        padded: &bad,
                        ..case
                    }
                    .call(&mut scratch),
                    Err("invalid block type")
                ),
            }
            ACTION.store(0, SeqCst);
            assert_eq!(OBSERVED.load(SeqCst), 3);
            assert_eq!(WAITING.load(SeqCst), 0);
            assert!(case.call(&mut scratch).is_ok());
            counts[4] += 1;
        }
    }
    println!(
        "progress clean, false starts, errors, reuse, stalled+reuse {:?} continuations {}",
        counts,
        GO.load(SeqCst)
    );
}
