//! This thread's own processor counters, as one group: cycles, instructions, reference cycles, the
//! four raw events of `UPIGZ_PMC` (`0x...,0x...`), and page faults. User mode only.
//!
//! A group that can't be opened, or that the kernel had to share out in time, is an error: a count that
//! was scaled or never taken must not pass for one that was.
#![allow(missing_docs)]
use perf_event::events::{Hardware, Raw, Software};
use perf_event::{Builder, Counter, Group, ReadFormat};
use std::cell::RefCell;

pub const ON: bool = true;
const N: usize = super::trace::COUNTERS;

struct Pmc {
    group: Group,
    counters: Vec<Option<Counter>>,
}

fn open() -> Pmc {
    let soft = std::env::var_os("UPIGZ_PMC_SOFT").is_some(); // (to test the plumbing in a VM)
    let mut group = Builder::new(Software::DUMMY)
        .read_format(ReadFormat::GROUP | ReadFormat::TOTAL_TIME_ENABLED | ReadFormat::TOTAL_TIME_RUNNING | ReadFormat::ID)
        .build_group()
        .expect("perf group");
    let mut counters = Vec::new();
    for e in [Hardware::CPU_CYCLES, Hardware::INSTRUCTIONS, Hardware::REF_CPU_CYCLES] {
        counters.push((!soft).then(|| group.add(&Builder::new(e)).expect("fixed counter")));
    }
    let raw = std::env::var("UPIGZ_PMC").unwrap_or_default();
    let raw: Vec<u64> = raw
        .split(',')
        .filter(|s| !s.is_empty())
        .map(|s| u64::from_str_radix(s.trim_start_matches("0x"), 16).expect("UPIGZ_PMC"))
        .collect();
    assert!(raw.len() <= 4, "at most four raw events");
    for i in 0..4 {
        counters.push(match raw.get(i) {
            Some(&e) if !soft => Some(group.add(&Builder::new(Raw::new(e))).expect("raw counter")),
            _ => None,
        });
    }
    counters.push(Some(
        group
            .add(Builder::new(Software::PAGE_FAULTS).exclude_kernel(false))
            .or_else(|_| group.add(&Builder::new(Software::PAGE_FAULTS)))
            .expect("page faults"),
    ));
    group.enable().expect("enable");
    Pmc { group, counters }
}

thread_local! {
    static PMC: RefCell<Pmc> = RefCell::new(open());
}

pub fn read() -> [u64; N] {
    PMC.with_borrow_mut(|p| {
        let data = p.group.read().expect("counter read");
        assert_eq!(data.time_enabled(), data.time_running(), "the counters were multiplexed");
        let mut out = [0; N];
        for (o, c) in out.iter_mut().zip(&p.counters) {
            if let Some(c) = c {
                *o = data[c];
            }
        }
        out
    })
}
