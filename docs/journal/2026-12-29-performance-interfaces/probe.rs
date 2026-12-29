#![forbid(unsafe_code)]
#![allow(dead_code)]
mod events;
mod fast;
mod gz;
mod spec;
mod tape;
use gz::ChunkRange;
use spec::WINDOW as W;
use std::io::Write;

type Event = (usize, usize, usize);
thread_local! {
    static EVENTS: std::cell::RefCell<Vec<Event>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn markers() -> Vec<u16> {
    (0..W).map(|i| (256 + i) as u16).collect()
}

fn apply(a: &[u16], s: u16) -> u16 {
    if s < 256 {
        s
    } else {
        a[s as usize - 256]
    }
}

fn compose(a: &[u16], b: &[u16]) -> Vec<u16> {
    b.iter().map(|&s| apply(a, s)).collect()
}

#[derive(Default, Clone, Copy)]
struct Uses {
    count: usize,
    first: usize,
}

struct Chunk {
    win: Vec<u16>,
    uses: Vec<Uses>,
    events: Vec<Event>,
}

fn inspect(data: &[u8], raw: &[u8], c: ChunkRange) -> Chunk {
    let run = events::Spec::default()
        .run(data, c.start, usize::MAX, c.end)
        .unwrap();
    let events = EVENTS.with_borrow_mut(std::mem::take);
    assert_eq!(
        (run.end_bitpos, run.finished, run.out.len()),
        (c.end, c.finished, W + c.raw_len)
    );
    let mut direct = vec![false; W];
    for &(p, l, d) in &events {
        assert!(d <= W && d <= c.raw_start + p);
        if d > p {
            direct[W + p - d..(W + p - d + l).min(W)].fill(true);
        }
    }
    let mut uses = vec![Uses::default(); W];
    for (i, &s) in run.out[W..].iter().enumerate() {
        let b = if s < 256 {
            s as u8
        } else {
            let j = s as usize - 256;
            if uses[j].count == 0 {
                uses[j].first = i;
            }
            uses[j].count += 1;
            raw[(c.raw_start + j).checked_sub(W).unwrap()]
        };
        assert_eq!(b, raw[c.raw_start + i]);
    }
    assert!(direct.iter().zip(&uses).all(|(&d, u)| d == (u.count > 0)));
    Chunk {
        win: run.out[c.raw_len..].to_vec(),
        uses,
        events,
    }
}

// Pull the following body's requests back to the left boundary.
// Retain multiplicity and the first occurrence to distinguish launch from completion.
fn pull(a: &[u16], demand: &[Uses], len: usize) -> (usize, usize, usize, usize, usize, usize) {
    let mut mult = vec![0; W];
    let (mut first, mut requests, mut unbound) = (len, 0, 0);
    for (j, u) in demand.iter().enumerate().filter(|(_, u)| u.count > 0) {
        requests += 1;
        if a[j] >= 256 {
            unbound += 1;
            mult[a[j] as usize - 256] += u.count;
            first = first.min(u.first);
        }
    }
    (
        requests,
        unbound,
        mult.iter().filter(|&&x| x > 0).count(),
        mult.iter().sum(),
        first,
        *mult.iter().max().unwrap(),
    )
}

fn spans(name: &str, kib: usize, data: &[u8], raw: &[u8], cs: &[ChunkRange], chunks: &[Chunk]) {
    for i in 1..cs.len() {
        let end = (i + 16).min(cs.len());
        let last = cs[end.min(cs.len() - 1)];
        // One fresh decode per start. Each intermediate block start indexes
        // exactly the seed+prefix that a shorter stop would have returned.
        let fresh = spec::Spec::default()
            .run(data, cs[i].start, usize::MAX, last.end)
            .unwrap();
        let start = cs[i].raw_start;
        assert_eq!(
            (fresh.end_bitpos, fresh.finished, fresh.out.len()),
            (
                last.end,
                last.finished,
                W + last.raw_start + last.raw_len - start
            )
        );
        let mut a = markers();
        let mut used = vec![false; W];
        let mut prev = W;
        let mut checked = vec![false; W];
        for j in i..end {
            let c = cs[j];
            let len = c.raw_start + c.raw_len - start;
            if j + 1 < cs.len() {
                assert!(fresh.blocks.contains(&(c.end, len)));
            }
            for &s in &fresh.out[W + c.raw_start - start..W + len] {
                if s >= 256 {
                    checked[s as usize - 256] = true;
                }
            }
            for (slot, u) in chunks[j].uses.iter().enumerate() {
                if u.count > 0 && a[slot] >= 256 {
                    used[a[slot] as usize - 256] = true;
                }
            }
            assert_eq!(checked, used);
            a = compose(&a, &chunks[j].win);
            assert_eq!(&a, &fresh.out[len..len + W], "{name}/{kib}/{i}/{j}");
            let mut freq = vec![0usize; W];
            for (t, &s) in a.iter().enumerate() {
                if s >= 256 {
                    freq[s as usize - 256] += 1;
                }
                let pos = start + len + t;
                if pos >= W {
                    let b = if s < 256 {
                        s as u8
                    } else {
                        raw[(start + s as usize - 256).checked_sub(W).unwrap()]
                    };
                    assert_eq!(b, raw[pos - W]);
                } else {
                    assert!(s >= 256 && start + s as usize - 256 < W);
                }
            }
            let rank = freq.iter().filter(|&&x| x != 0).count();
            let runs = freq
                .iter()
                .enumerate()
                .filter(|&(t, &x)| x > 0 && (t == 0 || freq[t - 1] == 0))
                .count();
            assert!(rank <= prev);
            prev = rank;
            let (k, bit, body, maxfan) = (
                j - i + 1,
                cs[i].start,
                used.iter().filter(|&&x| x).count(),
                freq.iter().max().unwrap(),
            );
            print!(
                "{name},{kib},{i},{k},{bit},{},{start},{len},{body},{rank},{runs},{maxfan}",
                c.end
            );
            if let Some(b) = cs.get(j + 1) {
                let n = b.raw_len;
                let (d, m, r, h, p, f) = pull(&a, &chunks[j + 1].uses, n);
                let body = &fresh.out[W + len..W + len + n];
                let mut counts = vec![0usize; W];
                let mut first = n;
                for (off, &s) in body.iter().enumerate() {
                    if s >= 256 {
                        first = first.min(off);
                        counts[s as usize - 256] += 1;
                    }
                }
                assert_eq!(
                    (r, h, p, f),
                    (
                        counts.iter().filter(|&&v| v != 0).count(),
                        counts.iter().sum(),
                        first,
                        *counts.iter().max().unwrap()
                    )
                );
                println!(",{n},{d},{m},{r},{h},{p},{f}");
            } else {
                println!(",,,,,,,");
            }
        }
    }
}

fn main() {
    let mut cost = std::fs::File::create("cost.csv").unwrap();
    tape::header(&mut cost);
    let mut cells = std::fs::File::create("cells").unwrap();
    println!("stream,kib,i,k,start_bit,end_bit,start_raw,len,body_need,rank,runs,fan,next_len,requests,unbound,roots,dependent,prefix,next_fan");
    for name in ["wd-256", "wd-64", "source", "binary"] {
        let gz = gz::load_gz(&format!("{name}.gz")).unwrap();
        let raw = std::fs::read(name).unwrap();
        for kib in [256, 512, 1024, 2048] {
            let (cs, stats) = gz::find_and_chain(&gz, kib * 1024).unwrap();
            assert_eq!((cs[0].start, cs[0].raw_start), (gz.body as u64 * 8, 0));
            for w in cs.windows(2) {
                assert!(!w[0].finished);
                assert_eq!(
                    (w[0].end, w[0].raw_start + w[0].raw_len),
                    (w[1].start, w[1].raw_start)
                );
            }
            let last = cs.last().unwrap();
            assert!(
                last.finished
                    && last.end == gz.body_end as u64 * 8
                    && last.raw_start + last.raw_len == raw.len()
            );
            let chunks: Vec<_> = cs.iter().map(|&c| inspect(&gz.data, &raw, c)).collect();
            writeln!(
                cells,
                "{name} {} {} {} {} {}",
                kib * 1024,
                cs.len() - 1,
                raw.len() - cs[0].raw_len,
                stats.bits_scanned,
                stats.false_positives
            )
            .unwrap();
            tape::price(&mut cost, name, kib, &raw, &cs, &chunks);
            spans(name, kib, &gz.data, &raw, &cs, &chunks);
        }
    }
}
