mod fast;
mod m2;
mod m4;

use fast::Decoder as FastDecoder;
use m2::{
    patch_m2a, patch_m2c, resolve_m0, window_map_from_u16_sym, M2Decoder, SparseOut, U16RingDecoder,
};
use m4::{
    compose_dense, compose_sparse_bitmap, compose_sparse_preindexed, scan_blelloch_parallel,
    scan_chunked_parallel, scan_serial_dense, scan_serial_sparse_extract,
    scan_serial_sparse_preindexed, SparseBitmap, SparseIndex, WindowMap, BOT, REF_BASE, WINDOW,
};
use std::time::Instant;

const IN_PAD: usize = 32;

// ---------------------------------------------------------------------------
// Gzip header parsing & block finder (mirroring src/main.rs & src/par.rs)
// ---------------------------------------------------------------------------

fn gz_body(f: &[u8], at: usize) -> usize {
    assert!(
        f[at] == 0x1f && f[at + 1] == 0x8b && f[at + 2] == 8,
        "not gzip at {at}"
    );
    let flg = f[at + 3];
    let mut p = at + 10;
    if flg & 4 != 0 {
        let xlen = u16::from_le_bytes([f[p], f[p + 1]]) as usize;
        p += 2 + xlen;
    }
    for bit in [8u8, 16] {
        if flg & bit != 0 {
            while f[p] != 0 {
                p += 1;
            }
            p += 1;
        }
    }
    if flg & 2 != 0 {
        p += 2;
    }
    p
}

#[inline(always)]
fn precheck(inp: &[u8], bitpos: u64) -> bool {
    let p = (bitpos / 8) as usize;
    let w = u64::from_le_bytes(inp[p..p + 8].try_into().unwrap()) >> (bitpos % 8);
    if w & 0b111 != 0b100 {
        return false;
    }
    let hlit = (w >> 3) & 31;
    let hdist = (w >> 8) & 31;
    if hlit > 29 || hdist > 29 {
        return false;
    }
    let hclen = ((w >> 13) & 15) as usize + 4;
    let p2 = ((bitpos + 17) / 8) as usize;
    let w2 = u64::from_le_bytes(inp[p2..p2 + 8].try_into().unwrap()) >> ((bitpos + 17) % 8);
    let mut count = [0u32; 8];
    for i in 0..hclen {
        count[((w2 >> (3 * i)) & 7) as usize] += 1;
    }
    count[0] = 0;
    let mut left: i32 = 1;
    for c in &count[1..] {
        left = (left << 1) - *c as i32;
        if left < 0 {
            return false;
        }
    }
    left == 0
}

fn find_block(dec: &mut FastDecoder, inp: &[u8], from: u64, to: u64) -> Option<u64> {
    let mut b = from;
    while b < to {
        if precheck(inp, b) && dec.header_ok(inp, b) {
            return Some(b);
        }
        b += 1;
    }
    None
}

struct ChunkDesc {
    start: u64,
    stop: u64,
    out_off: usize,
    out_len: usize,
    prev_win: [u8; WINDOW],
    true_win_after: WindowMap,
}

struct LoadedCorpus {
    inp: Vec<u8>,
    raw: Vec<u8>,
    chunks: Vec<ChunkDesc>, // speculative chunks k >= 1 (with true prior 32 KiB window)
}

fn load_corpus(path: &str, chunk_kib: usize) -> LoadedCorpus {
    let mut inp = std::fs::read(path).expect("read corpus");
    let flen = inp.len();
    inp.resize(flen + IN_PAD, 0);
    let body = gz_body(&inp, 0);
    let body_end = flen - 8;

    let mut fd = FastDecoder::default();
    let mut raw = Vec::new();
    let full = fd
        .run::<u8>(&inp, body as u64 * 8, &mut raw, 0, u64::MAX)
        .expect("full decode");
    assert!(full.finished);
    raw.truncate(full.o);

    let chunk_bytes = chunk_kib * 1024;
    let n0 = ((body_end - body) + chunk_bytes - 1) / chunk_bytes;
    // Match finder candidates against the exact sequential block-start map (also filters
    // any finder false positives identically to chaining).
    let blocks = all_block_starts(&inp, body, raw.len());
    let bmap: std::collections::HashMap<u64, usize> = blocks.iter().copied().collect();
    let mut valid_starts: Vec<(u64, usize)> = vec![(body as u64 * 8, 0)];
    let mut last_bp = body as u64 * 8;
    for k in 1..n0 {
        let from = (body + k * chunk_bytes) as u64 * 8;
        let to = ((body + (k + 1) * chunk_bytes).min(body_end)) as u64 * 8;
        if let Some(bp) = find_block(&mut fd, &inp, from, to) {
            if bp > last_bp {
                if let Some(&off) = bmap.get(&bp) {
                    valid_starts.push((bp, off));
                    last_bp = bp;
                }
            }
        }
    }
    let mut valid_chunks = Vec::new();
    for i in 1..valid_starts.len() {
        let (cur_start, cur_off) = valid_starts[i];
        let (stop, end_off) = if i + 1 < valid_starts.len() {
            valid_starts[i + 1]
        } else {
            (u64::MAX, raw.len())
        };
        let len = end_off - cur_off;
        if cur_off >= WINDOW {
            let mut prev_win = [0u8; WINDOW];
            prev_win.copy_from_slice(&raw[cur_off - WINDOW..cur_off]);
            let true_win_after = WindowMap::from_bytes_tail(&raw[..cur_off + len]);
            valid_chunks.push(ChunkDesc {
                start: cur_start,
                stop,
                out_off: cur_off,
                out_len: len,
                prev_win,
                true_win_after,
            });
        }
    }
    LoadedCorpus {
        inp,
        raw,
        chunks: valid_chunks,
    }
}

/// Extract sequential block starts (bitpos, out_off) by probing using a tiny bit-aligned
/// fixed/stored/dynamic block walker via `spec`-style decoding.
fn all_block_starts(inp: &[u8], body: usize, raw_len: usize) -> Vec<(u64, usize)> {
    // Simple bit-level block start recorder using fast::build tables.
    struct B<'a> {
        inp: &'a [u8],
        pos: usize,
        bb: u64,
        bc: u32,
    }
    impl<'a> B<'a> {
        fn refill(&mut self) {
            let w: [u8; 8] = self.inp[self.pos..self.pos + 8].try_into().unwrap();
            self.bb |= u64::from_le_bytes(w) << self.bc;
            self.pos += (7 - ((self.bc >> 3) & 7)) as usize;
            self.bc |= 56;
        }
        fn take(&mut self, n: u32) -> u32 {
            if self.bc < n {
                self.refill();
            }
            let v = (self.bb & ((1u64 << n) - 1)) as u32;
            self.bb >>= n;
            self.bc -= n;
            v
        }
        fn bitpos(&self) -> u64 {
            self.pos as u64 * 8 - self.bc as u64
        }
    }
    use fast::{build, dist_entry, lit_entry, DB, DIST_ENOUGH, EOB, EXC, INVALID, LB, LIT, LIT_ENOUGH, SUB};
    let mut b = B {
        inp,
        pos: body,
        bb: 0,
        bc: 0,
    };
    let mut lit = vec![INVALID; LIT_ENOUGH];
    let mut dist = vec![INVALID; DIST_ENOUGH];
    let mut o = 0usize;
    let mut blocks = Vec::new();
    loop {
        blocks.push((b.bitpos(), o));
        let last = b.take(1) == 1;
        match b.take(2) {
            0 => {
                let d = b.bc & 7;
                b.take(d);
                let p = b.pos - (b.bc as usize >> 3);
                let len = u16::from_le_bytes([inp[p], inp[p + 1]]) as usize;
                o += len;
                b = B {
                    inp,
                    pos: p + 4 + len,
                    bb: 0,
                    bc: 0,
                };
            }
            1 => {
                let mut l = [0u8; 320];
                l[..144].fill(8);
                l[144..256].fill(9);
                l[256..280].fill(7);
                l[280..288].fill(8);
                l[288..320].fill(5);
                build(&mut lit, &l[..288], LB, lit_entry).unwrap();
                build(&mut dist, &l[288..320], DB, dist_entry).unwrap();
                loop {
                    if b.bc < 48 {
                        b.refill();
                    }
                    let mut e = lit[(b.bb & ((1 << LB) - 1)) as usize];
                    if e & SUB != 0 {
                        b.bb >>= e & 0x3f;
                        b.bc -= e & 0xff;
                        e = lit[((e >> 16) & 0x7fff) as usize
                            + (b.bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize];
                    }
                    let saved = b.bb;
                    b.bb >>= e & 0x3f;
                    b.bc -= e & 0xff;
                    if e & LIT != 0 {
                        o += 1;
                        continue;
                    }
                    if e & EXC != 0 {
                        assert!(e & EOB != 0);
                        break;
                    }
                    let len = (e >> 16) as usize
                        + ((saved & !(u64::MAX << (e & 0x3f))) >> ((e >> 8) & 0xf)) as usize;
                    let mut d = dist[(b.bb & ((1 << DB) - 1)) as usize];
                    if d & SUB != 0 {
                        b.bb >>= d & 0x3f;
                        b.bc -= d & 0xff;
                        d = dist[((d >> 16) & 0x7fff) as usize
                            + (b.bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize];
                    }
                    b.bb >>= d & 0x3f;
                    b.bc -= d & 0xff;
                    o += len;
                }
            }
            2 => {
                let hlit = b.take(5) as usize + 257;
                let hdist = b.take(5) as usize + 1;
                let hclen = b.take(4) as usize + 4;
                const ORD: [usize; 19] = [
                    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
                ];
                let mut pl = [0u8; 19];
                for &i in &ORD[..hclen] {
                    pl[i] = b.take(3) as u8;
                }
                let mut pt = [INVALID; 128];
                build(&mut pt, &pl, 7, |s, l| ((s as u32) << 16) | l).unwrap();
                let total = hlit + hdist;
                let mut l = [0u8; 320];
                let mut i = 0;
                while i < total {
                    if b.bc < 16 {
                        b.refill();
                    }
                    let e = pt[(b.bb & 127) as usize];
                    b.bb >>= e & 0xff;
                    b.bc -= e & 0xff;
                    let s = (e >> 16) as usize;
                    let (v, n) = match s {
                        0..=15 => (s as u8, 1),
                        16 => (l[i - 1], 3 + b.take(2) as usize),
                        17 => (0, 3 + b.take(3) as usize),
                        _ => (0, 11 + b.take(7) as usize),
                    };
                    l[i..i + n].fill(v);
                    i += n;
                }
                build(&mut lit, &l[..hlit], LB, lit_entry).unwrap();
                build(&mut dist, &l[hlit..total], DB, dist_entry).unwrap();
                loop {
                    if b.bc < 48 {
                        b.refill();
                    }
                    let mut e = lit[(b.bb & ((1 << LB) - 1)) as usize];
                    if e & SUB != 0 {
                        b.bb >>= e & 0x3f;
                        b.bc -= e & 0xff;
                        e = lit[((e >> 16) & 0x7fff) as usize
                            + (b.bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize];
                    }
                    let saved = b.bb;
                    b.bb >>= e & 0x3f;
                    b.bc -= e & 0xff;
                    if e & LIT != 0 {
                        o += 1;
                        continue;
                    }
                    if e & EXC != 0 {
                        assert!(e & EOB != 0);
                        break;
                    }
                    let len = (e >> 16) as usize
                        + ((saved & !(u64::MAX << (e & 0x3f))) >> ((e >> 8) & 0xf)) as usize;
                    let mut d = dist[(b.bb & ((1 << DB) - 1)) as usize];
                    if d & SUB != 0 {
                        b.bb >>= d & 0x3f;
                        b.bc -= d & 0xff;
                        d = dist[((d >> 16) & 0x7fff) as usize
                            + (b.bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize];
                    }
                    b.bb >>= d & 0x3f;
                    b.bc -= d & 0xff;
                    o += len;
                }
            }
            _ => panic!("bad block type"),
        }
        if last {
            break;
        }
    }
    assert_eq!(o, raw_len);
    blocks
}

// ---------------------------------------------------------------------------
// Bit writer for crafted raw DEFLATE edge cases (overlap dist=1..12, dist~32768, invalid)
// ---------------------------------------------------------------------------

struct BitWriter {
    out: Vec<u8>,
    bb: u64,
    bc: u32,
}

impl BitWriter {
    fn new() -> Self {
        Self {
            out: Vec::new(),
            bb: 0,
            bc: 0,
        }
    }
    fn put_bits(&mut self, v: u64, n: u32) {
        self.bb |= v << self.bc;
        self.bc += n;
        while self.bc >= 8 {
            self.out.push(self.bb as u8);
            self.bb >>= 8;
            self.bc -= 8;
        }
    }
    fn put_fixed_lit(&mut self, sym: u32) {
        // RFC 1951 fixed Huffman codes (MSB-first, emitted LSB-first)
        let (code, len) = if sym <= 143 {
            (0b0011_0000 + sym, 8)
        } else if sym <= 255 {
            (0b1_1001_0000 + (sym - 144), 9)
        } else if sym <= 279 {
            (sym - 256, 7)
        } else {
            (0b1100_0000 + (sym - 280), 8)
        };
        let rev = (code.reverse_bits()) >> (32 - len);
        self.put_bits(rev as u64, len);
    }
    fn put_fixed_match(&mut self, len: usize, dist: usize) {
        const LEN_BASE: [usize; 29] = [
            3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99,
            115, 131, 163, 195, 227, 258,
        ];
        const LEN_EXTRA: [u32; 29] = [
            0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
        ];
        const DIST_BASE: [usize; 30] = [
            1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025,
            1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
        ];
        const DIST_EXTRA: [u32; 30] = [
            0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12,
            12, 13, 13,
        ];
        let mut li = 28;
        for i in 0..28 {
            if len >= LEN_BASE[i] && len < LEN_BASE[i + 1] {
                li = i;
                break;
            }
        }
        self.put_fixed_lit(257 + li as u32);
        self.put_bits((len - LEN_BASE[li]) as u64, LEN_EXTRA[li]);
        let mut di = 29;
        for i in 0..29 {
            if dist >= DIST_BASE[i] && dist < DIST_BASE[i + 1] {
                di = i;
                break;
            }
        }
        let rev = ((di as u32).reverse_bits()) >> (32 - 5);
        self.put_bits(rev as u64, 5);
        self.put_bits((dist - DIST_BASE[di]) as u64, DIST_EXTRA[di]);
    }
    fn put_fixed_dist_raw(&mut self, dist_code: u32) {
        let rev = (dist_code.reverse_bits()) >> (32 - 5);
        self.put_bits(rev as u64, 5);
    }
    fn finish(mut self) -> Vec<u8> {
        if self.bc > 0 {
            self.out.push(self.bb as u8);
        }
        self.out.resize(self.out.len() + IN_PAD, 0);
        self.out
    }
}

// ---------------------------------------------------------------------------
// Exact verification: edge suite + ALL corpus chunks + M4 laws
// ---------------------------------------------------------------------------

fn verify_one_chunk(
    inp: &[u8],
    start: u64,
    stop: u64,
    prev_win: &[u8; WINDOW],
    want_bytes: &[u8],
    want_map: &WindowMap,
    fd: &mut FastDecoder,
    m2d: &mut M2Decoder,
    rd: &mut U16RingDecoder,
    label: &str,
) {
    let len = want_bytes.len();
    // 1. M0 (u16 full)
    let mut sym: Vec<u16> = (0..WINDOW as u16).map(|i| REF_BASE + i).collect();
    let o0 = fd.run::<u16>(inp, start, &mut sym, WINDOW, stop).unwrap();
    assert_eq!(o0.o - WINDOW, len, "{label}: m0 len");
    let mut map_m0 = WindowMap::zeros();
    window_map_from_u16_sym(&sym, len, &mut map_m0);
    let mut out_m0 = vec![0u8; len];
    resolve_m0(&sym, len, prev_win, &mut out_m0);
    assert!(out_m0 == want_bytes, "{label}: m0 bytes mismatch");
    let mut applied = [0u8; WINDOW];
    map_m0.apply(prev_win, &mut applied).unwrap();
    let mut want_applied = [0u8; WINDOW];
    want_map.apply(prev_win, &mut want_applied).unwrap();
    assert!(applied == want_applied, "{label}: m0 window mismatch");

    // 2. u16_ring (F2 ref)
    let mut map_ring = WindowMap::zeros();
    let (ro, rend, rfin) = rd.run(inp, start, stop, &mut map_ring).unwrap();
    assert_eq!(ro, len, "{label}: u16_ring len");
    assert_eq!(rend, o0.end_bitpos, "{label}: u16_ring end_bitpos");
    assert_eq!(rfin, o0.finished, "{label}: u16_ring finished");
    assert!(map_ring.slots == map_m0.slots, "{label}: u16_ring WindowMap != m0");

    // 3. M2a
    let mut buf = SparseOut::default();
    m2d.run_m2a(inp, start, stop, &mut buf).unwrap();
    assert_eq!(buf.len, len, "{label}: m2a len");
    assert_eq!(buf.end_bitpos, o0.end_bitpos, "{label}: m2a end_bitpos");
    assert_eq!(buf.finished, o0.finished, "{label}: m2a finished");
    let mut map_m2a = WindowMap::zeros();
    m2d.extract_window_map(&buf.out, buf.len, false, &mut map_m2a);
    assert!(map_m2a.slots == map_m0.slots, "{label}: m2a WindowMap != m0");
    let patched = patch_m2a(&mut buf.out, &buf.out_bm, &buf.marker_idx, prev_win);
    assert_eq!(patched, buf.markers, "{label}: m2a patched count");
    assert!(buf.out[..len] == *want_bytes, "{label}: m2a bytes mismatch");

    // 4. M2b
    m2d.run_m2b(inp, start, stop, &mut buf).unwrap();
    assert_eq!(buf.len, len, "{label}: m2b len");
    assert_eq!(buf.end_bitpos, o0.end_bitpos, "{label}: m2b end_bitpos");
    assert_eq!(buf.finished, o0.finished, "{label}: m2b finished");
    let mut map_m2b = WindowMap::zeros();
    m2d.extract_window_map(&buf.out, buf.len, buf.switched_at.is_some(), &mut map_m2b);
    assert!(map_m2b.slots == map_m0.slots, "{label}: m2b WindowMap != m0");
    let patched = patch_m2a(&mut buf.out, &buf.out_bm, &buf.marker_idx, prev_win);
    assert_eq!(patched, buf.markers, "{label}: m2b patched count");
    assert!(buf.out[..len] == *want_bytes, "{label}: m2b bytes mismatch");

    // 5. M2c
    m2d.run_m2c(inp, start, stop, &mut buf).unwrap();
    assert_eq!(buf.len, len, "{label}: m2c len");
    assert_eq!(buf.end_bitpos, o0.end_bitpos, "{label}: m2c end_bitpos");
    assert_eq!(buf.finished, o0.finished, "{label}: m2c finished");
    let mut map_m2c = WindowMap::zeros();
    m2d.extract_window_map(&buf.out, buf.len, false, &mut map_m2c);
    assert!(map_m2c.slots == map_m0.slots, "{label}: m2c WindowMap != m0");
    let patched = patch_m2c(&mut buf.out, &buf.spans, prev_win);
    assert_eq!(patched, buf.markers, "{label}: m2c patched count");
    assert!(buf.out[..len] == *want_bytes, "{label}: m2c bytes mismatch");
}

fn verify_cmd(wd_path: &str, src_path: &str) {
    let mut fd = FastDecoder::default();
    let mut m2d = M2Decoder::default();
    let mut rd = U16RingDecoder::default();

    // Deterministic synthetic window bytes
    let mut win = [0u8; WINDOW];
    for (i, w) in win.iter_mut().enumerate() {
        *w = ((i * 73 + 19) ^ (i >> 5)) as u8;
    }

    // ---- Edge 1: Overlap dist = 1..=12, len = 258 directly referencing unknown window ----
    let mut edge_cases = 0usize;
    for dist in 1..=12usize {
        let mut bw = BitWriter::new();
        bw.put_bits(1, 1); // BFINAL=1
        bw.put_bits(1, 2); // BTYPE=1 (fixed)
        bw.put_fixed_match(258, dist);
        // Mix in a literal + another overlapping match referencing mix of lit & markers
        bw.put_fixed_lit(0x41);
        bw.put_fixed_match(258, dist + 1);
        bw.put_fixed_lit(256); // EOB
        let inp = bw.finish();

        // Ground truth using fast::Decoder::<u8> seeded with `win`.
        let mut full = win.to_vec();
        let o = fd.run::<u8>(&inp, 0, &mut full, WINDOW, u64::MAX).unwrap();
        let want_bytes = &full[WINDOW..o.o];
        let want_map = {
            let mut s: Vec<u16> = (0..WINDOW as u16).map(|i| REF_BASE + i).collect();
            let o0 = fd.run::<u16>(&inp, 0, &mut s, WINDOW, u64::MAX).unwrap();
            let mut m = WindowMap::zeros();
            window_map_from_u16_sym(&s, o0.o - WINDOW, &mut m);
            m
        };
        verify_one_chunk(
            &inp,
            0,
            u64::MAX,
            &win,
            want_bytes,
            &want_map,
            &mut fd,
            &mut m2d,
            &mut rd,
            &format!("edge-overlap-d{dist}"),
        );
        edge_cases += 1;
    }

    // ---- Edge 2: Near-32 KiB ring wraparound distances dist = 32700..=32768, len = 258 ----
    for dist in (32700..=32768).step_by(4).chain(std::iter::once(32767)).chain(std::iter::once(32768)) {
        let mut bw = BitWriter::new();
        bw.put_bits(1, 1);
        bw.put_bits(1, 2);
        // Emit 300 literals first, then match near 32768 (reads markers wrapping near ring boundary!)
        for i in 0..10 {
            bw.put_fixed_lit((0x30 + i) as u32);
        }
        bw.put_fixed_match(258, dist);
        bw.put_fixed_match(258, 32768);
        bw.put_fixed_lit(256);
        let inp = bw.finish();

        let mut full = win.to_vec();
        let o = fd.run::<u8>(&inp, 0, &mut full, WINDOW, u64::MAX).unwrap();
        let want_bytes = &full[WINDOW..o.o];
        let want_map = {
            let mut s: Vec<u16> = (0..WINDOW as u16).map(|i| REF_BASE + i).collect();
            let o0 = fd.run::<u16>(&inp, 0, &mut s, WINDOW, u64::MAX).unwrap();
            let mut m = WindowMap::zeros();
            window_map_from_u16_sym(&s, o0.o - WINDOW, &mut m);
            m
        };
        verify_one_chunk(
            &inp,
            0,
            u64::MAX,
            &win,
            want_bytes,
            &want_map,
            &mut fd,
            &mut m2d,
            &mut rd,
            &format!("edge-dist-{dist}"),
        );
        edge_cases += 1;
    }

    // ---- Edge 3: Chunks < 32 KiB (len = 0, 1, 17, 1000, 32767) ----
    for &clen in &[0usize, 1, 17, 1000, 32767] {
        let data: Vec<u8> = (0..clen).map(|i| (i * 37 + 11) as u8).collect();
        let mut comp = miniz_oxide::deflate::compress_to_vec(&data, 6);
        comp.resize(comp.len() + IN_PAD, 0);
        let want_map = {
            let mut s: Vec<u16> = (0..WINDOW as u16).map(|i| REF_BASE + i).collect();
            let o0 = fd.run::<u16>(&comp, 0, &mut s, WINDOW, u64::MAX).unwrap();
            let mut m = WindowMap::zeros();
            window_map_from_u16_sym(&s, o0.o - WINDOW, &mut m);
            m
        };
        verify_one_chunk(
            &comp,
            0,
            u64::MAX,
            &win,
            &data,
            &want_map,
            &mut fd,
            &mut m2d,
            &mut rd,
            &format!("edge-short-{clen}"),
        );
        edge_cases += 1;
    }

    // ---- Edge 4: Stored + Fixed + Dynamic mixed blocks & M2b dead-marker switch ----
    {
        // Build a 128 KiB raw stream that forces stored(level=0) -> fixed/dynamic transition.
        let mut bw = BitWriter::new();
        // Block 1: stored 40000 bytes (kills ALL 32768 markers -> triggers M2b!)
        bw.put_bits(0, 1); // not final
        bw.put_bits(0, 2); // stored
        let stored_len: u16 = 40000;
        // bitpos is 3 -> align to byte (5 zero bits)
        bw.put_bits(0, 5);
        bw.put_bits(stored_len as u64, 16);
        bw.put_bits((!stored_len) as u64, 16);
        for i in 0..stored_len as usize {
            bw.put_bits(((i * 29 + 5) & 0xff) as u64, 8);
        }
        // Block 2: fixed Huffman with match back into stored block + literal run
        bw.put_bits(1, 1); // final
        bw.put_bits(1, 2); // fixed
        bw.put_fixed_match(258, 100);
        bw.put_fixed_match(258, 3);
        for i in 0..1000 {
            bw.put_fixed_lit(((i * 13) & 0xff) as u32);
        }
        bw.put_fixed_lit(256);
        let inp = bw.finish();

        let mut full = win.to_vec();
        let o = fd.run::<u8>(&inp, 0, &mut full, WINDOW, u64::MAX).unwrap();
        let want_bytes = &full[WINDOW..o.o];
        let want_map = {
            let mut s: Vec<u16> = (0..WINDOW as u16).map(|i| REF_BASE + i).collect();
            let o0 = fd.run::<u16>(&inp, 0, &mut s, WINDOW, u64::MAX).unwrap();
            let mut m = WindowMap::zeros();
            window_map_from_u16_sym(&s, o0.o - WINDOW, &mut m);
            m
        };
        verify_one_chunk(
            &inp,
            0,
            u64::MAX,
            &win,
            want_bytes,
            &want_map,
            &mut fd,
            &mut m2d,
            &mut rd,
            "edge-stored-fixed-dead-marker",
        );
        // Confirm M2b actually switched!
        let mut buf = SparseOut::default();
        m2d.run_m2b(&inp, 0, u64::MAX, &mut buf).unwrap();
        assert_eq!(buf.switched_at, Some(40000), "M2b should switch at end of 40000B stored block");
        edge_cases += 1;
    }

    // ---- Edge 5: Short history (< 32 KiB) & invalid distances ----
    {
        // Invalid distance codes 30 and 31 must return Err in all decoders.
        for bad_dc in [30u32, 31u32] {
            let mut bw = BitWriter::new();
            bw.put_bits(1, 1);
            bw.put_bits(1, 2);
            bw.put_fixed_match(3, 1); // valid prefix
            bw.put_fixed_lit(257); // len 3
            bw.put_fixed_dist_raw(bad_dc);
            bw.put_fixed_lit(256);
            let inp = bw.finish();
            let mut buf = SparseOut::default();
            let mut map = WindowMap::zeros();
            assert!(m2d.run_m2a(&inp, 0, u64::MAX, &mut buf).is_err(), "m2a bad dist {bad_dc}");
            assert!(m2d.run_m2b(&inp, 0, u64::MAX, &mut buf).is_err(), "m2b bad dist {bad_dc}");
            assert!(m2d.run_m2c(&inp, 0, u64::MAX, &mut buf).is_err(), "m2c bad dist {bad_dc}");
            assert!(rd.run(&inp, 0, u64::MAX, &mut map).is_err(), "u16_ring bad dist {bad_dc}");
            edge_cases += 1;
        }
        // Short history invalid distance: chunk at stream offset 100 referencing dist = 101 (into BOT).
        let mut bw = BitWriter::new();
        bw.put_bits(1, 1);
        bw.put_bits(1, 2);
        bw.put_fixed_match(10, 101);
        bw.put_fixed_lit(256);
        let inp = bw.finish();
        let mut buf = SparseOut::default();
        m2d.run_m2a(&inp, 0, u64::MAX, &mut buf).unwrap();
        let mut map = WindowMap::zeros();
        m2d.extract_window_map(&buf.out, buf.len, false, &mut map);
        // Incoming history of 100 bytes -> first 32668 slots are None (BOT).
        let mut opt_win = [None; WINDOW];
        for i in (WINDOW - 100)..WINDOW {
            opt_win[i] = Some(i as u8);
        }
        assert!(map.apply_opt(&opt_win).is_err(), "BOT reference must fail apply_opt");
        edge_cases += 1;
    }

    // ---- Edge 6: Stored + Fixed + Dynamic random fuzz (200 streams, all block starts) ----
    let mut seed = 0x9E3779B97F4A7C15u64;
    let mut rnd = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut fuzz_blocks = 0usize;
    let mut fuzz_short_hist = 0usize;
    for case in 0..200usize {
        let n = 1 + (rnd() % 120_000) as usize;
        let kind = rnd() % 4;
        let mut data = Vec::with_capacity(n);
        while data.len() < n {
            match kind {
                0 => data.push(rnd() as u8),
                1 => data.push(b'a' + (rnd() % 16) as u8),
                2 => {
                    let b = rnd() as u8;
                    let r = 1 + rnd() % 300;
                    data.extend(std::iter::repeat(b).take(r as usize));
                }
                _ => {
                    let p = 1 + (rnd() % 12) as usize;
                    let r = 3 + (rnd() % 300) as usize;
                    if data.len() > p {
                        for _ in 0..r {
                            let v = data[data.len() - p];
                            data.push(v);
                        }
                    } else {
                        data.push(rnd() as u8);
                    }
                }
            }
        }
        data.truncate(n);
        let level = (rnd() % 11) as u8;
        let mut comp = miniz_oxide::deflate::compress_to_vec(&data, level);
        comp.resize(comp.len() + IN_PAD, 0);
        let blocks = all_block_starts(&comp, 0, data.len());
        for (bp, outpos) in blocks {
            let mut prev = [0u8; WINDOW];
            let take = outpos.min(WINDOW);
            prev[WINDOW - take..].copy_from_slice(&data[outpos - take..outpos]);
            let want_map = WindowMap::from_bytes_tail(&data);
            if outpos >= WINDOW {
                verify_one_chunk(
                    &comp,
                    bp,
                    u64::MAX,
                    &prev,
                    &data[outpos..],
                    &want_map,
                    &mut fd,
                    &mut m2d,
                    &mut rd,
                    &format!("fuzz-c{case}-bp{bp}"),
                );
            } else {
                // Short history: check byte resolution AND WindowMap equality against M0 (with BOT check).
                let mut opt_win = [None; WINDOW];
                for i in (WINDOW - outpos)..WINDOW {
                    opt_win[i] = Some(data[outpos - (WINDOW - i)]);
                }
                let mut sym: Vec<u16> = (0..WINDOW as u16).map(|i| REF_BASE + i).collect();
                let o0 = fd.run::<u16>(&comp, bp, &mut sym, WINDOW, u64::MAX).unwrap();
                let mut map_m0 = WindowMap::zeros();
                window_map_from_u16_sym(&sym, o0.o - WINDOW, &mut map_m0);
                // Verify no emitted symbol references absent history (None in opt_win)!
                for (si, &v) in sym[WINDOW..o0.o].iter().enumerate() {
                    let b = if v < REF_BASE {
                        v as u8
                    } else {
                        opt_win[(v - REF_BASE) as usize].expect("emitted marker into absent history")
                    };
                    assert_eq!(b, data[outpos + si], "fuzz short hist c{case} bp{bp} m0 byte");
                }
                let applied_tail = map_m0.apply_opt(&opt_win);
                if data.len() >= WINDOW {
                    let _ = applied_tail.expect("full-length tail must not reference BOT");
                } else {
                    // For total stream len < WINDOW, slots [0..WINDOW-data.len()) are untouched
                    // pre-stream seed markers; slots [WINDOW-data.len()..WINDOW) are real output bytes.
                    let first_real = WINDOW - data.len();
                    for j in first_real..WINDOW {
                        let v = map_m0.slots[j];
                        let b = if v < REF_BASE {
                            v as u8
                        } else {
                            opt_win[(v - REF_BASE) as usize].expect("real tail slot hit BOT")
                        };
                        assert_eq!(b, data[j - first_real], "fuzz short hist tail byte");
                    }
                }
                let mut buf = SparseOut::default();
                m2d.run_m2b(&comp, bp, u64::MAX, &mut buf).unwrap();
                let mut map_m2b = WindowMap::zeros();
                m2d.extract_window_map(&buf.out, buf.len, buf.switched_at.is_some(), &mut map_m2b);
                assert!(map_m2b.slots == map_m0.slots, "fuzz short hist c{case} bp{bp} map");
                patch_m2a(&mut buf.out, &buf.out_bm, &buf.marker_idx, &prev);
                assert!(buf.out[..buf.len] == data[outpos..], "fuzz short hist c{case} bp{bp} bytes");
                m2d.run_m2c(&comp, bp, u64::MAX, &mut buf).unwrap();
                let mut map_m2c = WindowMap::zeros();
                m2d.extract_window_map(&buf.out, buf.len, false, &mut map_m2c);
                assert!(map_m2c.slots == map_m0.slots, "fuzz short hist c{case} bp{bp} m2c map");
                patch_m2c(&mut buf.out, &buf.spans, &prev);
                assert!(buf.out[..buf.len] == data[outpos..], "fuzz short hist c{case} bp{bp} m2c bytes");
                fuzz_short_hist += 1;
            }
            fuzz_blocks += 1;
        }
    }

    // ---- Corpus exact verification: ALL chunks of wd-64 and source ----
    let mut corpus_chunks_checked = 0usize;
    for (name, path, sizes) in [
        ("wd-64", wd_path, &[1024usize, 256, 64][..]),
        ("source", src_path, &[64usize, 32, 16][..]),
    ] {
        for &ck in sizes {
            let c = load_corpus(path, ck);
            for (k, ch) in c.chunks.iter().enumerate() {
                verify_one_chunk(
                    &c.inp,
                    ch.start,
                    ch.stop,
                    &ch.prev_win,
                    &c.raw[ch.out_off..ch.out_off + ch.out_len],
                    &ch.true_win_after,
                    &mut fd,
                    &mut m2d,
                    &mut rd,
                    &format!("{name}-{ck}k-ch{k}"),
                );
                corpus_chunks_checked += 1;
            }
            println!("verify corpus {name} chunk={ck}KiB: {} speculative chunks OK", c.chunks.len());
        }
    }

    // ---- Source: also verify ALL block starts ----
    {
        let mut inp = std::fs::read(src_path).unwrap();
        let flen = inp.len();
        inp.resize(flen + IN_PAD, 0);
        let body = gz_body(&inp, 0);
        let mut raw = Vec::new();
        let o = fd.run::<u8>(&inp, body as u64 * 8, &mut raw, 0, u64::MAX).unwrap();
        raw.truncate(o.o);
        let blocks = all_block_starts(&inp, body, raw.len());
        let mut verified = 0usize;
        for (bp, outpos) in blocks {
            let mut prev = [0u8; WINDOW];
            let take = outpos.min(WINDOW);
            prev[WINDOW - take..].copy_from_slice(&raw[outpos - take..outpos]);
            let want_map = WindowMap::from_bytes_tail(&raw);
            verify_one_chunk(
                &inp,
                bp,
                u64::MAX,
                &prev,
                &raw[outpos..],
                &want_map,
                &mut fd,
                &mut m2d,
                &mut rd,
                &format!("source-block-{bp}"),
            );
            verified += 1;
        }
        println!("verify source all blocks: {verified} block starts OK");
    }

    // ---- M4 monoid laws + parallel scan exact verification ----
    let maps = build_real_maps(wd_path, 512);
    let id = WindowMap::identity();
    let mut tmp1 = WindowMap::zeros();
    let mut tmp2 = WindowMap::zeros();
    let mut tmp3 = WindowMap::zeros();
    // id_comp, comp_id, comp_assoc
    compose_dense(&id, &maps[0], &mut tmp1);
    assert!(tmp1.slots == maps[0].slots, "M4 id_comp");
    compose_dense(&maps[0], &id, &mut tmp1);
    assert!(tmp1.slots == maps[0].slots, "M4 comp_id");
    compose_dense(&maps[1], &maps[0], &mut tmp1);
    compose_dense(&maps[2], &tmp1, &mut tmp2);
    compose_dense(&maps[2], &maps[1], &mut tmp1);
    compose_dense(&tmp1, &maps[0], &mut tmp3);
    assert!(tmp2.slots == tmp3.slots, "M4 comp_assoc");

    // Sparse compose equivalence
    let si = SparseIndex::extract(&maps[1]);
    let sb = SparseBitmap::extract(&maps[1]);
    compose_dense(&maps[1], &maps[0], &mut tmp1);
    compose_sparse_preindexed(&maps[1], &si, &maps[0], &mut tmp2);
    compose_sparse_bitmap(&maps[1], &sb, &maps[0], &mut tmp3);
    assert!(tmp1.slots == tmp2.slots, "M4 sparse_preindexed != dense");
    assert!(tmp1.slots == tmp3.slots, "M4 sparse_bitmap != dense");

    // Parallel Blelloch & chunked scan equivalence for n in {16, 64, 256, 512}
    for &n in &[16usize, 64, 256, 512] {
        let mut excl_ser = vec![WindowMap::zeros(); n];
        let mut tot_ser = WindowMap::zeros();
        scan_serial_dense(&maps[..n], &mut excl_ser, &mut tot_ser);

        let mut excl_bel = vec![WindowMap::zeros(); n];
        let mut tot_bel = WindowMap::zeros();
        scan_blelloch_parallel(&maps[..n], &mut excl_bel, &mut tot_bel, 4);
        assert!(tot_bel.slots == tot_ser.slots, "M4 blelloch total n={n}");
        for k in 0..n {
            assert!(excl_bel[k].slots == excl_ser[k].slots, "M4 blelloch excl[{k}] n={n}");
        }

        let mut excl_chk = vec![WindowMap::zeros(); n];
        let mut tot_chk = WindowMap::zeros();
        scan_chunked_parallel(&maps[..n], &mut excl_chk, &mut tot_chk, 4);
        assert!(tot_chk.slots == tot_ser.slots, "M4 chunked total n={n}");
        for k in 0..n {
            assert!(excl_chk[k].slots == excl_ser[k].slots, "M4 chunked excl[{k}] n={n}");
        }
        // Check BOT case too: prepend a short-history WindowMap
        let mut with_bot = maps[..n].to_vec();
        with_bot[0] = WindowMap::from_bytes_tail(&[1, 2, 3, 4, 5]);
        let mut es = vec![WindowMap::zeros(); n];
        let mut ts = WindowMap::zeros();
        let mut eb = vec![WindowMap::zeros(); n];
        let mut tb = WindowMap::zeros();
        scan_serial_dense(&with_bot, &mut es, &mut ts);
        scan_blelloch_parallel(&with_bot, &mut eb, &mut tb, 4);
        assert!(tb.slots == ts.slots, "M4 bot blelloch total n={n}");
        for k in 0..n {
            assert!(eb[k].slots == es[k].slots, "M4 bot blelloch excl[{k}] n={n}");
        }
    }
    println!(
        "ALL VERIFY PASS: edge_cases={edge_cases}, fuzz_blocks={fuzz_blocks} (short_hist={fuzz_short_hist}), corpus_chunks={corpus_chunks_checked}, M4 scans n={{16,64,256,512}} exact"
    );
}

/// Extract `count` real `WindowMap`s from consecutive dynamic blocks of `wd-64.json.gz`.
fn build_real_maps(wd_path: &str, count: usize) -> Vec<WindowMap> {
    let mut inp = std::fs::read(wd_path).unwrap();
    let flen = inp.len();
    inp.resize(flen + IN_PAD, 0);
    let body = gz_body(&inp, 0);
    let mut fd = FastDecoder::default();
    let mut raw = Vec::new();
    let o = fd.run::<u8>(&inp, body as u64 * 8, &mut raw, 0, u64::MAX).unwrap();
    raw.truncate(o.o);
    let blocks = all_block_starts(&inp, body, raw.len());
    let mut rd = U16RingDecoder::default();
    let mut maps = Vec::with_capacity(count);
    // Walk consecutive multi-block windows (~1 block or 2 blocks each) starting past 32 KiB.
    let stride = (blocks.len().saturating_sub(10) / count).max(1);
    let mut i = 1usize;
    while maps.len() < count && i < blocks.len() {
        let start = blocks[i].0;
        let stop = if i + stride < blocks.len() {
            blocks[i + stride].0
        } else {
            u64::MAX
        };
        let mut m = WindowMap::zeros();
        rd.run(&inp, start, stop, &mut m).unwrap();
        maps.push(m);
        i += stride;
    }
    assert_eq!(maps.len(), count, "expected {count} real blocks, got {}", maps.len());
    maps
}

// ---------------------------------------------------------------------------
// Stats: exact marker census, run lengths, bytes/output-byte, M2b fire rate
// ---------------------------------------------------------------------------

fn stats_cmd(wd_path: &str, src_path: &str) {
    let mut m2d = M2Decoder::default();
    let mut buf = SparseOut::default();
    println!("corpus,chunk_kib,chunks,total_bytes,markers,marker_frac,spans_8b_cnt,mean_run_len,m0_bpb,m2a_bpb_chunk,m2a_bpb_with_state,m2c8_bpb_chunk,m2c12_bpb_chunk,m2b_switch_chunks,m2b_switch_pct_chunks,m2b_u8_bytes,m2b_u8_pct_bytes,active_dom_pct,distinct_refs_mean");
    for (name, path, sizes) in [
        ("wd-64", wd_path, &[1024usize, 256, 64][..]),
        ("source", src_path, &[64usize, 32, 16][..]),
    ] {
        for &ck in sizes {
            let c = load_corpus(path, ck);
            let mut total_bytes = 0usize;
            let mut total_markers = 0usize;
            let mut total_spans = 0usize;
            let mut total_m2a_chunk_b = 0usize;
            let mut total_m2c8_chunk_b = 0usize;
            let mut total_m2c12_chunk_b = 0usize;
            let mut switch_chunks = 0usize;
            let mut u8_bytes = 0usize;
            let mut active_sum = 0usize;
            let mut distinct_sum = 0usize;
            for ch in &c.chunks {
                m2d.run_m2b(&c.inp, ch.start, ch.stop, &mut buf).unwrap();
                total_bytes += buf.len;
                total_markers += buf.markers;
                total_m2a_chunk_b += buf.peak_bytes_m2a_chunk_only();
                if let Some(sw) = buf.switched_at {
                    switch_chunks += 1;
                    u8_bytes += buf.len - sw;
                }
                let mut wm = WindowMap::zeros();
                m2d.extract_window_map(&buf.out, buf.len, buf.switched_at.is_some(), &mut wm);
                active_sum += wm.active_count();
                distinct_sum += wm.distinct_refs();

                m2d.run_m2c(&c.inp, ch.start, ch.stop, &mut buf).unwrap();
                total_spans += buf.spans.len();
                total_m2c8_chunk_b += buf.len + buf.spans.len() * 8;
                total_m2c12_chunk_b += buf.len + buf.spans.len() * 12;
            }
            let n = c.chunks.len().max(1);
            let mean_run = if total_spans > 0 {
                total_markers as f64 / total_spans as f64
            } else {
                0.0
            };
            let state_b = WINDOW * 2 + WINDOW / 8;
            let m2a_bpb_chunk = total_m2a_chunk_b as f64 / total_bytes as f64;
            let m2a_bpb_state = (total_m2a_chunk_b + state_b * c.chunks.len()) as f64 / total_bytes as f64;
            println!(
                "{name},{ck},{},{total_bytes},{total_markers},{:.5},{total_spans},{mean_run:.3},3.000,{m2a_bpb_chunk:.4},{m2a_bpb_state:.4},{:.4},{:.4},{switch_chunks},{:.2},{u8_bytes},{:.2},{:.2},{:.1}",
                c.chunks.len(),
                total_markers as f64 / total_bytes as f64,
                total_m2c8_chunk_b as f64 / total_bytes as f64,
                total_m2c12_chunk_b as f64 / total_bytes as f64,
                100.0 * switch_chunks as f64 / n as f64,
                100.0 * u8_bytes as f64 / total_bytes as f64,
                100.0 * (active_sum as f64 / (n * WINDOW) as f64),
                distinct_sum as f64 / n as f64,
            );
        }
    }
    // Also check full-stream block-0..N dead-marker behavior on source.tar.gz (from every block start)
    {
        let mut inp = std::fs::read(src_path).unwrap();
        let flen = inp.len();
        inp.resize(flen + IN_PAD, 0);
        let body = gz_body(&inp, 0);
        let mut fd = FastDecoder::default();
        let mut raw = Vec::new();
        let o = fd.run::<u8>(&inp, body as u64 * 8, &mut raw, 0, u64::MAX).unwrap();
        raw.truncate(o.o);
        let blocks = all_block_starts(&inp, body, raw.len());
        let mut died = 0usize;
        let mut total_b = 0usize;
        let mut u8_b = 0usize;
        for &(bp, outpos) in &blocks {
            if outpos < WINDOW {
                continue;
            }
            m2d.run_m2b(&inp, bp, u64::MAX, &mut buf).unwrap();
            total_b += buf.len;
            if let Some(sw) = buf.switched_at {
                died += 1;
                u8_b += buf.len - sw;
            }
        }
        let elig = blocks.iter().filter(|&&(_, op)| op >= WINDOW).count();
        eprintln!(
            "source_from_blocks: eligible={elig}, died={died} ({:.1}%), u8_bytes={u8_b}/{total_b} ({:.2}%)",
            100.0 * died as f64 / elig.max(1) as f64,
            100.0 * u8_b as f64 / total_b.max(1) as f64,
        );
    }
}

// ---------------------------------------------------------------------------
// Paired, shuffled same-binary A/B benchmark (M2 arms + M4 monoid)
// ---------------------------------------------------------------------------

fn bench_cmd(wd_path: &str, src_path: &str, rounds: usize) {
    println!("round,corpus,chunk_kib,arm,construct_ns,window_ns,patch_ns,total_ns,out_bytes");
    let mut seed = 0xD1B54A32D192ED03u64;
    let mut rnd = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };

    let configs = [
        ("wd-64", wd_path, 1024usize),
        ("wd-64", wd_path, 256usize),
        ("source", src_path, 64usize),
    ];

    for (name, path, ck) in configs {
        let c = load_corpus(path, ck);
        let total_bytes: usize = c.chunks.iter().map(|ch| ch.out_len).sum();
        let max_len = c.chunks.iter().map(|ch| ch.out_len).max().unwrap_or(0);
        let mut fd = FastDecoder::default();
        let mut m2d = M2Decoder::default();
        let mut rd = U16RingDecoder::default();

        // Warm reusable buffers (matching pooled streaming pipeline).
        let mut u8_buf = vec![0u8; WINDOW + max_len + 1024];
        let mut sym_buf = vec![0u16; WINDOW + max_len + 1024];
        let mut m0_out = vec![0u8; max_len + 1024];
        let mut sp_buf = SparseOut::default();
        sp_buf.out.resize(max_len + (1 << 20) + 64, 0);
        sp_buf.out_bm.resize((sp_buf.out.len() + 63) / 64, 0);
        sp_buf.marker_idx.reserve(max_len);
        sp_buf.spans.reserve(max_len / 2);
        let mut wm = WindowMap::zeros();

        let mut arms = vec!["u8_direct", "m0_u16_full", "u16_ring", "m2a", "m2b", "m2c"];
        for r in 0..rounds {
            for i in (1..arms.len()).rev() {
                let j = (rnd() % (i as u64 + 1)) as usize;
                arms.swap(i, j);
            }
            for &arm in &arms {
                let (mut c_ns, mut w_ns, mut p_ns) = (0u128, 0u128, 0u128);
                match arm {
                    "u8_direct" => {
                        for ch in &c.chunks {
                            u8_buf[..WINDOW].copy_from_slice(&ch.prev_win);
                            let t0 = Instant::now();
                            let o = fd
                                .run::<u8>(&c.inp, ch.start, &mut u8_buf, WINDOW, ch.stop)
                                .unwrap();
                            c_ns += t0.elapsed().as_nanos();
                            std::hint::black_box(o.o);
                        }
                    }
                    "m0_u16_full" => {
                        for ch in &c.chunks {
                            let t0 = Instant::now();
                            for (i, s) in sym_buf[..WINDOW].iter_mut().enumerate() {
                                *s = REF_BASE + i as u16;
                            }
                            let o = fd
                                .run::<u16>(&c.inp, ch.start, &mut sym_buf, WINDOW, ch.stop)
                                .unwrap();
                            let t1 = Instant::now();
                            window_map_from_u16_sym(&sym_buf, o.o - WINDOW, &mut wm);
                            let t2 = Instant::now();
                            resolve_m0(&sym_buf, o.o - WINDOW, &ch.prev_win, &mut m0_out);
                            let t3 = Instant::now();
                            c_ns += (t1 - t0).as_nanos();
                            w_ns += (t2 - t1).as_nanos();
                            p_ns += (t3 - t2).as_nanos();
                            std::hint::black_box((wm.slots[0], m0_out[0]));
                        }
                    }
                    "u16_ring" => {
                        for ch in &c.chunks {
                            let t0 = Instant::now();
                            let (o, _, _) = rd.run(&c.inp, ch.start, ch.stop, &mut wm).unwrap();
                            c_ns += t0.elapsed().as_nanos();
                            std::hint::black_box((o, wm.slots[0]));
                        }
                    }
                    "m2a" => {
                        for ch in &c.chunks {
                            let t0 = Instant::now();
                            m2d.run_m2a(&c.inp, ch.start, ch.stop, &mut sp_buf).unwrap();
                            let t1 = Instant::now();
                            m2d.extract_window_map(&sp_buf.out, sp_buf.len, false, &mut wm);
                            let t2 = Instant::now();
                            let p = patch_m2a(
                                &mut sp_buf.out,
                                &sp_buf.out_bm,
                                &sp_buf.marker_idx,
                                &ch.prev_win,
                            );
                            let t3 = Instant::now();
                            c_ns += (t1 - t0).as_nanos();
                            w_ns += (t2 - t1).as_nanos();
                            p_ns += (t3 - t2).as_nanos();
                            std::hint::black_box((p, wm.slots[0], sp_buf.out[0]));
                        }
                    }
                    "m2b" => {
                        for ch in &c.chunks {
                            let t0 = Instant::now();
                            m2d.run_m2b(&c.inp, ch.start, ch.stop, &mut sp_buf).unwrap();
                            let t1 = Instant::now();
                            m2d.extract_window_map(
                                &sp_buf.out,
                                sp_buf.len,
                                sp_buf.switched_at.is_some(),
                                &mut wm,
                            );
                            let t2 = Instant::now();
                            let p = patch_m2a(
                                &mut sp_buf.out,
                                &sp_buf.out_bm,
                                &sp_buf.marker_idx,
                                &ch.prev_win,
                            );
                            let t3 = Instant::now();
                            c_ns += (t1 - t0).as_nanos();
                            w_ns += (t2 - t1).as_nanos();
                            p_ns += (t3 - t2).as_nanos();
                            std::hint::black_box((p, wm.slots[0], sp_buf.out[0]));
                        }
                    }
                    "m2c" => {
                        for ch in &c.chunks {
                            let t0 = Instant::now();
                            m2d.run_m2c(&c.inp, ch.start, ch.stop, &mut sp_buf).unwrap();
                            let t1 = Instant::now();
                            m2d.extract_window_map(&sp_buf.out, sp_buf.len, false, &mut wm);
                            let t2 = Instant::now();
                            let p = patch_m2c(&mut sp_buf.out, &sp_buf.spans, &ch.prev_win);
                            let t3 = Instant::now();
                            c_ns += (t1 - t0).as_nanos();
                            w_ns += (t2 - t1).as_nanos();
                            p_ns += (t3 - t2).as_nanos();
                            std::hint::black_box((p, wm.slots[0], sp_buf.out[0]));
                        }
                    }
                    _ => unreachable!(),
                }
                let tot = c_ns + w_ns + p_ns;
                println!("{r},{name},{ck},{arm},{c_ns},{w_ns},{p_ns},{tot},{total_bytes}");
            }
        }
    }

    // ---- M4 Monoid bench: real WindowMaps from wd-64 ----
    let maps = build_real_maps(wd_path, 512);
    let indices: Vec<SparseIndex> = maps.iter().map(SparseIndex::extract).collect();
    let bitmaps: Vec<SparseBitmap> = maps.iter().map(SparseBitmap::extract).collect();
    let mean_active: f64 = maps.iter().map(|m| m.active_count()).sum::<usize>() as f64 / maps.len() as f64;
    let mean_distinct: f64 = maps.iter().map(|m| m.distinct_refs()).sum::<usize>() as f64 / maps.len() as f64;
    eprintln!(
        "M4 real maps (n=512 from wd-64): mean_active={mean_active:.1} ({:.2}%), mean_distinct={mean_distinct:.1} ({:.2}%)",
        100.0 * mean_active / WINDOW as f64,
        100.0 * mean_distinct / WINDOW as f64
    );

    println!("#M4_SINGLE");
    println!("round,op,ns,composes");
    let mut dst = WindowMap::zeros();
    let mut s_arms = vec![
        "dense",
        "sparse_preindexed",
        "sparse_extract",
        "sparse_bitmap",
    ];
    for r in 0..rounds {
        for i in (1..s_arms.len()).rev() {
            let j = (rnd() % (i as u64 + 1)) as usize;
            s_arms.swap(i, j);
        }
        for &op in &s_arms {
            let t0 = Instant::now();
            match op {
                "dense" => {
                    for k in 1..maps.len() {
                        compose_dense(&maps[k], &maps[k - 1], &mut dst);
                        std::hint::black_box(dst.slots[0]);
                    }
                }
                "sparse_preindexed" => {
                    for k in 1..maps.len() {
                        compose_sparse_preindexed(&maps[k], &indices[k], &maps[k - 1], &mut dst);
                        std::hint::black_box(dst.slots[0]);
                    }
                }
                "sparse_extract" => {
                    for k in 1..maps.len() {
                        let idx = SparseIndex::extract(&maps[k]);
                        compose_sparse_preindexed(&maps[k], &idx, &maps[k - 1], &mut dst);
                        std::hint::black_box(dst.slots[0]);
                    }
                }
                "sparse_bitmap" => {
                    for k in 1..maps.len() {
                        compose_sparse_bitmap(&maps[k], &bitmaps[k], &maps[k - 1], &mut dst);
                        std::hint::black_box(dst.slots[0]);
                    }
                }
                _ => unreachable!(),
            }
            println!("{r},{op},{},{}", t0.elapsed().as_nanos(), maps.len() - 1);
        }
    }

    println!("#M4_SCAN");
    println!("round,n,algo,ns,composes,barriers");
    for &n in &[16usize, 64, 256, 512] {
        let mut excl = vec![WindowMap::zeros(); n];
        let mut tot = WindowMap::zeros();
        let mut algos = vec![
            "serial_dense",
            "serial_sparse_preindexed",
            "serial_sparse_extract",
            "blelloch_4t",
            "chunked_4t",
        ];
        for r in 0..rounds {
            for i in (1..algos.len()).rev() {
                let j = (rnd() % (i as u64 + 1)) as usize;
                algos.swap(i, j);
            }
            for &algo in &algos {
                let t0 = Instant::now();
                let (comp, bars) = match algo {
                    "serial_dense" => {
                        scan_serial_dense(&maps[..n], &mut excl, &mut tot);
                        (n - 1, 0)
                    }
                    "serial_sparse_preindexed" => {
                        scan_serial_sparse_preindexed(&maps[..n], &indices[..n], &mut excl, &mut tot);
                        (n - 1, 0)
                    }
                    "serial_sparse_extract" => {
                        scan_serial_sparse_extract(&maps[..n], &mut excl, &mut tot);
                        (n - 1, 0)
                    }
                    "blelloch_4t" => scan_blelloch_parallel(&maps[..n], &mut excl, &mut tot, 4),
                    "chunked_4t" => scan_chunked_parallel(&maps[..n], &mut excl, &mut tot, 4),
                    _ => unreachable!(),
                };
                let ns = t0.elapsed().as_nanos();
                std::hint::black_box(tot.slots[0]);
                println!("{r},{n},{algo},{ns},{comp},{bars}");
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Single-pass runner for valgrind --tool=cachegrind
// ---------------------------------------------------------------------------

fn cg_cmd(path: &str, ck: usize, arm: &str) {
    let c = load_corpus(path, ck);
    let max_len = c.chunks.iter().map(|ch| ch.out_len).max().unwrap_or(0);
    let mut fd = FastDecoder::default();
    let mut m2d = M2Decoder::default();
    let mut rd = U16RingDecoder::default();
    let mut wm = WindowMap::zeros();
    match arm {
        "u8_direct" => {
            let mut u8_buf = vec![0u8; WINDOW + max_len + 1024];
            for ch in &c.chunks {
                u8_buf[..WINDOW].copy_from_slice(&ch.prev_win);
                let o = fd.run::<u8>(&c.inp, ch.start, &mut u8_buf, WINDOW, ch.stop).unwrap();
                std::hint::black_box(o.o);
            }
        }
        "m0_u16_full" => {
            let mut sym_buf = vec![0u16; WINDOW + max_len + 1024];
            let mut m0_out = vec![0u8; max_len + 1024];
            for ch in &c.chunks {
                for (i, s) in sym_buf[..WINDOW].iter_mut().enumerate() {
                    *s = REF_BASE + i as u16;
                }
                let o = fd.run::<u16>(&c.inp, ch.start, &mut sym_buf, WINDOW, ch.stop).unwrap();
                window_map_from_u16_sym(&sym_buf, o.o - WINDOW, &mut wm);
                resolve_m0(&sym_buf, o.o - WINDOW, &ch.prev_win, &mut m0_out);
                std::hint::black_box((wm.slots[0], m0_out[0]));
            }
        }
        "u16_ring" => {
            for ch in &c.chunks {
                let (o, _, _) = rd.run(&c.inp, ch.start, ch.stop, &mut wm).unwrap();
                std::hint::black_box((o, wm.slots[0]));
            }
        }
        "m2a" => {
            let mut sp = SparseOut::default();
            sp.out.resize(max_len + (1 << 20) + 64, 0);
            sp.out_bm.resize((sp.out.len() + 63) / 64, 0);
            for ch in &c.chunks {
                m2d.run_m2a(&c.inp, ch.start, ch.stop, &mut sp).unwrap();
                m2d.extract_window_map(&sp.out, sp.len, false, &mut wm);
                let p = patch_m2a(&mut sp.out, &sp.out_bm, &sp.marker_idx, &ch.prev_win);
                std::hint::black_box((p, wm.slots[0], sp.out[0]));
            }
        }
        "m2b" => {
            let mut sp = SparseOut::default();
            sp.out.resize(max_len + (1 << 20) + 64, 0);
            sp.out_bm.resize((sp.out.len() + 63) / 64, 0);
            for ch in &c.chunks {
                m2d.run_m2b(&c.inp, ch.start, ch.stop, &mut sp).unwrap();
                m2d.extract_window_map(&sp.out, sp.len, sp.switched_at.is_some(), &mut wm);
                let p = patch_m2a(&mut sp.out, &sp.out_bm, &sp.marker_idx, &ch.prev_win);
                std::hint::black_box((p, wm.slots[0], sp.out[0]));
            }
        }
        "m2c" => {
            let mut sp = SparseOut::default();
            sp.out.resize(max_len + (1 << 20) + 64, 0);
            for ch in &c.chunks {
                m2d.run_m2c(&c.inp, ch.start, ch.stop, &mut sp).unwrap();
                m2d.extract_window_map(&sp.out, sp.len, false, &mut wm);
                let p = patch_m2c(&mut sp.out, &sp.spans, &ch.prev_win);
                std::hint::black_box((p, wm.slots[0], sp.out[0]));
            }
        }
        _ => panic!("unknown arm {arm}"),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(|s| s.as_str()) {
        Some("verify") => verify_cmd(&args[2], &args[3]),
        Some("stats") => stats_cmd(&args[2], &args[3]),
        Some("bench") => bench_cmd(&args[2], &args[3], args[4].parse().unwrap()),
        Some("cg") => cg_cmd(&args[2], args[3].parse().unwrap(), &args[4]),
        _ => {
            eprintln!("usage: sparse_direct verify|stats|bench <wd-64.gz> <source.gz> [rounds]");
            eprintln!("       sparse_direct cg <corpus.gz> <chunk_kib> <arm>");
            std::process::exit(1);
        }
    }
}
