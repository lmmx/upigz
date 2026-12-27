//! Fold a Lackey instruction + memory stream, never its execution time. Reuse the original
//! CFAR projectors. Keep a uniform reservoir of complete, contiguous dynamic code windows.
#![forbid(unsafe_code)]
#[allow(dead_code)]
#[path = "../distillate/src/branch_trace.rs"]
mod branch_trace;
use branch_trace::{StaticBranchMap, StreamingBranchSim};
use projectors::cache::{Hierarchy, Machine, Policy, Prefetch};
use std::io::{self, BufRead};
use std::path::Path;

const SPAN: usize = 2048;
const KEEP: usize = 8;
#[derive(Clone, Default)]
struct Sample {
    n: u64,
    count: u64,
    buf: Vec<u32>,
    windows: Vec<Vec<u32>>,
}

impl Sample {
    fn put(&mut self, vma: u32, state: &mut u64) {
        self.n += 1;
        self.buf.push(vma);
        if self.buf.len() == SPAN {
            self.count += 1;
            *state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let k = ((*state as u128 * self.count as u128) >> 64) as usize;
            if self.windows.len() < KEEP {
                self.windows.push(self.buf.clone());
            } else if k < KEEP {
                self.windows[k].copy_from_slice(&self.buf);
            }
            self.buf.clear();
        }
    }
}

// Loads at the same level in a ROB-sized group share a fill window, up to the LFB limit.
// Separate isolated load misses from streams (adjacent lines seen within 128 instructions).
#[derive(Default, Clone)]
struct Misses {
    loads: [u64; 4],
    stores: [u64; 4],
    irregular: [u64; 4],
    waves: [u64; 4],
    last: [u64; 4],
    in_wave: [usize; 4],
}

struct Case {
    h: Hierarchy,
    window: u64,
    lfb: usize,
    stats: Vec<Misses>,
}

impl Case {
    fn new(m: Machine, window: u64, lfb: usize, n: usize) -> Self {
        Self {
            h: Hierarchy::new(m, 1, Prefetch::Stream, 4091, Policy::Lru),
            window,
            lfb,
            stats: vec![Misses::default(); n],
        }
    }
    fn visit(&mut self, id: usize, clk: u64, line: u64, store: bool, stream: bool) {
        let key = self.h.phys_line(0, line * 64, true);
        let level = self.h.access(0, key, store) as usize - 1;
        let st = &mut self.stats[id];
        if store {
            st.stores[level] += 1;
            return;
        }
        st.loads[level] += 1;
        if !stream && level > 0 {
            st.irregular[level] += 1;
            if st.in_wave[level] == 0
                || clk - st.last[level] >= self.window
                || st.in_wave[level] >= self.lfb
            {
                st.last[level] = clk;
                st.waves[level] += 1;
                st.in_wave[level] = 0;
            }
            st.in_wave[level] += 1;
        }
    }
}

fn address(line: &[u8]) -> (u64, u64) {
    let mut x = 0;
    let mut pos = 3;
    for &c in &line[3..] {
        pos += 1;
        if c == b',' {
            break;
        }
        x = x * 16
            + match c {
                b'0'..=b'9' => c - b'0',
                b'a'..=b'f' => c - b'a' + 10,
                b'A'..=b'F' => c - b'A' + 10,
                _ => panic!("bad address"),
            } as u64;
    }
    let mut len = 0;
    for &c in &line[pos..] {
        if !c.is_ascii_digit() {
            break;
        }
        len = len * 10 + (c - b'0') as u64;
    }
    assert!(len > 0);
    (x, len)
}

fn main() {
    let a: Vec<_> = std::env::args().collect();
    let [_, file, syms] = a.as_slice() else {
        panic!("BINARY RANGES")
    };
    let map = StaticBranchMap::from_binary(Path::new(file));
    let mut sim = StreamingBranchSim::new(&map);
    let mut names = vec!["other".to_owned()];
    let mut table = vec![0u8; map.text_vma_end as usize];
    for l in std::fs::read_to_string(syms).unwrap().lines() {
        let w: Vec<_> = l.split_whitespace().collect();
        let lo: usize = w[1].parse().unwrap();
        let hi: usize = w[2].parse().unwrap();
        let idx = names.len();
        assert!(!names.iter().any(|x| x == w[0]));
        names.push(w[0].into());
        assert!(table[lo..hi].iter().all(|x| *x == 0));
        table[lo..hi].fill(idx.try_into().unwrap());
    }
    let n = names.len();
    let solo = Machine::i9_10900k();
    // Capacity proxy for a symmetric pair, sharing the private caches and fill buffers.
    let mut twin = solo.clone();
    twin.l1.bytes /= 2;
    twin.l1.ways /= 2;
    twin.l2.bytes /= 2;
    twin.l2.ways /= 2;
    let mut vm = solo.clone();
    vm.l2.bytes = 1 << 20;
    vm.l2.ways = 8;
    vm.l3.bytes = 32 << 20;
    vm.inclusive_l3 = false;
    let mut cases = [
        Case::new(solo, 128, 12, n),
        Case::new(twin, 64, 6, n),
        Case::new(vm, 128, 16, n),
    ];
    let mut sample = vec![Sample::default(); n];
    let (mut stage, mut clk, mut state) = (0, 0u64, 99u64);
    let mut recent = vec![(u64::MAX, 0u64); 65536];
    let mut line = Vec::new();
    let mut input = io::BufReader::with_capacity(1 << 18, io::stdin().lock());
    loop {
        line.clear();
        if input.read_until(b'\n', &mut line).unwrap() == 0 {
            break;
        }
        if line.len() < 6 {
            continue;
        }
        if line.starts_with(b"I  ") {
            let (pc, len) = address(&line);
            if !sim.try_auto_slide_from_start(pc) {
                continue;
            }
            let v = pc.wrapping_sub(sim.pie_slide) as usize;
            let id = table.get(v).copied().unwrap_or(0) as usize;
            if stage != id {
                sample[stage].buf.clear();
            }
            stage = id;
            clk += 1;
            sim.observe_insn(id as u8, pc, len);
            if id > 0 {
                sample[id].put(v as u32, &mut state);
            }
        } else if sim.slide_ready && line[0] == b' ' && matches!(line[1], b'L' | b'M' | b'S') {
            let (addr, len) = address(&line);
            for l in addr / 64..=(addr + len - 1) / 64 {
                let stream = [l.wrapping_sub(1), l + 1].iter().any(|&key| {
                    let (p, i) = recent[(key % 65536) as usize];
                    key == p && clk - i <= 128
                });
                recent[(l % 65536) as usize] = (l, clk);
                for c in &mut cases {
                    if line[1] != b'S' {
                        c.visit(stage, clk, l, false, stream);
                    }
                    if line[1] != b'L' {
                        c.visit(stage, clk, l, true, stream);
                    }
                }
            }
        }
    }
    assert!(sim.slide_ready && sample.iter().any(|x| x.n > 0));
    println!("{}", sim.format_summary_json(&names));
    println!("slide {}", sim.pie_slide);
    for i in 1..n {
        let s = &sample[i];
        if s.n == 0 {
            continue;
        }
        println!("stage {} {} {}", names[i], s.n, s.count);
        for (case, c) in ["i9", "smt", "vm"].iter().zip(&cases) {
            let v = &c.stats[i];
            println!(
                "{} {{\"loads\":{:?},\"stores\":{:?},\"irregular\":{:?},\"waves\":{:?}}}",
                case, v.loads, v.stores, v.irregular, v.waves
            );
        }
        for w in &s.windows {
            println!("window {:?}", w);
        }
    }
}
