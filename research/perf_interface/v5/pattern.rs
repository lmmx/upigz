//! Same conditional loop as CP11. Vary the period, retaining a balanced predictable control.
//! The buffers are alive for every call, with a power-of-two length and a matching mask.
#[allow(dead_code)]
#[path = "../distillate/src/core_branch_probe.rs"]
mod original;
#[allow(dead_code)]
#[path = "../distillate/src/probe.rs"]
mod probe;
use std::hint::black_box;
use std::time::Instant;

fn main() {
    let mut state = 128791519889933333u64;
    let iters = 1u64 << 23;
    for power in [12, 14, 16, 18, 20, 22] {
        let len = 1usize << power;
        let mut random = Vec::with_capacity(len);
        for _ in 0..len {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            random.push((state >> 63) as u8);
        }
        let mut regular = random.clone();
        regular.sort_unstable();
        // Exactly the same count of taken / untaken paths, calls and loop iterations.
        for rep in 0..11 {
            for n in [rep % 2, 1 - rep % 2] {
                let pattern = if n == 0 { &regular } else { &random };
                let start = Instant::now();
                black_box(original::probe_cond_loop(
                    pattern.as_ptr(),
                    (len - 1) as u64,
                    iters,
                ));
                println!("{len} {rep} {n} {iters} {}", start.elapsed().as_nanos());
            }
        }
    }
}
