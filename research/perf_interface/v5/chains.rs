//! Longest chain and finite-ROB interval on the same dynamic windows as llvm-mca.
//! One pass per window. Symbolic address equality also tracks stores and reloads.
#![forbid(unsafe_code)]
use projectors::asm::parse_line;
use projectors::hazard::{check, Params};
use std::io::{self, BufRead};

fn main() {
    let mut lines = io::stdin().lock().lines().map(Result::unwrap);
    while let Some(header) = lines.next() {
        let mut hdr = header.split_whitespace();
        let n = hdr.next().unwrap().parse::<usize>().unwrap();
        let mut p = Params {
            iterations: 1,
            load_latency: hdr.next().unwrap().parse().unwrap(),
            rob: hdr.next().unwrap().parse().unwrap(),
            ..Default::default()
        };
        let dispatch = hdr.next().unwrap().parse::<f64>().unwrap();
        assert!(n > 0 && dispatch > 0.0 && hdr.next().is_none());
        let mut insns = Vec::with_capacity(n);
        let mut latency = Vec::with_capacity(n);
        for _ in 0..n {
            let row = lines.next().unwrap();
            let (cycles, asm) = row.split_once(' ').unwrap();
            insns.push(parse_line(asm).expect("unparsed instruction"));
            latency.push(cycles.parse().unwrap());
        }
        let path = vec![(0..n).collect()];
        let unlimited = check(&insns, &path, &latency, &p);
        p.width = dispatch;
        let interval = check(&insns, &path, &latency, &p);
        let count = |edge: &str| unlimited.chain.iter().filter(|x| x.edge == edge).count();
        println!(
            "{} {:.4} {} {} {} {}",
            unlimited.recurrence,
            interval.recurrence,
            unlimited.chain.len(),
            count("addr"),
            count("store-forward"),
            count("failed-forward"),
        );
    }
}
