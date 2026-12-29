// Successor-specific reverse extraction from the split M3 tape.
// Logical payload counters only. No decoder timing.
use super::*;
const NIL: u16 = u16::MAX;
const R: usize = 2 * W;
const ONLY: u32 = 511 << 23;

struct Tape {
    cmd: Vec<u32>,
    lit: Vec<u8>,
    n: usize,
}

fn unpack(x: u32) -> (usize, usize, usize) {
    if x >= ONLY {
        ((x - ONLY) as usize, 0, 1)
    } else {
        (
            (x >> 23) as usize,
            ((x >> 15) & 255) as usize + 3,
            (x & 32767) as usize + 1,
        )
    }
}

impl Tape {
    fn build(raw: &[u8], events: &[Event]) -> Self {
        let mut cmd = Vec::new();
        let mut lit = Vec::new();
        let mut p = 0;
        for &(q, l, d) in events.iter().chain([(raw.len(), 0, 0)].iter()) {
            lit.extend_from_slice(&raw[p..q]); // literal/stored gap from checked trace
            let mut z = q - p;
            while z > 510 || (l == 0 && z != 0) {
                let m = z.min((1 << 23) - 1);
                cmd.push(ONLY + m as u32);
                z -= m;
            }
            if l != 0 {
                cmd.push(((z << 23) | ((l - 3) << 15) | (d - 1)) as u32);
            }
            p = q + l;
        }
        Self { cmd, lit, n: p }
    }
    fn bytes(&self) -> usize {
        4 * self.cmd.len() + self.lit.len()
    }

    // Only prefix match metadata. Include tokens crossing the horizon.
    fn demand(&self) -> (Vec<usize>, usize, usize) {
        let mut bits = [0u64; W / 64];
        let (mut p, mut scanned, mut sets) = (0, 0, 0);
        for &x in &self.cmd {
            if p >= W {
                break;
            }
            scanned += 1;
            let (z, l, d) = unpack(x);
            p += z;
            if p < d {
                let first = W + p - d;
                for j in first..(first + l).min(W) {
                    sets += 1;
                    bits[j / 64] |= 1 << (j % 64);
                }
            }
            p += l;
        }
        let mut ids = vec![];
        for (i, mut word) in bits.into_iter().enumerate() {
            while word != 0 {
                ids.push(64 * i + word.trailing_zeros() as usize);
                word &= word - 1;
            }
        }
        (ids, scanned, sets)
    }

    fn replay(&self, from: usize, mut a: Vec<u16>, mut lp: usize) -> Vec<u16> {
        for &x in &self.cmd[from..] {
            let (z, l, d) = unpack(x);
            a.extend(self.lit[lp..lp + z].iter().map(|&x| x as u16));
            lp += z;
            for _ in 0..l {
                let s = a[a.len() - d];
                assert_ne!(s, NIL);
                a.push(s);
            }
        }
        assert_eq!(lp, self.lit.len());
        a
    }
}

#[derive(Default)]
struct Work {
    reads: usize,
    words: usize,
    hits: usize,
    moves: usize,
    merges: usize,
    literals: usize,
    roots: usize,
}

// At a reverse boundary p, live source positions are in [p-W,p).
// During a match allow the union of the two windows (width <= W+258).
// One linked list per position contains the indices of all requests it satisfies.
struct Live {
    bits: Vec<u64>,
    head: Vec<u16>,
    tail: Vec<u16>,
    next: Vec<u16>,
    out: Vec<u16>,
    groups: usize,
}

impl Live {
    fn new(n: usize) -> Self {
        Self {
            bits: vec![0; R / 64],
            head: vec![0; R],
            tail: vec![0; R],
            next: vec![NIL; n],
            out: vec![NIL; n],
            groups: 0,
        }
    }
    fn put(&mut self, p: usize, h: u16, t: u16) -> bool {
        let i = p % R;
        let bit = 1 << (i % 64);
        let merge = self.bits[i / 64] & bit != 0;
        if merge {
            self.next[self.tail[i] as usize] = h;
        } else {
            self.groups += 1;
            self.head[i] = h;
            self.bits[i / 64] |= bit;
        }
        self.tail[i] = t;
        merge
    }
    fn drain(
        &mut self,
        lo: usize,
        hi: usize,
        w: &mut Work,
        mut visit: impl FnMut(&mut Self, usize, u16, u16, &mut Work),
    ) {
        // Literal gaps may be arbitrarily long. Only their last window can be live.
        let mut p = lo.max(hi.saturating_sub(W));
        while p < hi && self.groups != 0 {
            let len = (hi - p).min(64 - p % 64);
            let i = p % R / 64;
            let mut bits = self.bits[i] & ((u64::MAX >> (64 - len)) << (p % 64));
            self.bits[i] &= !bits;
            w.words += 1;
            while bits != 0 {
                let q = p / 64 * 64 + bits.trailing_zeros() as usize;
                bits &= bits - 1;
                self.groups -= 1;
                visit(self, q, self.head[q % R], self.tail[q % R], w);
            }
            p += len;
        }
    }
    fn resolve(&mut self, mut h: u16, v: u16) {
        while h != NIL {
            let j = h as usize;
            self.out[j] = v;
            h = self.next[j];
        }
    }
}

fn trace(t: &Tape, ids: &[usize], from: usize, cut: usize) -> (Vec<u16>, Work) {
    let mut live = Live::new(ids.len());
    for (i, &j) in ids.iter().enumerate() {
        assert!(!live.put(t.n + j, i as u16, i as u16));
    }
    let (mut p, mut lp) = (W + t.n, t.lit.len());
    let mut w = Work::default();
    for &x in t.cmd[from..].iter().rev() {
        if live.groups == 0 {
            break;
        }
        w.reads += 1;
        let (z, l, d) = unpack(x);
        let before = w.moves + w.literals;
        p -= l;
        live.drain(p, p + l, &mut w, |s, q, h, tail, w| {
            w.moves += 1;
            if s.put(p - d + (q - p) % d, h, tail) {
                w.merges += 1;
            }
        });
        p -= z;
        lp -= z;
        live.drain(p, p + z, &mut w, |s, q, h, _, w| {
            w.literals += 1;
            s.resolve(h, t.lit[lp + (q - p)] as u16);
        });
        w.hits += usize::from(before < w.moves + w.literals);
    }
    if live.groups != 0 {
        assert_eq!(p, W + cut);
        live.drain(cut, p, &mut w, |s, q, h, _, w| {
            w.roots += 1;
            s.resolve(h, (256 + q - cut) as u16);
        });
    }
    assert_eq!(live.groups, 0);
    assert_eq!(w.roots + w.literals + w.merges, ids.len());
    assert!(!live.out.contains(&NIL));
    (live.out, w)
}

pub fn header(f: &mut std::fs::File) {
    writeln!(f,"stream,kib,i,mode,n,cmds,lits,tape,next_tape,next_n,discover,sets,cut,cut_cmd,d,reads,words,hits,moves,merges,lit_hits,roots,refs,keys").unwrap();
}

// Give each positive cut exactly one late batch. Substitute all early
// literals through successive zero-cut views; record first complete bypass.
fn release(
    f: &mut std::fs::File,
    i: usize,
    label: &str,
    ids: &[usize],
    view: Option<&[u16]>,
    chunks: &[Chunk],
) {
    let mut late = vec![None; W];
    for (k, &j) in ids.iter().enumerate() {
        late[j] = Some(view.is_none_or(|v| v[k] >= 256));
    }
    for j in i + 1..chunks.len() {
        let mut count = 0;
        let mut unbound = 0;
        let mut dependent = 0;
        for (k, u) in chunks[j].uses.iter().enumerate() {
            if u.count > 0 {
                count += 1;
                if late[k].unwrap() {
                    unbound += 1;
                    dependent += u.count;
                }
            }
        }
        writeln!(f, "{i},{label},{j},{count},{unbound},{dependent}").unwrap();
        if unbound == 0 || j + 1 == chunks.len() {
            break;
        }
        // Need only the next demanded slots. A full-length producer's
        // marker sources belong to its body demand, even in the sparse case.
        let mut next = vec![None; W];
        for (k, u) in chunks[j + 1].uses.iter().enumerate() {
            if u.count > 0 {
                let s = chunks[j].win[k];
                next[k] = Some(s >= 256 && late[s as usize - 256].unwrap());
            }
        }
        late = next;
    }
}

pub fn price(
    f: &mut std::fs::File,
    name: &str,
    kib: usize,
    raw: &[u8],
    cs: &[ChunkRange],
    chunks: &[Chunk],
) {
    let mut diag = (name == "wd-256" && kib == 1024).then(|| {
        let mut file = std::fs::File::create("release.csv").unwrap();
        writeln!(file, "i,mode,body,requests,late,dependent").unwrap();
        file
    });
    let tapes: Vec<_> = cs
        .iter()
        .zip(chunks)
        .map(|(c, a)| Tape::build(&raw[c.raw_start..c.raw_start + c.raw_len], &a.events))
        .collect();
    if diag.is_some() {
        let start = cs[5].raw_start;
        witness(
            &tapes[3],
            &tapes[4],
            &tapes[5],
            &raw[start..start + cs[5].raw_len],
        );
    }
    for i in 1..cs.len() - 1 {
        let (a, b) = (&tapes[i], &tapes[i + 1]);
        let start = cs[i].raw_start;
        let end = start + a.n;
        assert!(start >= W && a.n >= W && b.n >= W);
        let (d, discover, sets) = b.demand();
        assert_eq!(
            d,
            chunks[i + 1]
                .uses
                .iter()
                .enumerate()
                .filter_map(|(j, u)| (u.count != 0).then_some(j))
                .collect::<Vec<_>>()
        );
        if let Some(f) = diag.as_mut() {
            release(f, i, "end", &d, None, chunks);
        }
        let full: Vec<_> = (0..W).collect();
        let (mut cut, mut from, mut lp) = (0, 0, 0);
        for (mode, q) in [
            ("full", 0),
            ("selected", 0),
            ("q1", 1),
            ("q2", 2),
            ("q3", 3),
        ] {
            // Producer knows the target after parsing. Cost model below charges
            // boundary discovery separately from this forward oracle walk.
            while 4 * cut < q * a.n {
                let (z, l, _) = unpack(a.cmd[from]);
                from += 1;
                cut += z + l;
                lp += z;
            }
            let ids = if mode == "full" { &full } else { &d };

            let (out, w) = trace(a, ids, from, cut);
            if q > 0 {
                if let Some(f) = diag.as_mut() {
                    release(f, i, mode, ids, Some(&out), chunks);
                }
            }
            let fresh;
            let win = if q == 0 {
                &chunks[i].win[..]
            } else {
                fresh = a.replay(from, markers(), lp);
                &fresh[fresh.len() - W..]
            };
            let mut history = vec![NIL; W];
            let key_count = layouts(&out);
            let mut refs = 0;
            for (&j, &v) in ids.iter().zip(&out) {
                assert_eq!(v, win[j]);
                refs += usize::from(v >= 256);

                history[j] = if v < 256 {
                    v
                } else {
                    raw[start + cut - W + (v as usize - 256)] as u16
                };
                assert_eq!(history[j], raw[end - W + j] as u16);
            }
            let actual = b.replay(0, history, 0);
            assert!(actual[W..]
                .iter()
                .copied()
                .eq(raw[end..end + b.n].iter().map(|&x| x as u16)));
            let (scan, tries) = if mode == "full" {
                (0, 0)
            } else {
                (discover, sets)
            };
            writeln!(f,"{name},{kib},{i},{mode},{},{},{},{},{},{},{scan},{tries},{cut},{from},{},{},{},{},{},{},{},{},{refs},{}",a.n,a.cmd.len(),a.lit.len(),a.bytes(),b.bytes(),b.n,ids.len(),w.reads,w.words,w.hits,w.moves,w.merges,w.literals,w.roots,key_count).unwrap();
        }
    }
}

// Exercise the four lossless field sets at full width. Each array has an
// externally supplied length (d = request count, also known at consumption).
fn layouts(v: &[u16]) -> usize {
    let mut shape = vec![0u8; v.len().div_ceil(8)];
    let (mut lits, mut refs, mut hi, mut lo) = (vec![], vec![], vec![], vec![]);
    let mut dict = vec![NIL; W + 256];
    let mut keys = vec![];
    for (j, &x) in v.iter().enumerate() {
        lo.push(x as u8);
        hi.push((x >> 8) as u8);
        if x >= 256 {
            refs.push(x);
            shape[j / 8] |= 1 << (j % 8);
        } else {
            lits.push(x as u8);
        }
        if dict[x as usize] == NIL {
            dict[x as usize] = keys.len() as u16;
            keys.push(x);
        }
    }
    let wide = keys.len() > 256;
    let mut codes = vec![];
    for &x in v {
        let b = dict[x as usize].to_le_bytes();
        codes.push(b[0]);
        if wide {
            codes.push(b[1]);
        }
    }
    let (mut l, mut r) = (0, 0);
    for j in 0..v.len() {
        let c = if wide {
            u16::from_le_bytes([codes[2 * j], codes[2 * j + 1]])
        } else {
            codes[j] as u16
        };
        assert_eq!(keys[c as usize], v[j]);
        assert_eq!(u16::from_le_bytes([lo[j], hi[j]]), v[j]);
        let mark = shape[j / 8] >> (j % 8) & 1 != 0;
        assert_eq!(mark, hi[j] != 0);
        let s = if mark {
            r += 1;
            refs[r - 1]
        } else {
            l += 1;
            lits[l - 1] as u16
        };
        assert_eq!(s, v[j]);
    }
    keys.len()
}

// Construct the early seed for body 5 using only tapes 3,4 and discovery
// from 5. No bytes of the incoming history are supplied to either trace.
fn witness(a: &Tape, b: &Tape, c: &Tape, expected: &[u8]) {
    let (mut p, mut k) = (0, 0);
    while 2 * p < a.n {
        let (z, l, _) = unpack(a.cmd[k]);
        p += z + l;
        k += 1;
    }
    let (d, _, _) = b.demand();
    let (e, _, _) = c.demand();
    let (s, _) = trace(a, &d, k, p);
    let (t, _) = trace(b, &e, 0, 0);
    let mut early = vec![NIL; W];
    let mut late = 0;
    for (&j, v) in d.iter().zip(s) {
        if v < 256 {
            early[j] = v;
        } else {
            late += 1;
        }
    }
    assert_eq!(late, 163);
    let mut seed = vec![NIL; W];
    let mut gathers = 0;
    for (&j, v) in e.iter().zip(t) {
        let x = apply(&early, v);
        gathers += usize::from(v >= 256);
        assert!(x < 256);
        seed[j] = x;
    }
    assert_eq!((p, gathers), (3388136, 1019));
    let actual = c.replay(0, seed, 0);
    assert!(actual[W..]
        .iter()
        .copied()
        .eq(expected.iter().map(|&x| x as u16)));
    let (d, e, n) = (d.len(), e.len(), c.n);
    std::fs::write("witness",format!("3 @ {p} -> 4: {late}/{d} late. 4 -> 5: {gathers} gathers, 0/{e} late. {n} bytes exact.\n")).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reverse_controls() {
        // Check actual tape code on short carries, overlap through marker and
        // literal seeds, wrap, maximal length/distance and a long stored gap.
        let full: Vec<_> = (0..W).collect();
        let sparse: Vec<_> = (0..W).step_by(47).collect();
        for d in [1, 2, 3, 12, 257, W] {
            for n in [0, 1, 128, 399] {
                let mut events = vec![];
                let mut len = 1;
                for i in 0..n {
                    if i == 27 {
                        len += 2 * W + 9;
                    }
                    events.push((len, 258, d));
                    len += 258;
                }
                let t = Tape::build(&vec![7; len], &events);
                let out = t.replay(0, markers(), 0);
                let used: std::collections::BTreeSet<_> = out[W..]
                    .iter()
                    .filter(|&&s| s >= 256)
                    .map(|&s| s as usize - 256)
                    .collect();
                assert_eq!(t.demand().0, used.into_iter().collect::<Vec<_>>());
                for ids in [&full, &sparse, &vec![]] {
                    let (v, _) = trace(&t, ids, 0, 0);
                    assert!(v.iter().copied().eq(ids.iter().map(|&j| out[t.n + j])));
                    layouts(&v);
                }
            }
        }
    }
}
