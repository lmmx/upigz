//! Deterministic structural census of gzip/DEFLATE streams for price-model calibration
//! and out-of-sample held-out validation. Completely off the hot decoding path.

use upigz_integration_candidate::lut_finder::find_chunks_parallel_nibble;
use upigz_integration_candidate::m3a::finder::pad_input;
use upigz_integration_candidate::m3a::gzip::{parse_header, verify_trailer};
use upigz_integration_candidate::m3a::tokens::{
    RewindSize, MAX_LIT_ONLY, MAX_LIT_RUN, WINDOW,
};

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

#[derive(Clone, Debug, Default)]
pub struct Census {
    pub gz_bytes: u64,
    pub deflate_bytes: u64,
    pub raw_bytes: u64,
    pub members: u64,
    pub chunk_bytes: u64,
    pub blocks_stored: u64,
    pub blocks_fixed: u64,
    pub blocks_dynamic: u64,
    pub stored_bytes: u64,
    pub lit_syms: u64,
    pub match_syms: u64,
    pub eob_syms: u64,
    pub lit_sub_lookups: u64,
    pub dist_sub_lookups: u64,
    pub lit_bits_sum: u64,
    pub dist_bits_sum: u64,
    pub lit_run_exit_0: u64,
    pub lit_run_exit_1: u64,
    pub lit_run_exit_2: u64,
    pub lit_run_cont_3: u64,
    // LZ77 match classes
    pub m_d1_le32: u64,
    pub m_d1_gt32: u64,
    pub bytes_d1: u64,
    pub m_d2_7: u64,
    pub bytes_d2_7: u64,
    pub m_d8_31: u64,
    pub bytes_d8_31: u64,
    pub m_d32p_le32: u64,
    pub m_d32p_gt32: u64,
    pub bytes_d32p: u64,
    pub copy_vec32_iters: u64,
    pub copy_u16_vec16_iters: u64,
    pub match_bytes_total: u64,
    pub match_len_sum: u64,
    pub match_dist_ge_16k: u64,
    pub match_dist_ge_4k: u64,
    // Header & table build stats
    pub hlit_sum: u64,
    pub hdist_sum: u64,
    pub hclen_sum: u64,
    pub header_precode_syms: u64,
    pub subtable_entries_lit: u64,
    pub subtable_entries_dist: u64,
    // Speculative / parallel / token stats
    pub finder_scan_bytes: u64,
    pub chunks_found: u64,
    pub chunks_kept: u64,
    pub chunks_lt32k: u64,
    pub ring_rewinds_r192k: u64,
    pub ring_rewind_u16_copied: u64,
    pub m3a_cmds: u64,
    pub m3a_lits: u64,
    pub m3a_lit_only_cmds: u64,
    pub m3a_tok_bytes: u64,
    pub crc_stripes_64k: u64,
    pub m0_lit_bytes: u64,
    pub m0_marker_bytes: u64,
}

impl Census {
    pub fn to_json(&self) -> String {
        let ratio = if self.gz_bytes > 0 {
            self.raw_bytes as f64 / self.gz_bytes as f64
        } else {
            0.0
        };
        format!(
            concat!(
                "{{\n",
                "  \"gz_bytes\": {}, \"deflate_bytes\": {}, \"raw_bytes\": {}, \"ratio\": {:.6},\n",
                "  \"members\": {}, \"chunk_bytes\": {},\n",
                "  \"blocks_stored\": {}, \"blocks_fixed\": {}, \"blocks_dynamic\": {}, \"stored_bytes\": {},\n",
                "  \"lit_syms\": {}, \"match_syms\": {}, \"eob_syms\": {},\n",
                "  \"lit_sub_lookups\": {}, \"dist_sub_lookups\": {},\n",
                "  \"lit_bits_sum\": {}, \"dist_bits_sum\": {},\n",
                "  \"lit_run_exit_0\": {}, \"lit_run_exit_1\": {}, \"lit_run_exit_2\": {}, \"lit_run_cont_3\": {},\n",
                "  \"m_d1_le32\": {}, \"m_d1_gt32\": {}, \"bytes_d1\": {},\n",
                "  \"m_d2_7\": {}, \"bytes_d2_7\": {},\n",
                "  \"m_d8_31\": {}, \"bytes_d8_31\": {},\n",
                "  \"m_d32p_le32\": {}, \"m_d32p_gt32\": {}, \"bytes_d32p\": {},\n",
                "  \"copy_vec32_iters\": {}, \"copy_u16_vec16_iters\": {},\n",
                "  \"match_bytes_total\": {}, \"match_len_sum\": {},\n",
                "  \"match_dist_ge_4k\": {}, \"match_dist_ge_16k\": {},\n",
                "  \"hlit_sum\": {}, \"hdist_sum\": {}, \"hclen_sum\": {}, \"header_precode_syms\": {},\n",
                "  \"subtable_entries_lit\": {}, \"subtable_entries_dist\": {},\n",
                "  \"finder_scan_bytes\": {}, \"chunks_found\": {}, \"chunks_kept\": {}, \"chunks_lt32k\": {},\n",
                "  \"ring_rewinds_r192k\": {}, \"ring_rewind_u16_copied\": {},\n",
                "  \"m3a_cmds\": {}, \"m3a_lits\": {}, \"m3a_lit_only_cmds\": {}, \"m3a_tok_bytes\": {},\n",
                "  \"crc_stripes_64k\": {}, \"m0_lit_bytes\": {}, \"m0_marker_bytes\": {}\n",
                "}}"
            ),
            self.gz_bytes,
            self.deflate_bytes,
            self.raw_bytes,
            ratio,
            self.members,
            self.chunk_bytes,
            self.blocks_stored,
            self.blocks_fixed,
            self.blocks_dynamic,
            self.stored_bytes,
            self.lit_syms,
            self.match_syms,
            self.eob_syms,
            self.lit_sub_lookups,
            self.dist_sub_lookups,
            self.lit_bits_sum,
            self.dist_bits_sum,
            self.lit_run_exit_0,
            self.lit_run_exit_1,
            self.lit_run_exit_2,
            self.lit_run_cont_3,
            self.m_d1_le32,
            self.m_d1_gt32,
            self.bytes_d1,
            self.m_d2_7,
            self.bytes_d2_7,
            self.m_d8_31,
            self.bytes_d8_31,
            self.m_d32p_le32,
            self.m_d32p_gt32,
            self.bytes_d32p,
            self.copy_vec32_iters,
            self.copy_u16_vec16_iters,
            self.match_bytes_total,
            self.match_len_sum,
            self.match_dist_ge_4k,
            self.match_dist_ge_16k,
            self.hlit_sum,
            self.hdist_sum,
            self.hclen_sum,
            self.header_precode_syms,
            self.subtable_entries_lit,
            self.subtable_entries_dist,
            self.finder_scan_bytes,
            self.chunks_found,
            self.chunks_kept,
            self.chunks_lt32k,
            self.ring_rewinds_r192k,
            self.ring_rewind_u16_copied,
            self.m3a_cmds,
            self.m3a_lits,
            self.m3a_lit_only_cmds,
            self.m3a_tok_bytes,
            self.crc_stripes_64k,
            self.m0_lit_bytes,
            self.m0_marker_bytes,
        )
    }
}

struct Bits<'a> {
    inp: &'a [u8],
    pos: usize,
    bb: u64,
    bc: u32,
}

impl<'a> Bits<'a> {
    fn new(inp: &'a [u8], pos: usize) -> Self {
        Self {
            inp,
            pos,
            bb: 0,
            bc: 0,
        }
    }
    fn refill(&mut self) -> Result<(), &'static str> {
        let w = self.inp.get(self.pos..self.pos + 8).ok_or("input overrun")?;
        self.bb |= u64::from_le_bytes(w.try_into().unwrap()) << self.bc;
        self.pos += (7 - ((self.bc >> 3) & 7)) as usize;
        self.bc |= 56;
        Ok(())
    }
    fn take(&mut self, n: u32) -> Result<u32, &'static str> {
        if self.bc < n {
            self.refill()?;
        }
        let v = (self.bb & ((1u64 << n) - 1)) as u32;
        self.bb >>= n;
        self.bc -= n;
        Ok(v)
    }
    fn align(&mut self) {
        let d = self.bc & 7;
        self.bb >>= d;
        self.bc -= d;
    }
    fn byte_pos(&self) -> usize {
        self.pos - (self.bc as usize >> 3)
    }
    fn bitpos(&self) -> u64 {
        self.pos as u64 * 8 - self.bc as u64
    }
}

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

fn dist_entry(sym: usize, l: u32) -> u32 {
    if sym < 30 {
        ((DIST_BASE[sym] as u32) << 16) | (l << 8) | (l + DIST_EXTRA[sym] as u32)
    } else {
        INVALID | l
    }
}

fn build_table<F: Fn(usize, u32) -> u32>(
    table: &mut [u32],
    lens: &[u8],
    bits: u32,
    entry: F,
) -> Result<usize, &'static str> {
    let mut count = [0u16; 16];
    for &l in lens {
        count[l as usize] += 1;
    }
    count[0] = 0;
    let mut left: i32 = 1;
    for c in &count[1..] {
        left = (left << 1) - *c as i32;
        if left < 0 {
            return Err("over-subscribed code");
        }
    }
    let mut next = [0u32; 16];
    let mut code = 0u32;
    for l in 1..16 {
        code = (code + count[l - 1] as u32) << 1;
        next[l] = code;
    }
    let main = 1usize << bits;
    table[..main].fill(INVALID);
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
    Ok(end - main)
}

pub fn analyze_gzip(raw_gz: &[u8], chunk_bytes: usize) -> Result<Census, &'static str> {
    let padded = pad_input(raw_gz);
    let mut c = Census {
        gz_bytes: raw_gz.len() as u64,
        chunk_bytes: chunk_bytes as u64,
        ..Census::default()
    };
    let rewind_at = RewindSize::R192K.rewind_at();
    let mut pos = 0usize;

    while pos < raw_gz.len() {
        let body = parse_header(raw_gz, pos)?;
        if body + 8 > raw_gz.len() {
            return Err("truncated gzip trailer");
        }
        let body_end = raw_gz.len() - 8;
        c.deflate_bytes += (body_end - body) as u64;
        c.members += 1;

        let starts = find_chunks_parallel_nibble(&padded, body, body_end, chunk_bytes, 1);
        let n_found = starts.len() - 1;
        c.chunks_found += n_found as u64;
        // Count exact bytes scanned by finder across candidate windows [k*chunk_bytes, (k+1)*chunk_bytes)
        let n0 = ((body_end - body) + chunk_bytes - 1) / chunk_bytes.max(1);
        for k in 1..n0 {
            let from = (body + k * chunk_bytes) as u64 * 8;
            let to = ((body + (k + 1) * chunk_bytes).min(body_end)) as u64 * 8;
            let found_bp = starts[1..n_found].iter().copied().find(|&bp| bp >= from && bp < to);
            let stop = found_bp.unwrap_or(to);
            c.finder_scan_bytes += (stop.saturating_sub(from) + 7) / 8;
        }

        let mut b = Bits::new(&padded, body);
        let mut lit = vec![INVALID; LIT_ENOUGH];
        let mut dist = vec![INVALID; DIST_ENOUGH];
        let mut out = Vec::<u8>::new();
        let mut member_out = 0u64;
        let mut chunk_idx = 0usize;
        let mut chunk_out = 0usize;
        let mut ring_o = WINDOW;
        let mut pending_lit_run = 0u32;
        let mut lit_run_mod3;
        // Track whether each byte in the current chunk originates from prior chunk window (M0 marker estimate)
        let mut is_marker = Vec::<u8>::new();

        let flush_pending = |c: &mut Census, run: &mut u32| {
            let mut r = *run;
            while r > MAX_LIT_RUN {
                let n = r.min(MAX_LIT_ONLY);
                c.m3a_lit_only_cmds += 1;
                c.m3a_cmds += 1;
                r -= n;
            }
            *run = r;
        };

        let start_new_chunk = |c: &mut Census,
                                 chunk_out: &mut usize,
                                 ring_o: &mut usize,
                                 pending_lit_run: &mut u32,
                                 is_marker: &mut Vec<u8>| {
            flush_pending(c, pending_lit_run);
            if *pending_lit_run > 0 {
                c.m3a_lit_only_cmds += 1;
                c.m3a_cmds += 1;
                *pending_lit_run = 0;
            }
            if *chunk_out < WINDOW {
                c.chunks_lt32k += 1;
            }
            c.crc_stripes_64k += ((*chunk_out as u64) + 65535) / 65536;
            c.chunks_kept += 1;
            *chunk_out = 0;
            *ring_o = WINDOW;
            is_marker.clear();
            is_marker.resize(WINDOW, 1);
        };
        is_marker.resize(WINDOW, 1);

        let mut hasher = crc32fast::Hasher::new();
        loop {
            let cur_bp = b.bitpos();
            if chunk_idx + 1 < n_found && cur_bp >= starts[chunk_idx + 1] {
                if cur_bp == starts[chunk_idx + 1] {
                    start_new_chunk(&mut c, &mut chunk_out, &mut ring_o, &mut pending_lit_run, &mut is_marker);
                    chunk_idx += 1;
                } else {
                    while chunk_idx + 1 < n_found && starts[chunk_idx + 1] < cur_bp {
                        chunk_idx += 1;
                    }
                    if chunk_idx + 1 < n_found && cur_bp == starts[chunk_idx + 1] {
                        start_new_chunk(&mut c, &mut chunk_out, &mut ring_o, &mut pending_lit_run, &mut is_marker);
                        chunk_idx += 1;
                    }
                }
            }

            let last = b.take(1)? == 1;
            let bt = b.take(2)?;
            if bt == 0 {
                c.blocks_stored += 1;
                b.align();
                let p = b.byte_pos();
                let h = padded.get(p..p + 4).ok_or("input overrun")?;
                let len = u16::from_le_bytes([h[0], h[1]]) as usize;
                let nlen = (!u16::from_le_bytes([h[2], h[3]])) as usize;
                if len != nlen {
                    return Err("stored length mismatch");
                }
                let src = padded.get(p + 4..p + 4 + len).ok_or("input overrun")?;
                out.extend_from_slice(src);
                hasher.update(src);
                is_marker.resize(is_marker.len() + len, 0);
                c.stored_bytes += len as u64;
                c.m3a_lits += len as u64;
                c.m0_lit_bytes += len as u64;
                pending_lit_run += len as u32;
                flush_pending(&mut c, &mut pending_lit_run);
                ring_o += len;
                while ring_o >= rewind_at {
                    c.ring_rewinds_r192k += 1;
                    c.ring_rewind_u16_copied += WINDOW as u64;
                    ring_o -= rewind_at - WINDOW;
                }
                chunk_out += len;
                member_out += len as u64;
                b = Bits::new(&padded, p + 4 + len);
            } else {
                if bt == 1 {
                    c.blocks_fixed += 1;
                    let mut l = [0u8; 320];
                    l[..144].fill(8);
                    l[144..256].fill(9);
                    l[256..280].fill(7);
                    l[280..288].fill(8);
                    l[288..320].fill(5);
                    c.subtable_entries_lit += build_table(&mut lit, &l[..288], LB, lit_entry)? as u64;
                    c.subtable_entries_dist += build_table(&mut dist, &l[288..320], DB, dist_entry)? as u64;
                } else if bt == 2 {
                    c.blocks_dynamic += 1;
                    let hlit = b.take(5)? as usize + 257;
                    let hdist = b.take(5)? as usize + 1;
                    let hclen = b.take(4)? as usize + 4;
                    if hlit > 286 || hdist > 30 {
                        return Err("too many codes");
                    }
                    c.hlit_sum += hlit as u64;
                    c.hdist_sum += hdist as u64;
                    c.hclen_sum += hclen as u64;
                    const ORD: [usize; 19] = [
                        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
                    ];
                    let mut pl = [0u8; 19];
                    for &i in &ORD[..hclen] {
                        pl[i] = b.take(3)? as u8;
                    }
                    let mut pt = [INVALID; 128];
                    build_table(&mut pt, &pl, 7, |s, l| ((s as u32) << 16) | l)?;
                    let total = hlit + hdist;
                    let mut l = [0u8; 320 + 160];
                    let mut i = 0;
                    while i < total {
                        if b.bc < 56 {
                            b.refill()?;
                        }
                        let e = pt[(b.bb & 127) as usize];
                        if e & EXC != 0 {
                            return Err("invalid precode");
                        }
                        c.header_precode_syms += 1;
                        let sl = e & 0xff;
                        b.bb >>= sl;
                        b.bc -= sl;
                        let sym = e >> 16;
                        if sym < 16 {
                            l[i] = sym as u8;
                            i += 1;
                        } else if sym == 16 {
                            if i == 0 {
                                return Err("repeat err");
                            }
                            let n = 3 + b.take(2)? as usize;
                            let v = l[i - 1];
                            l[i..i + n].fill(v);
                            i += n;
                        } else if sym == 17 {
                            let n = 3 + b.take(3)? as usize;
                            l[i..i + n].fill(0);
                            i += n;
                        } else {
                            let n = 11 + b.take(7)? as usize;
                            l[i..i + n].fill(0);
                            i += n;
                        }
                    }
                    c.subtable_entries_lit += build_table(&mut lit, &l[..hlit], LB, lit_entry)? as u64;
                    c.subtable_entries_dist += build_table(&mut dist, &l[hlit..total], DB, dist_entry)? as u64;
                } else {
                    return Err("invalid block type");
                }

                // Decode symbols
                lit_run_mod3 = 0;
                loop {
                    if b.bc < 56 {
                        b.refill()?;
                    }
                    let mut e = lit[(b.bb & ((1 << LB) - 1)) as usize];
                    if e & SUB != 0 {
                        c.lit_sub_lookups += 1;
                        let cl = e & 0xff;
                        b.bb >>= cl;
                        b.bc -= cl;
                        c.lit_bits_sum += cl as u64;
                        e = lit[((e >> 16) & 0x7fff) as usize
                            + (b.bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize];
                    }
                    let cl = e & 0xff;
                    if e & LIT != 0 {
                        c.lit_syms += 1;
                        c.lit_bits_sum += cl as u64;
                        c.m3a_lits += 1;
                        c.m0_lit_bytes += 1;
                        b.bb >>= cl;
                        b.bc -= cl;
                        let byte = (e >> 16) as u8;
                        out.push(byte);
                        hasher.update(&[byte]);
                        is_marker.push(0);
                        member_out += 1;
                        chunk_out += 1;
                        pending_lit_run += 1;
                        if pending_lit_run > MAX_LIT_RUN {
                            flush_pending(&mut c, &mut pending_lit_run);
                        }
                        ring_o += 1;
                        if ring_o >= rewind_at {
                            c.ring_rewinds_r192k += 1;
                            c.ring_rewind_u16_copied += WINDOW as u64;
                            ring_o -= rewind_at - WINDOW;
                        }
                        lit_run_mod3 += 1;
                        if lit_run_mod3 == 3 {
                            c.lit_run_cont_3 += 1;
                            lit_run_mod3 = 0;
                        }
                        continue;
                    }
                    // Non-literal exit from 3-unroll iteration
                    match lit_run_mod3 {
                        0 => c.lit_run_exit_0 += 1,
                        1 => c.lit_run_exit_1 += 1,
                        _ => c.lit_run_exit_2 += 1,
                    }
                    lit_run_mod3 = 0;

                    if e & EXC != 0 {
                        if e & EOB != 0 {
                            b.bb >>= cl;
                            b.bc -= cl;
                            c.eob_syms += 1;
                            c.lit_bits_sum += cl as u64;
                            break;
                        }
                        return Err("invalid lit/len code");
                    }
                    let saved = b.bb;
                    b.bb >>= e & 0x3f;
                    b.bc -= cl;
                    c.lit_bits_sum += cl as u64;
                    let len = (e >> 16) as usize
                        + ((saved & !(u64::MAX << (e & 0x3f))) >> ((e >> 8) & 0xf)) as usize;
                    let mut d = dist[(b.bb & ((1 << DB) - 1)) as usize];
                    if d & SUB != 0 {
                        c.dist_sub_lookups += 1;
                        let dl = d & 0xff;
                        b.bb >>= dl;
                        b.bc -= dl;
                        c.dist_bits_sum += dl as u64;
                        d = dist[((d >> 16) & 0x7fff) as usize
                            + (b.bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize];
                    }
                    if d & EXC != 0 {
                        return Err("invalid dist code");
                    }
                    let saved = b.bb;
                    let dl = d & 0xff;
                    b.bb >>= d & 0x3f;
                    b.bc -= dl;
                    c.dist_bits_sum += dl as u64;
                    let dst = (d >> 16) as usize
                        + ((saved & !(u64::MAX << (d & 0x3f))) >> ((d >> 8) & 0xf)) as usize;
                    if dst == 0 || dst > out.len() {
                        return Err("distance too far back");
                    }

                    c.match_syms += 1;
                    c.match_bytes_total += len as u64;
                    c.match_len_sum += len as u64;
                    if dst >= 4096 {
                        c.match_dist_ge_4k += 1;
                    }
                    if dst >= 16384 {
                        c.match_dist_ge_16k += 1;
                    }
                    if dst == 1 {
                        if len <= 32 {
                            c.m_d1_le32 += 1;
                        } else {
                            c.m_d1_gt32 += 1;
                        }
                        c.bytes_d1 += len as u64;
                    } else if dst < 8 {
                        c.m_d2_7 += 1;
                        c.bytes_d2_7 += len as u64;
                    } else if dst < 32 {
                        c.m_d8_31 += 1;
                        c.bytes_d8_31 += len as u64;
                    } else {
                        if len <= 32 {
                            c.m_d32p_le32 += 1;
                        } else {
                            c.m_d32p_gt32 += 1;
                        }
                        c.bytes_d32p += len as u64;
                    }
                    c.copy_vec32_iters += ((len + 31) / 32) as u64;
                    c.copy_u16_vec16_iters += ((len + 15) / 16) as u64;

                    // Token cmd count
                    flush_pending(&mut c, &mut pending_lit_run);
                    c.m3a_cmds += 1;
                    pending_lit_run = 0;

                    let start_o = out.len();
                    for t in 0..len {
                        let byte = out[start_o + t - dst];
                        out.push(byte);
                    }
                    hasher.update(&out[start_o..start_o + len]);
                    let m_base = is_marker.len();
                    for t in 0..len {
                        let mk = is_marker[m_base + t - dst];
                        is_marker.push(mk);
                        if mk != 0 {
                            c.m0_marker_bytes += 1;
                        } else {
                            c.m0_lit_bytes += 1;
                        }
                    }
                    member_out += len as u64;
                    chunk_out += len;
                    ring_o += len;
                    if ring_o >= rewind_at {
                        c.ring_rewinds_r192k += 1;
                        c.ring_rewind_u16_copied += WINDOW as u64;
                        ring_o -= rewind_at - WINDOW;
                    }
                }
            }
            if last {
                b.align();
                break;
            }
        }
        // Final chunk accounting
        flush_pending(&mut c, &mut pending_lit_run);
        if pending_lit_run > 0 {
            c.m3a_lit_only_cmds += 1;
            c.m3a_cmds += 1;
        }
        if chunk_out < WINDOW {
            c.chunks_lt32k += 1;
        }
        c.crc_stripes_64k += ((chunk_out as u64) + 65535) / 65536;
        c.chunks_kept += 1;

        let end_byte = b.byte_pos();
        pos = verify_trailer(raw_gz, end_byte, hasher.finalize(), member_out as u32)?;
        c.raw_bytes += member_out;
    }
    c.m3a_tok_bytes = c.m3a_lits + c.m3a_cmds * 4;
    Ok(c)
}
