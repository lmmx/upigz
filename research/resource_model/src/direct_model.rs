//! Executable resource model of `upigz 0.1.1`'s direct single-worker streaming path
//! (`src/decode/direct.rs:decode_direct_to`) and bounded write-coalescing candidates.
//!
//! Counts exact machine-independent delivery, buffer-lifetime, rewind, CRC, latency,
//! and damaged-input leak metrics across real corpora and synthetic sync-flush,
//! stored-block, concatenated-member, and tiny-input workloads, verified byte-for-byte
//! against published `upigz`.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use upigz::{Decoder, Input};

pub const WINDOW: usize = 32_768;
pub const LIN_OUT_MARGIN: usize = 258 + 64; // 322
const PAD: usize = 16;

const LB: u32 = 11;
const DB: u32 = 8;
const LIT_ENOUGH: usize = 2342;
const DIST_ENOUGH: usize = 402;
const LIT: u32 = 1 << 31;
const EXC: u32 = 1 << 15;
const SUB: u32 = 1 << 14;
const EOB: u32 = 1 << 13;
const INVALID: u32 = EXC;

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

#[derive(Clone, Copy, Debug)]
pub enum DirectPolicy {
    /// Exact published 0.1.1 direct path (flushes on every stored block and member end).
    Baseline011,
    /// Coalesce empty and non-empty stored blocks within each member (128 KiB stripe); flush on member end.
    CoalesceInMember128k,
    /// Coalesce within and across valid concatenated members in `st.buf` (128 KiB stripe, zero extra allocation).
    CoalesceAcrossMembers128k,
    /// Same as `CoalesceAcrossMembers128k` with 64 KiB stripe (fits single 64 KiB Linux pipe buffer).
    CoalesceAcrossMembers64k,
    /// Same as `CoalesceAcrossMembers128k` with 256 KiB stripe (exceeds 256 KiB i9 L2 cache).
    CoalesceAcrossMembers256k,
}

impl DirectPolicy {
    pub fn all() -> &'static [DirectPolicy] {
        &[
            DirectPolicy::Baseline011,
            DirectPolicy::CoalesceInMember128k,
            DirectPolicy::CoalesceAcrossMembers128k,
            DirectPolicy::CoalesceAcrossMembers64k,
            DirectPolicy::CoalesceAcrossMembers256k,
        ]
    }

    pub fn name(self) -> &'static str {
        match self {
            DirectPolicy::Baseline011 => "p0_011_baseline",
            DirectPolicy::CoalesceInMember128k => "p1_coalesce_in_member_128k",
            DirectPolicy::CoalesceAcrossMembers128k => "p2_coalesce_across_members_128k",
            DirectPolicy::CoalesceAcrossMembers64k => "p3_coalesce_across_members_64k",
            DirectPolicy::CoalesceAcrossMembers256k => "p4_coalesce_across_members_256k",
        }
    }

    pub fn stripe(self) -> usize {
        match self {
            DirectPolicy::Baseline011
            | DirectPolicy::CoalesceInMember128k
            | DirectPolicy::CoalesceAcrossMembers128k => 128 << 10,
            DirectPolicy::CoalesceAcrossMembers64k => 64 << 10,
            DirectPolicy::CoalesceAcrossMembers256k => 256 << 10,
        }
    }

    pub fn coalesce_stored(self) -> bool {
        !matches!(self, DirectPolicy::Baseline011)
    }

    pub fn coalesce_members(self) -> bool {
        matches!(
            self,
            DirectPolicy::CoalesceAcrossMembers128k
                | DirectPolicy::CoalesceAcrossMembers64k
                | DirectPolicy::CoalesceAcrossMembers256k
        )
    }
}

#[derive(Debug, Clone)]
pub struct DirectReport {
    pub workload: String,
    pub policy: String,
    pub compressed_bytes: u64,
    pub decoded_bytes: u64,
    pub members: u64,
    pub blocks_dyn: u64,
    pub blocks_fix: u64,
    pub blocks_sto_empty: u64,
    pub blocks_sto_nonempty: u64,
    pub stored_bytes: u64,
    pub stream_buf_bytes: u64,
    pub fits_l2_256k: bool,
    pub sink_writes: u64,
    pub sink_bytes_min: u64,
    pub sink_bytes_median: u64,
    pub sink_bytes_p95: u64,
    pub sink_bytes_max: u64,
    pub sink_bytes_mean: f64,
    pub small_writes_lt_4k: u64,
    pub small_writes_lt_64k: u64,
    pub first_write_bytes: u64,
    pub max_buffered_bytes: u64,
    pub rewind_calls: u64,
    pub rewind_bytes_rw: u64,
    pub stored_copy_rw: u64,
    pub crc_update_calls: u64,
    pub crc_small_calls_lt_64: u64,
}

impl DirectReport {
    pub fn to_json(&self) -> String {
        format!(
            "{{\"workload\":\"{}\",\"policy\":\"{}\",\"compressed_bytes\":{},\"decoded_bytes\":{},\"members\":{},\"blocks_dyn\":{},\"blocks_fix\":{},\"blocks_sto_empty\":{},\"blocks_sto_nonempty\":{},\"stored_bytes\":{},\"stream_buf_bytes\":{},\"fits_l2_256k\":{},\"sink_writes\":{},\"sink_bytes_min\":{},\"sink_bytes_median\":{},\"sink_bytes_p95\":{},\"sink_bytes_max\":{},\"sink_bytes_mean\":{:.2},\"small_writes_lt_4k\":{},\"small_writes_lt_64k\":{},\"first_write_bytes\":{},\"max_buffered_bytes\":{},\"rewind_calls\":{},\"rewind_bytes_rw\":{},\"stored_copy_rw\":{},\"crc_update_calls\":{},\"crc_small_calls_lt_64\":{}}}",
            self.workload,
            self.policy,
            self.compressed_bytes,
            self.decoded_bytes,
            self.members,
            self.blocks_dyn,
            self.blocks_fix,
            self.blocks_sto_empty,
            self.blocks_sto_nonempty,
            self.stored_bytes,
            self.stream_buf_bytes,
            self.fits_l2_256k,
            self.sink_writes,
            self.sink_bytes_min,
            self.sink_bytes_median,
            self.sink_bytes_p95,
            self.sink_bytes_max,
            self.sink_bytes_mean,
            self.small_writes_lt_4k,
            self.small_writes_lt_64k,
            self.first_write_bytes,
            self.max_buffered_bytes,
            self.rewind_calls,
            self.rewind_bytes_rw,
            self.stored_copy_rw,
            self.crc_update_calls,
            self.crc_small_calls_lt_64,
        )
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Allow {
    Complete,
    OneBit,
    OneBitOrNone,
    Incomplete,
}

#[inline(always)]
fn lit_entry(sym: usize, l: u32) -> u32 {
    match sym {
        0..=255 => LIT | ((sym as u32) << 16) | (l << 8) | l,
        256 => EXC | EOB | (l << 8) | l,
        257..=285 => {
            let i = sym - 257;
            ((LEN_BASE[i] as u32) << 16) | (l << 8) | (l + LEN_EXTRA[i] as u32)
        }
        _ => INVALID | l,
    }
}

#[inline(always)]
fn dist_entry(sym: usize, l: u32) -> u32 {
    if sym < 30 {
        ((DIST_BASE[sym] as u32) << 16) | (l << 8) | (l + DIST_EXTRA[sym] as u32)
    } else {
        INVALID | l
    }
}

fn build_opt<F: Fn(usize, u32) -> u32 + Copy>(
    table: &mut [u32],
    lens: &[u8],
    bits: u32,
    entry: F,
    allow: Allow,
) -> Result<(), &'static str> {
    let mut count = [0u16; 16];
    let mut max_len = 0usize;
    for &l in lens {
        let lu = l as usize;
        count[lu] += 1;
        if lu != 0 {
            max_len = max_len.max(lu);
        }
    }
    count[0] = 0;
    if max_len == 0 {
        if allow < Allow::OneBitOrNone {
            return Err("empty code");
        }
        table[..(1usize << bits)].fill(INVALID);
        return Ok(());
    }
    let mut left: i32 = 1;
    for &c in &count[1..=max_len] {
        left = (left << 1) - c as i32;
        if left < 0 {
            return Err("over-subscribed code");
        }
    }
    if left != 0 && allow < Allow::Incomplete && (allow < Allow::OneBit || max_len != 1) {
        return Err("incomplete code");
    }
    let main = 1usize << bits;
    table[..main].fill(INVALID);
    let mut next = [0u32; 16];
    let mut code = 0u32;
    for l in 1..16 {
        code = (code + count[l - 1] as u32) << 1;
        next[l] = code;
    }
    let mut rev = [0u32; 288];
    let mut prefix_max = [0u8; 1 << LB];
    for (s, &l) in lens.iter().enumerate() {
        if l == 0 {
            continue;
        }
        let c = next[l as usize];
        next[l as usize] += 1;
        let r = c.reverse_bits() >> (32 - l as u32);
        rev[s] = r;
        if l as u32 > bits {
            let p = (r as usize) & (main - 1);
            prefix_max[p] = prefix_max[p].max(l);
        }
    }
    let mut end = main;
    for p in 0..main {
        if prefix_max[p] != 0 {
            let sb = prefix_max[p] as u32 - bits;
            if end + (1 << sb) > table.len() {
                return Err("table overflow");
            }
            table[end..end + (1 << sb)].fill(INVALID);
            table[p] = EXC | SUB | ((end as u32) << 16) | (sb << 8) | bits;
            end += 1 << sb;
        }
    }
    for (s, &l) in lens.iter().enumerate() {
        if l == 0 {
            continue;
        }
        let (l, r) = (l as u32, rev[s]);
        if l <= bits {
            let e = entry(s, l);
            let mut i = r as usize;
            while i < main {
                table[i] = e;
                i += 1 << l;
            }
        } else {
            let e = entry(s, l - bits);
            let p = table[(r as usize) & (main - 1)];
            let (off, sb) = ((p >> 16) as usize & 0x7fff, (p >> 8) & 0xf);
            let mut i = (r >> bits) as usize;
            while i < (1 << sb) {
                table[off + i] = e;
                i += 1 << (l - bits);
            }
        }
    }
    Ok(())
}

struct Bits<'a> {
    inp: &'a [u8],
    raw_len: usize,
    pos: usize,
    bb: u64,
    bc: u32,
}

impl<'a> Bits<'a> {
    fn at(padded: &'a [u8], raw_len: usize, byte_pos: usize) -> Result<Self, &'static str> {
        if byte_pos > raw_len {
            return Err("input overrun");
        }
        let mut b = Self {
            inp: padded,
            raw_len,
            pos: byte_pos,
            bb: 0,
            bc: 0,
        };
        b.refill()?;
        Ok(b)
    }

    #[inline(always)]
    fn bitpos(&self) -> u64 {
        self.pos as u64 * 8 - self.bc as u64
    }

    #[inline(always)]
    fn refill(&mut self) -> Result<(), &'static str> {
        let w = self
            .inp
            .get(self.pos..self.pos + 8)
            .ok_or("input overrun")?;
        self.bb |= u64::from_le_bytes(w.try_into().unwrap()) << self.bc;
        self.pos += (7 - ((self.bc >> 3) & 7)) as usize;
        self.bc |= 56;
        Ok(())
    }

    #[inline(always)]
    fn take(&mut self, n: u32) -> Result<u64, &'static str> {
        if self.bc < n {
            self.refill()?;
        }
        let v = self.bb & ((1u64 << n) - 1);
        self.bb >>= n;
        self.bc -= n;
        Ok(v)
    }

    #[inline(always)]
    fn align(&mut self) {
        let r = self.bc & 7;
        self.bb >>= r;
        self.bc -= r;
    }
}

fn parse_gzip_header(raw: &[u8], start: usize) -> Result<usize, &'static str> {
    let h = raw.get(start..start + 10).ok_or("truncated gzip header")?;
    if h[0] != 0x1f || h[1] != 0x8b {
        return Err("not gzip");
    }
    if h[2] != 8 {
        return Err("unsupported compression method");
    }
    let flg = h[3];
    if flg & 0xe0 != 0 {
        return Err("reserved gzip header flags set");
    }
    let mut p = start + 10;
    if flg & 4 != 0 {
        let xlen = u16::from_le_bytes(
            raw.get(p..p + 2)
                .ok_or("truncated gzip extra")?
                .try_into()
                .unwrap(),
        ) as usize;
        p = p.checked_add(2 + xlen).ok_or("truncated gzip extra")?;
        if p > raw.len() {
            return Err("truncated gzip extra");
        }
    }
    if flg & 8 != 0 {
        while *raw.get(p).ok_or("truncated gzip name")? != 0 {
            p += 1;
        }
        p += 1;
    }
    if flg & 16 != 0 {
        while *raw.get(p).ok_or("truncated gzip comment")? != 0 {
            p += 1;
        }
        p += 1;
    }
    if flg & 2 != 0 {
        let want = u16::from_le_bytes(
            raw.get(p..p + 2)
                .ok_or("truncated gzip fhcrc")?
                .try_into()
                .unwrap(),
        );
        let got = (crc32fast::hash(&raw[start..p]) & 0xffff) as u16;
        if got != want {
            return Err("gzip header crc mismatch");
        }
        p += 2;
    }
    Ok(p)
}

fn verify_trailer(raw: &[u8], end: usize, crc: u32, isize_val: u32) -> Result<usize, &'static str> {
    let t = raw.get(end..end + 8).ok_or("truncated gzip trailer")?;
    let want_crc = u32::from_le_bytes(t[0..4].try_into().unwrap());
    let want_len = u32::from_le_bytes(t[4..8].try_into().unwrap());
    if crc != want_crc {
        return Err("crc mismatch");
    }
    if isize_val != want_len {
        return Err("length mismatch");
    }
    Ok(end + 8)
}

#[inline(always)]
fn extra(saved: u64, e: u32) -> usize {
    let lo = (e >> 8) & 0xf;
    let n = (e & 0x3f) - lo;
    if n == 0 {
        0
    } else {
        ((saved >> lo) & ((1u64 << n) - 1)) as usize
    }
}

/// Run the executable ticking model of `decode_direct_to` under `policy` on `gz`.
/// Returns `(report, decoded_bytes, leaked_bytes_on_err)`.
pub fn run_direct_model(
    workload: &str,
    gz: &[u8],
    policy: DirectPolicy,
    capture_out: bool,
) -> Result<(DirectReport, Vec<u8>), (&'static str, u64)> {
    let mut padded = Vec::with_capacity(gz.len() + PAD);
    padded.extend_from_slice(gz);
    padded.resize(gz.len() + PAD, 0);
    let raw = &padded[..gz.len()];

    let stripe = policy.stripe();
    let safe_limit = WINDOW + stripe;
    let mut buf = vec![0u8; safe_limit + LIN_OUT_MARGIN];
    let mut lit = vec![INVALID; LIT_ENOUGH];
    let mut dist = vec![INVALID; DIST_ENOUGH];
    struct WriteTracker {
        writes: Vec<u64>,
        total_written: u64,
        first_write_bytes: u64,
        capture_out: bool,
        out_capture: Vec<u8>,
    }
    impl WriteTracker {
        fn emit(&mut self, slice: &[u8], total_decoded_now: u64) {
            if !slice.is_empty() {
                let n = slice.len() as u64;
                if self.writes.is_empty() {
                    self.first_write_bytes = total_decoded_now;
                }
                self.writes.push(n);
                self.total_written += n;
                if self.capture_out {
                    self.out_capture.extend_from_slice(slice);
                }
            }
        }
    }

    let mut wt = WriteTracker {
        writes: Vec::new(),
        total_written: 0,
        first_write_bytes: 0,
        capture_out,
        out_capture: if capture_out {
            Vec::with_capacity(gz.len() * 3)
        } else {
            Vec::new()
        },
    };
    let mut max_buffered: u64 = 0;
    let mut rewind_calls: u64 = 0;
    let mut rewind_bytes_rw: u64 = 0;
    let mut stored_copy_rw: u64 = 0;
    let mut crc_update_calls: u64 = 0;
    let mut crc_small_calls_lt_64: u64 = 0;
    let mut members: u64 = 0;
    let mut blocks_dyn: u64 = 0;
    let mut blocks_fix: u64 = 0;
    let mut blocks_sto_empty: u64 = 0;
    let mut blocks_sto_nonempty: u64 = 0;
    let mut stored_bytes: u64 = 0;
    let mut total_decoded: u64 = 0;

    let mut record_crc = |crc: &mut crc32fast::Hasher, slice: &[u8]| {
        if !slice.is_empty() {
            crc.update(slice);
            crc_update_calls += 1;
            if slice.len() < 64 {
                crc_small_calls_lt_64 += 1;
            }
        }
    };

    let mut pos = 0usize;
    let mut o = WINDOW;
    let mut flushed_o = WINDOW;
    let mut hashed_o = WINDOW;

    while pos < gz.len() {
        let body_start = parse_gzip_header(raw, pos).map_err(|e| (e, wt.total_written))?;
        if body_start + 8 > gz.len() {
            return Err(("truncated gzip trailer", wt.total_written));
        }
        members += 1;
        let mut b = Bits::at(&padded, gz.len(), body_start).map_err(|e| (e, wt.total_written))?;
        let mut crc = crc32fast::Hasher::new();
        let mut member_out = 0u64;
        if !policy.coalesce_members() {
            o = WINDOW;
            flushed_o = WINDOW;
            hashed_o = WINDOW;
        }
        let mut member_base = o;

        loop {
            let last = b.take(1).map_err(|e| (e, wt.total_written))? == 1;
            let t = b.take(2).map_err(|e| (e, wt.total_written))?;
            if t == 0 {
                b.align();
                let slen = b.take(16).map_err(|e| (e, wt.total_written))? as u16;
                let nlen = b.take(16).map_err(|e| (e, wt.total_written))? as u16;
                if slen != !nlen {
                    return Err(("stored length mismatch", wt.total_written));
                }
                let n = slen as usize;
                let start = (b.bitpos() / 8) as usize;
                let end = start
                    .checked_add(n)
                    .ok_or(("input overrun", wt.total_written))?;
                if end > gz.len() {
                    return Err(("input overrun", wt.total_written));
                }
                let src = &padded[start..end];
                b.pos = end;
                b.bb = 0;
                b.bc = 0;

                if src.is_empty() {
                    blocks_sto_empty += 1;
                } else {
                    blocks_sto_nonempty += 1;
                    stored_bytes += src.len() as u64;
                }

                if !policy.coalesce_stored() {
                    // Exact 0.1.1 baseline behavior
                    if o > WINDOW {
                        max_buffered = max_buffered.max((o - WINDOW) as u64);
                        let slice = &buf[WINDOW..o];
                        record_crc(&mut crc, slice);
                        wt.emit(slice, total_decoded);
                        if src.len() < WINDOW {
                            buf.copy_within(o - WINDOW..o, 0);
                            rewind_calls += 1;
                            rewind_bytes_rw += (2 * WINDOW) as u64;
                        }
                        o = WINDOW;
                        flushed_o = WINDOW;
                        hashed_o = WINDOW;
                    }
                    if !src.is_empty() {
                        total_decoded += src.len() as u64;
                        member_out += src.len() as u64;
                        record_crc(&mut crc, src);
                        wt.emit(src, total_decoded);
                        if src.len() >= WINDOW {
                            buf[..WINDOW].copy_from_slice(&src[src.len() - WINDOW..]);
                            rewind_calls += 1;
                            rewind_bytes_rw += (2 * WINDOW) as u64;
                        } else {
                            let keep = WINDOW - src.len();
                            buf.copy_within(src.len()..WINDOW, 0);
                            buf[keep..WINDOW].copy_from_slice(src);
                            rewind_calls += 1;
                            rewind_bytes_rw += (2 * WINDOW) as u64;
                        }
                    }
                    member_base = WINDOW - member_out.min(WINDOW as u64) as usize;
                } else if !src.is_empty() {
                    // Coalesced stored block: copy into `buf`, flushing+rewinding only when `safe_limit` fills
                    let mut rem = src;
                    while !rem.is_empty() {
                        if o >= safe_limit {
                            max_buffered = max_buffered.max((o - flushed_o) as u64);
                            record_crc(&mut crc, &buf[hashed_o..o]);
                            wt.emit(&buf[flushed_o..o], total_decoded);
                            let h = member_out.min(WINDOW as u64) as usize;
                            if h > 0 {
                                buf.copy_within(o - h..o, WINDOW - h);
                                rewind_calls += 1;
                                rewind_bytes_rw += (2 * h) as u64;
                            }
                            o = WINDOW;
                            flushed_o = WINDOW;
                            hashed_o = WINDOW;
                            member_base = WINDOW - h;
                        }
                        let take = rem.len().min(safe_limit - o);
                        buf[o..o + take].copy_from_slice(&rem[..take]);
                        stored_copy_rw += (2 * take) as u64;
                        o += take;
                        member_out += take as u64;
                        total_decoded += take as u64;
                        max_buffered = max_buffered.max((o - flushed_o) as u64);
                        rem = &rem[take..];
                    }
                }
            } else {
                match t {
                    1 => {
                        blocks_fix += 1;
                        let mut l = [0u8; 288];
                        l[..144].fill(8);
                        l[144..256].fill(9);
                        l[256..280].fill(7);
                        l[280..].fill(8);
                        let d = [5u8; 32];
                        build_opt(&mut lit, &l, LB, lit_entry, Allow::Incomplete)
                            .map_err(|e| (e, wt.total_written))?;
                        build_opt(&mut dist, &d, DB, dist_entry, Allow::Incomplete)
                            .map_err(|e| (e, wt.total_written))?;
                    }
                    2 => {
                        blocks_dyn += 1;
                        let hlit = b.take(5).map_err(|e| (e, wt.total_written))? as usize + 257;
                        let hdist = b.take(5).map_err(|e| (e, wt.total_written))? as usize + 1;
                        let hclen = b.take(4).map_err(|e| (e, wt.total_written))? as usize + 4;
                        if hlit > 286 || hdist > 30 {
                            return Err(("too many codes", wt.total_written));
                        }
                        const ORD: [usize; 19] = [
                            16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
                        ];
                        let mut pl = [0u8; 19];
                        for &i in &ORD[..hclen] {
                            pl[i] = b.take(3).map_err(|e| (e, wt.total_written))? as u8;
                        }
                        let mut pt = [INVALID; 128];
                        build_opt(
                            &mut pt,
                            &pl,
                            7,
                            |s, l| ((s as u32) << 16) | l,
                            Allow::Complete,
                        )
                        .map_err(|e| (e, wt.total_written))?;
                        let total = hlit + hdist;
                        let mut l = [0u8; 320 + 160];
                        let mut i = 0usize;
                        while i < total {
                            if b.bc < 15 {
                                b.refill().map_err(|e| (e, wt.total_written))?;
                            }
                            let e = pt[(b.bb & 127) as usize];
                            if e & EXC != 0 {
                                return Err(("invalid precode", wt.total_written));
                            }
                            let sl = e & 0xff;
                            b.bb >>= sl;
                            b.bc -= sl;
                            let sym = e >> 16;
                            if sym < 16 {
                                l[i] = sym as u8;
                                i += 1;
                            } else if sym == 16 {
                                if i == 0 {
                                    return Err((
                                        "repeat with no previous length",
                                        wt.total_written,
                                    ));
                                }
                                let n =
                                    3 + (b.take(2).map_err(|e| (e, wt.total_written))? as usize);
                                let v = l[i - 1];
                                for k in 0..n {
                                    l[i + k] = v;
                                }
                                i += n;
                            } else if sym == 17 {
                                let n =
                                    3 + (b.take(3).map_err(|e| (e, wt.total_written))? as usize);
                                i += n;
                            } else {
                                let n =
                                    11 + (b.take(7).map_err(|e| (e, wt.total_written))? as usize);
                                i += n;
                            }
                        }
                        if i > total {
                            return Err(("code lengths overflow", wt.total_written));
                        }
                        if l[256] == 0 {
                            return Err(("no end-of-block code", wt.total_written));
                        }
                        build_opt(&mut lit, &l[..hlit], LB, lit_entry, Allow::OneBit)
                            .map_err(|e| (e, wt.total_written))?;
                        build_opt(
                            &mut dist,
                            &l[hlit..total],
                            DB,
                            dist_entry,
                            Allow::OneBitOrNone,
                        )
                        .map_err(|e| (e, wt.total_written))?;
                    }
                    _ => return Err(("invalid block type", wt.total_written)),
                }

                // Decode block symbols
                const LM: u64 = (1 << LB) - 1;
                const DM: u64 = (1 << DB) - 1;
                loop {
                    if o >= safe_limit {
                        max_buffered = max_buffered.max((o - flushed_o) as u64);
                        record_crc(&mut crc, &buf[hashed_o..o]);
                        wt.emit(&buf[flushed_o..o], total_decoded);
                        let h = member_out.min(WINDOW as u64) as usize;
                        if h > 0 {
                            buf.copy_within(o - h..o, WINDOW - h);
                            rewind_calls += 1;
                            rewind_bytes_rw += (2 * h) as u64;
                        }
                        o = WINDOW;
                        flushed_o = WINDOW;
                        hashed_o = WINDOW;
                        member_base = WINDOW - h;
                    }
                    if b.bc < 56 {
                        b.refill().map_err(|e| (e, wt.total_written))?;
                    }
                    let mut e = lit[(b.bb & LM) as usize];
                    if e & SUB != 0 {
                        b.bb >>= e & 0x3f;
                        b.bc -= e & 0xff;
                        let sub_idx = ((e >> 16) & 0x7fff) as usize
                            + (b.bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize;
                        e = *lit
                            .get(sub_idx)
                            .ok_or(("invalid literal/length code", wt.total_written))?;
                    }
                    if e & LIT != 0 {
                        b.bb >>= e & 0x3f;
                        b.bc -= e & 0xff;
                        buf[o] = (e >> 16) as u8;
                        o += 1;
                        member_out += 1;
                        total_decoded += 1;
                        continue;
                    }
                    if e & EXC != 0 {
                        if e & EOB != 0 {
                            b.bb >>= e & 0x3f;
                            b.bc -= e & 0xff;
                            break;
                        }
                        return Err(("invalid literal/length code", wt.total_written));
                    }
                    let saved = b.bb;
                    b.bb >>= e & 0x3f;
                    b.bc -= e & 0xff;
                    let mlen = ((e >> 16) as usize + extra(saved, e)).min(258);
                    let mut d = dist[(b.bb & DM) as usize];
                    if d & SUB != 0 {
                        b.bb >>= d & 0x3f;
                        b.bc -= d & 0xff;
                        let sub_idx = ((d >> 16) & 0x7fff) as usize
                            + (b.bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize;
                        d = *dist
                            .get(sub_idx)
                            .ok_or(("invalid distance code", wt.total_written))?;
                    }
                    if d & EXC != 0 {
                        return Err(("invalid distance code", wt.total_written));
                    }
                    let saved = b.bb;
                    b.bb >>= d & 0x3f;
                    b.bc -= d & 0xff;
                    let dst = (d >> 16) as usize + extra(saved, d);
                    if dst == 0 || dst > o - member_base {
                        return Err(("distance too far back", wt.total_written));
                    }
                    for k in 0..mlen {
                        buf[o + k] = buf[o + k - dst];
                    }
                    o += mlen;
                    member_out += mlen as u64;
                    total_decoded += mlen as u64;
                }
                max_buffered = max_buffered.max((o - flushed_o) as u64);
            }
            if last {
                b.align();
                break;
            }
        }

        // End of member
        if o > hashed_o {
            record_crc(&mut crc, &buf[hashed_o..o]);
            hashed_o = o;
        }
        let end = (b.bitpos() / 8) as usize;
        if end > gz.len() {
            return Err(("truncated gzip trailer", wt.total_written));
        }

        if !policy.coalesce_stored() {
            // Exact 0.1.1 baseline wrote BEFORE verify_trailer!
            if o > flushed_o {
                max_buffered = max_buffered.max((o - flushed_o) as u64);
                wt.emit(&buf[flushed_o..o], total_decoded);
                flushed_o = o;
            }
            pos = verify_trailer(raw, end, crc.finalize(), member_out as u32)
                .map_err(|e| (e, wt.total_written))?;
        } else {
            // Coalesced policies verify trailer BEFORE flushing member tail!
            pos = verify_trailer(raw, end, crc.finalize(), member_out as u32)
                .map_err(|e| (e, wt.total_written))?;
            if (!policy.coalesce_members() && o > flushed_o)
                || (policy.coalesce_members() && o >= safe_limit)
            {
                max_buffered = max_buffered.max((o - flushed_o) as u64);
                wt.emit(&buf[flushed_o..o], total_decoded);
                o = WINDOW;
                flushed_o = WINDOW;
                hashed_o = WINDOW;
            }
        }
    }

    if o > flushed_o {
        max_buffered = max_buffered.max((o - flushed_o) as u64);
        wt.emit(&buf[flushed_o..o], total_decoded);
    }

    wt.writes.sort_unstable();
    let (wmin, wmed, wp95, wmax, wmean) = if wt.writes.is_empty() {
        (0, 0, 0, 0, 0.0)
    } else {
        let n = wt.writes.len();
        (
            wt.writes[0],
            wt.writes[n / 2],
            wt.writes[((n * 95) / 100).min(n - 1)],
            wt.writes[n - 1],
            wt.total_written as f64 / n as f64,
        )
    };
    let small_lt_4k = wt.writes.iter().filter(|&&w| w < 4096).count() as u64;
    let small_lt_64k = wt.writes.iter().filter(|&&w| w < 65536).count() as u64;
    let stream_buf_bytes = buf.len() as u64;

    Ok((
        DirectReport {
            workload: workload.to_string(),
            policy: policy.name().to_string(),
            compressed_bytes: gz.len() as u64,
            decoded_bytes: total_decoded,
            members,
            blocks_dyn,
            blocks_fix,
            blocks_sto_empty,
            blocks_sto_nonempty,
            stored_bytes,
            stream_buf_bytes,
            fits_l2_256k: stream_buf_bytes + ((LIT_ENOUGH + DIST_ENOUGH) * 4) as u64 <= 256 * 1024,
            sink_writes: wt.writes.len() as u64,
            sink_bytes_min: wmin,
            sink_bytes_median: wmed,
            sink_bytes_p95: wp95,
            sink_bytes_max: wmax,
            sink_bytes_mean: wmean,
            small_writes_lt_4k: small_lt_4k,
            small_writes_lt_64k: small_lt_64k,
            first_write_bytes: wt.first_write_bytes,
            max_buffered_bytes: max_buffered,
            rewind_calls,
            rewind_bytes_rw,
            stored_copy_rw,
            crc_update_calls,
            crc_small_calls_lt_64,
        },
        wt.out_capture,
    ))
}

/// Measure exact `sink.write_all` call distribution of `upigz::Decoder` under `chunk_size` (e.g. 1 MiB)
/// as the parallel/explicit-chunk comparator.
pub fn measure_decoder_sink_calls(
    workload: &str,
    policy: &str,
    gz: &[u8],
    threads: usize,
    chunk_size: usize,
) -> DirectReport {
    struct CountingSink {
        writes: Vec<u64>,
        total: u64,
        first: u64,
    }
    impl Write for CountingSink {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            if !buf.is_empty() {
                let n = buf.len() as u64;
                if self.writes.is_empty() {
                    self.first = n;
                }
                self.writes.push(n);
                self.total += n;
            }
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let inp = Input::from(gz.to_vec());
    let mut dec = Decoder::new().threads(threads).chunk_size(chunk_size);
    let mut sink = CountingSink {
        writes: Vec::new(),
        total: 0,
        first: 0,
    };
    let n_out = dec.decode_to(&inp, &mut sink).expect("decoder decode_to");
    assert_eq!(n_out, sink.total);
    let mut w = sink.writes;
    w.sort_unstable();
    let (wmin, wmed, wp95, wmax, wmean) = if w.is_empty() {
        (0, 0, 0, 0, 0.0)
    } else {
        let len = w.len();
        (
            w[0],
            w[len / 2],
            w[((len * 95) / 100).min(len - 1)],
            w[len - 1],
            sink.total as f64 / len as f64,
        )
    };
    DirectReport {
        workload: workload.to_string(),
        policy: policy.to_string(),
        compressed_bytes: gz.len() as u64,
        decoded_bytes: sink.total,
        members: 0,
        blocks_dyn: 0,
        blocks_fix: 0,
        blocks_sto_empty: 0,
        blocks_sto_nonempty: 0,
        stored_bytes: 0,
        stream_buf_bytes: 0,
        fits_l2_256k: false,
        sink_writes: w.len() as u64,
        sink_bytes_min: wmin,
        sink_bytes_median: wmed,
        sink_bytes_p95: wp95,
        sink_bytes_max: wmax,
        sink_bytes_mean: wmean,
        small_writes_lt_4k: w.iter().filter(|&&x| x < 4096).count() as u64,
        small_writes_lt_64k: w.iter().filter(|&&x| x < 65536).count() as u64,
        first_write_bytes: sink.first,
        max_buffered_bytes: wmax,
        rewind_calls: 0,
        rewind_bytes_rw: 0,
        stored_copy_rw: 0,
        crc_update_calls: 0,
        crc_small_calls_lt_64: 0,
    }
}

/// Deterministic generator for direct-streaming & flush-boundary workloads (stored under `cache_dir`).
pub fn ensure_direct_workloads(cache_dir: &Path) -> Vec<(String, PathBuf)> {
    fs::create_dir_all(cache_dir).expect("create direct workload cache dir");
    let py = r#"
import pathlib, struct, sys, zlib

out_dir = pathlib.Path(sys.argv[1])

def write_if_missing(name, fn):
    p = out_dir / f"{name}.gz"
    if not p.exists():
        p.write_bytes(fn())
    return p

def make_sync_lines(n_lines, line_len):
    co = zlib.compressobj(level=6, method=zlib.DEFLATED, wbits=16 + 15)
    parts = []
    pad = "x" * max(0, line_len - 28)
    for i in range(n_lines):
        if line_len == 42:
            line = f"2026-12-30T18:00:00Z seq={i:06d} status=ok\n".encode()
        elif line_len == 16:
            line = f"seq={i:06d} ok!\n".encode()[:16]
        else:
            line = f"2026-12-30 seq={i:06d} {pad}\n".encode()[:line_len]
        parts.append(co.compress(line))
        parts.append(co.flush(zlib.Z_SYNC_FLUSH))
    parts.append(co.flush(zlib.Z_FINISH))
    return b"".join(parts)

def make_stored_blocks(n_blocks, block_len):
    # Raw gzip with explicit BTYPE=0 stored blocks
    hdr = bytes([0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3])
    parts = [hdr]
    crc = 0
    total = 0
    # Deterministic payload template
    base = (b"0123456789abcdefABCDEF_-[]{}().,;:" * ((block_len // 34) + 2))
    for i in range(n_blocks):
        final = 1 if i == n_blocks - 1 else 0
        off = (i * 13) % 34
        chunk = base[off:off + block_len]
        crc = zlib.crc32(chunk, crc)
        total = (total + block_len) & 0xffffffff
        parts.append(struct.pack("<BHH", final, block_len, (~block_len) & 0xffff))
        parts.append(chunk)
    parts.append(struct.pack("<II", crc & 0xffffffff, total))
    return b"".join(parts)

def make_empty_stored_bursts():
    # Dynamic/fixed blocks interleaved with bursts of 10 empty stored blocks (testing history + flush)
    co = zlib.compressobj(level=6, method=zlib.DEFLATED, wbits=16 + 15)
    parts = []
    block = (b'{"entity":"Q12345","label":"municipality in district","val":42}\n' * 64)
    for i in range(1000):
        rec = block.replace(b"12345", f"{i:05d}".encode())
        parts.append(co.compress(rec))
        for _ in range(10):
            parts.append(co.flush(zlib.Z_SYNC_FLUSH))
    parts.append(co.flush(zlib.Z_FINISH))
    return b"".join(parts)

def make_concat_members(n_members, member_len):
    parts = []
    pad = "ab cd ef gh ij kl mn op " * ((member_len // 24) + 2)
    for i in range(n_members):
        payload = f"member={i:06d} {pad}\n".encode()[:member_len]
        co = zlib.compressobj(level=6, method=zlib.DEFLATED, wbits=16 + 15)
        parts.append(co.compress(payload) + co.flush(zlib.Z_FINISH))
    return b"".join(parts)

write_if_missing("sync_lines_42b_500k", lambda: make_sync_lines(500_000, 42))
write_if_missing("sync_lines_16b_200k", lambda: make_sync_lines(200_000, 16))
write_if_missing("sync_lines_256b_100k", lambda: make_sync_lines(100_000, 256))
write_if_missing("sync_lines_1k_32k", lambda: make_sync_lines(32_000, 1024))
write_if_missing("sync_lines_4k_8k", lambda: make_sync_lines(8_000, 4096))
write_if_missing("stored_small_128b_100k", lambda: make_stored_blocks(100_000, 128))
write_if_missing("stored_full_64k_512", lambda: make_stored_blocks(512, 65535))
write_if_missing("empty_stored_bursts", make_empty_stored_bursts)
write_if_missing("concat_small_256b_20k", lambda: make_concat_members(20_000, 256))
write_if_missing("concat_bgzf_64k_512", lambda: make_concat_members(512, 65536))
write_if_missing("tiny_100b", lambda: make_concat_members(1, 100))
"#;
    let status = Command::new("python3")
        .arg("-c")
        .arg(py)
        .arg(cache_dir)
        .stdin(Stdio::null())
        .status()
        .expect("run python3 direct workload generator");
    assert!(status.success(), "direct workload generator failed");

    let mut list = Vec::new();
    // Include real wd-256 and silesia if available in local cache
    for (name, candidates) in [
        (
            "wd-256",
            vec![
                PathBuf::from("target/i9-receipt/wd-256.gz"),
                PathBuf::from(std::env::var("HOME").unwrap_or_default())
                    .join(".cache/upigz/qual-0.1.1/wd-256.gz"),
            ],
        ),
        (
            "silesia",
            vec![PathBuf::from(std::env::var("HOME").unwrap_or_default())
                .join(".cache/upigz/qual-0.1.1/silesia.gz")],
        ),
    ] {
        if let Some(p) = candidates.into_iter().find(|p| p.exists()) {
            list.push((name.to_string(), p));
        }
    }
    for name in [
        "sync_lines_42b_500k",
        "sync_lines_16b_200k",
        "sync_lines_256b_100k",
        "sync_lines_1k_32k",
        "sync_lines_4k_8k",
        "stored_small_128b_100k",
        "stored_full_64k_512",
        "empty_stored_bursts",
        "concat_small_256b_20k",
        "concat_bgzf_64k_512",
        "tiny_100b",
    ] {
        list.push((name.to_string(), cache_dir.join(format!("{name}.gz"))));
    }
    list
}

/// Damaged-input leak witnesses: compare bytes written to `sink` before `Err` across policies.
pub fn run_damaged_leak_witnesses() -> Vec<(String, String, u64, &'static str)> {
    // 1. Single 1 KiB member with corrupted CRC
    let raw = vec![b'A'; 1024];
    let mut bad_crc = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3];
    // stored block of 1024 B (bfinal=1, btype=0)
    bad_crc.push(1);
    bad_crc.extend_from_slice(&(1024u16).to_le_bytes());
    bad_crc.extend_from_slice(&(!1024u16).to_le_bytes());
    bad_crc.extend_from_slice(&raw);
    bad_crc.extend_from_slice(&(crc32fast::hash(&raw) ^ 0xdead_beef).to_le_bytes());
    bad_crc.extend_from_slice(&(1024u32).to_le_bytes());

    // 2. Two concatenated 256 B members: member 0 valid, member 1 bad CRC
    let m0 = vec![b'B'; 256];
    let m1 = vec![b'C'; 256];
    let mut bad_concat = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3, 1];
    bad_concat.extend_from_slice(&(256u16).to_le_bytes());
    bad_concat.extend_from_slice(&(!256u16).to_le_bytes());
    bad_concat.extend_from_slice(&m0);
    bad_concat.extend_from_slice(&crc32fast::hash(&m0).to_le_bytes());
    bad_concat.extend_from_slice(&(256u32).to_le_bytes());
    bad_concat.extend_from_slice(&[0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3, 1]);
    bad_concat.extend_from_slice(&(256u16).to_le_bytes());
    bad_concat.extend_from_slice(&(!256u16).to_le_bytes());
    bad_concat.extend_from_slice(&m1);
    bad_concat.extend_from_slice(&(crc32fast::hash(&m1) ^ 1).to_le_bytes());
    bad_concat.extend_from_slice(&(256u32).to_le_bytes());

    let mut out = Vec::new();
    for (wname, data) in [
        ("damaged_1k_bad_crc", &bad_crc),
        ("damaged_concat_m0_ok_m1_bad", &bad_concat),
    ] {
        for &pol in DirectPolicy::all() {
            let Err((err, leaked)) = run_direct_model(wname, data, pol, false) else {
                panic!("expected Err on {wname}");
            };
            out.push((wname.to_string(), pol.name().to_string(), leaked, err));
        }
    }
    out
}
