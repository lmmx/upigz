#![forbid(unsafe_code)]

use std::collections::BTreeMap;

pub const WINDOW: usize = 32_768;
pub const SYM_BASE: u16 = 0x8000;
pub const MAX_LIT_RUN: u32 = 510;
pub const LIT_ONLY_TAG: u32 = 0xFF80_0000;
pub const MAX_LIT_ONLY: u32 = 0x7F_FFFF;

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
const CL_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

#[inline]
pub fn bitset_get(bs: &[u64; 4], b: u8) -> bool {
    (bs[(b >> 6) as usize] >> (b & 63)) & 1 != 0
}

#[inline]
pub fn bitset_set(bs: &mut [u64; 4], b: u8) {
    bs[(b >> 6) as usize] |= 1u64 << (b & 63);
}

#[inline]
pub fn bitset_or(dst: &mut [u64; 4], src: &[u64; 4]) {
    for i in 0..4 {
        dst[i] |= src[i];
    }
}

#[inline]
pub fn bitset_count(bs: &[u64; 4]) -> usize {
    (bs[0].count_ones() + bs[1].count_ones() + bs[2].count_ones() + bs[3].count_ones()) as usize
}

#[inline]
pub fn bitset_intersects(a: &[u64; 4], b: &[u64; 4]) -> bool {
    ((a[0] & b[0]) | (a[1] & b[1]) | (a[2] & b[2]) | (a[3] & b[3])) != 0
}

#[inline]
pub fn bitset_and_count(a: &[u64; 4], b: &[u64; 4]) -> usize {
    ((a[0] & b[0]).count_ones()
        + (a[1] & b[1]).count_ones()
        + (a[2] & b[2]).count_ones()
        + (a[3] & b[3]).count_ones()) as usize
}

struct BitReader<'a> {
    data: &'a [u8],
    bitpos: usize,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8], bitpos: usize) -> Self {
        Self { data, bitpos }
    }
    #[inline]
    fn read_bits(&mut self, n: u32) -> Result<u32, &'static str> {
        if n == 0 {
            return Ok(0);
        }
        let byte_idx = self.bitpos >> 3;
        let bit_off = self.bitpos & 7;
        if self.bitpos + (n as usize) > self.data.len() * 8 {
            return Err("unexpected EOF in bitreader");
        }
        let mut v: u64 = 0;
        let max_bytes = ((bit_off + n as usize) + 7) >> 3;
        for i in 0..max_bytes {
            v |= (self.data[byte_idx + i] as u64) << (i * 8);
        }
        self.bitpos += n as usize;
        Ok(((v >> bit_off) & ((1u64 << n) - 1)) as u32)
    }
    #[inline]
    fn align_byte(&mut self) {
        let r = self.bitpos & 7;
        if r != 0 {
            self.bitpos += 8 - r;
        }
    }
    #[inline]
    fn read_u16_aligned(&mut self) -> Result<u16, &'static str> {
        let idx = self.bitpos >> 3;
        if idx + 2 > self.data.len() {
            return Err("EOF reading u16");
        }
        self.bitpos += 16;
        Ok(u16::from_le_bytes([self.data[idx], self.data[idx + 1]]))
    }
}

struct HuffTable {
    table: Vec<u32>,
    max_bits: u32,
}

impl HuffTable {
    fn build(lengths: &[u8]) -> Result<Self, &'static str> {
        let mut counts = [0u32; 16];
        let mut max_bits = 0u32;
        for &l in lengths {
            if l > 15 {
                return Err("code length > 15");
            }
            if l > 0 {
                counts[l as usize] += 1;
                if (l as u32) > max_bits {
                    max_bits = l as u32;
                }
            }
        }
        if max_bits == 0 {
            return Ok(Self {
                table: vec![0],
                max_bits: 1,
            });
        }
        let mut next_code = [0u32; 16];
        let mut code = 0u32;
        for bits in 1..=15 {
            code = (code + counts[bits - 1]) << 1;
            next_code[bits] = code;
        }
        let size = 1usize << max_bits;
        let mut table = vec![0u32; size];
        for (sym, &l) in lengths.iter().enumerate() {
            if l == 0 {
                continue;
            }
            let len = l as usize;
            let c = next_code[len];
            next_code[len] += 1;
            let mut rev = 0usize;
            for i in 0..len {
                if (c >> (len - 1 - i)) & 1 != 0 {
                    rev |= 1 << i;
                }
            }
            let entry = ((sym as u32) << 8) | (len as u32);
            let step = 1usize << len;
            let mut idx = rev;
            while idx < size {
                table[idx] = entry;
                idx += step;
            }
        }
        Ok(Self { table, max_bits })
    }

    #[inline]
    fn decode(&self, br: &mut BitReader<'_>) -> Result<u32, &'static str> {
        let byte_idx = br.bitpos >> 3;
        let bit_off = br.bitpos & 7;
        let mut v: u64 = 0;
        let avail = br.data.len().saturating_sub(byte_idx).min(4);
        for i in 0..avail {
            v |= (br.data[byte_idx + i] as u64) << (i * 8);
        }
        let idx = ((v >> bit_off) & ((1u64 << self.max_bits) - 1)) as usize;
        let entry = self.table[idx];
        let len = (entry & 0xFF) as usize;
        if len == 0 || br.bitpos + len > br.data.len() * 8 {
            return Err("invalid huffman code");
        }
        br.bitpos += len;
        Ok(entry >> 8)
    }
}

#[derive(Clone, Debug)]
pub enum Op {
    BlockStart {
        btype: u8,
        lit_present: [u64; 4],
    },
    Lit(u8),
    Match {
        len: u16,
        dist: u16,
    },
    Stored(Vec<u8>),
    BlockEnd,
}

pub struct ParsedMember {
    pub body_start_byte: usize,
    pub body_end_byte: usize,
    pub raw: Vec<u8>,
    pub crc32: u32,
    pub ops: Vec<Op>,
    /// (start_bitpos, op_start_idx, op_end_idx_excl, btype)
    pub block_starts: Vec<(usize, usize, usize, u8)>,
}

fn parse_gzip_header(data: &[u8], start: usize) -> Result<usize, &'static str> {
    if start + 10 > data.len() || data[start] != 0x1f || data[start + 1] != 0x8b || data[start + 2] != 8 {
        return Err("invalid gzip header");
    }
    let flg = data[start + 3];
    let mut pos = start + 10;
    if flg & 4 != 0 {
        if pos + 2 > data.len() {
            return Err("EOF FEXTRA");
        }
        let xlen = u16::from_le_bytes([data[pos], data[pos + 1]]) as usize;
        pos += 2 + xlen;
    }
    if flg & 8 != 0 {
        while pos < data.len() && data[pos] != 0 {
            pos += 1;
        }
        pos += 1;
    }
    if flg & 16 != 0 {
        while pos < data.len() && data[pos] != 0 {
            pos += 1;
        }
        pos += 1;
    }
    if flg & 2 != 0 {
        pos += 2;
    }
    if pos > data.len() {
        return Err("EOF in gzip header");
    }
    Ok(pos)
}

pub fn parse_gzip_all_members(data: &[u8]) -> Result<Vec<ParsedMember>, &'static str> {
    let mut members = Vec::new();
    let mut pos = 0usize;
    while pos < data.len() {
        let body_start = parse_gzip_header(data, pos)?;
        let mut br = BitReader::new(data, body_start * 8);
        let mut raw = Vec::new();
        let mut ops = Vec::new();
        let mut block_starts = Vec::new();

        loop {
            let blk_bp = br.bitpos;
            let op_start = ops.len();
            let bfinal = br.read_bits(1)?;
            let btype = br.read_bits(2)? as u8;
            match btype {
                0 => {
                    br.align_byte();
                    let len = br.read_u16_aligned()? as usize;
                    let nlen = br.read_u16_aligned()?;
                    if (len as u16) != !nlen {
                        return Err("stored block LEN != !NLEN");
                    }
                    let byte_idx = br.bitpos >> 3;
                    if byte_idx + len > data.len() {
                        return Err("EOF stored block");
                    }
                    let slice = data[byte_idx..byte_idx + len].to_vec();
                    br.bitpos += len * 8;
                    let mut lit_present = [0u64; 4];
                    for &b in &slice {
                        bitset_set(&mut lit_present, b);
                    }
                    raw.extend_from_slice(&slice);
                    ops.push(Op::BlockStart { btype: 0, lit_present });
                    if !slice.is_empty() {
                        ops.push(Op::Stored(slice));
                    }
                    ops.push(Op::BlockEnd);
                }
                1 | 2 => {
                    let (ll_tbl, dist_tbl, lit_present) = if btype == 1 {
                        let mut ll = [0u8; 288];
                        for i in 0..144 {
                            ll[i] = 8;
                        }
                        for i in 144..256 {
                            ll[i] = 9;
                        }
                        for i in 256..280 {
                            ll[i] = 7;
                        }
                        for i in 280..288 {
                            ll[i] = 8;
                        }
                        let dl = [5u8; 32];
                        (HuffTable::build(&ll)?, HuffTable::build(&dl)?, [u64::MAX; 4])
                    } else {
                        let hlit = br.read_bits(5)? as usize + 257;
                        let hdist = br.read_bits(5)? as usize + 1;
                        let hclen = br.read_bits(4)? as usize + 4;
                        let mut cl_lens = [0u8; 19];
                        for i in 0..hclen {
                            cl_lens[CL_ORDER[i]] = br.read_bits(3)? as u8;
                        }
                        let cl_tbl = HuffTable::build(&cl_lens)?;
                        let total = hlit + hdist;
                        let mut lens = vec![0u8; total];
                        let mut idx = 0usize;
                        while idx < total {
                            let sym = cl_tbl.decode(&mut br)?;
                            if sym < 16 {
                                lens[idx] = sym as u8;
                                idx += 1;
                            } else if sym == 16 {
                                if idx == 0 {
                                    return Err("repeat 16 at idx 0");
                                }
                                let rep = br.read_bits(2)? as usize + 3;
                                let prev = lens[idx - 1];
                                for _ in 0..rep {
                                    if idx >= total {
                                        return Err("cl overflow 16");
                                    }
                                    lens[idx] = prev;
                                    idx += 1;
                                }
                            } else if sym == 17 {
                                let rep = br.read_bits(3)? as usize + 3;
                                for _ in 0..rep {
                                    if idx >= total {
                                        return Err("cl overflow 17");
                                    }
                                    lens[idx] = 0;
                                    idx += 1;
                                }
                            } else if sym == 18 {
                                let rep = br.read_bits(7)? as usize + 11;
                                for _ in 0..rep {
                                    if idx >= total {
                                        return Err("cl overflow 18");
                                    }
                                    lens[idx] = 0;
                                    idx += 1;
                                }
                            } else {
                                return Err("invalid cl sym");
                            }
                        }
                        let mut lit_present = [0u64; 4];
                        for b in 0..256.min(hlit) {
                            if lens[b] > 0 {
                                bitset_set(&mut lit_present, b as u8);
                            }
                        }
                        (
                            HuffTable::build(&lens[..hlit])?,
                            HuffTable::build(&lens[hlit..total])?,
                            lit_present,
                        )
                    };

                    ops.push(Op::BlockStart { btype, lit_present });
                    loop {
                        let sym = ll_tbl.decode(&mut br)?;
                        if sym < 256 {
                            let b = sym as u8;
                            raw.push(b);
                            ops.push(Op::Lit(b));
                        } else if sym == 256 {
                            break;
                        } else if sym <= 285 {
                            let li = (sym - 257) as usize;
                            let len = LEN_BASE[li] + br.read_bits(LEN_EXTRA[li] as u32)? as u16;
                            let dsym = dist_tbl.decode(&mut br)? as usize;
                            if dsym >= 30 {
                                return Err("invalid dist sym");
                            }
                            let dist = DIST_BASE[dsym] + br.read_bits(DIST_EXTRA[dsym] as u32)? as u16;
                            let o = raw.len();
                            if dist as usize == 0 || dist as usize > o {
                                return Err("invalid back-reference distance");
                            }
                            let s0 = o - dist as usize;
                            for i in 0..len as usize {
                                let b = raw[s0 + i];
                                raw.push(b);
                            }
                            ops.push(Op::Match { len, dist });
                        } else {
                            return Err("invalid litlen sym");
                        }
                    }
                    ops.push(Op::BlockEnd);
                }
                _ => return Err("invalid btype 3"),
            }
            block_starts.push((blk_bp, op_start, ops.len(), btype));
            if bfinal != 0 {
                break;
            }
        }

        br.align_byte();
        let body_end = br.bitpos >> 3;
        if body_end + 8 > data.len() {
            return Err("EOF gzip trailer");
        }
        let expected_crc = u32::from_le_bytes([
            data[body_end],
            data[body_end + 1],
            data[body_end + 2],
            data[body_end + 3],
        ]);
        let expected_isize = u32::from_le_bytes([
            data[body_end + 4],
            data[body_end + 5],
            data[body_end + 6],
            data[body_end + 7],
        ]);
        let actual_crc = crc32fast::hash(&raw);
        if actual_crc != expected_crc {
            return Err("CRC32 mismatch");
        }
        if (raw.len() as u32) != expected_isize {
            return Err("ISIZE mismatch");
        }
        members.push(ParsedMember {
            body_start_byte: body_start,
            body_end_byte: body_end,
            raw,
            crc32: actual_crc,
            ops,
            block_starts,
        });
        pos = body_end + 8;
    }
    Ok(members)
}

/// Partition member blocks into chunks of target compressed size `chunk_kib` KiB
/// (identical to CALIBRATION_BLOCK_CENSUS / inv1..inv5 chunk planner).
/// Returns vec of (start_block_idx, end_block_idx_excl, comp_bytes, raw_bytes).
pub fn plan_chunks(member: &ParsedMember, chunk_kib: usize) -> Vec<(usize, usize, usize, usize)> {
    let mut cstarts = vec![0usize];
    let mut tgt = member.body_start_byte * 8 + chunk_kib * 1024 * 8;
    for (bi, &(bp, _, _, _)) in member.block_starts.iter().enumerate().skip(1) {
        if bp >= tgt {
            cstarts.push(bi);
            tgt = bp + chunk_kib * 1024 * 8;
        }
    }
    cstarts.push(member.block_starts.len());

    let mut out = Vec::with_capacity(cstarts.len() - 1);
    for c in 0..cstarts.len() - 1 {
        let b0 = cstarts[c];
        let b1 = cstarts[c + 1];
        let bp0 = member.block_starts[b0].0;
        let bp1 = if b1 < member.block_starts.len() {
            member.block_starts[b1].0
        } else {
            member.body_end_byte * 8
        };
        let comp_bytes = (bp1.saturating_sub(bp0) + 7) / 8;
        let op0 = member.block_starts[b0].1;
        let op1 = member.block_starts[b1 - 1].2;
        let mut raw_len = 0usize;
        for op in &member.ops[op0..op1] {
            match op {
                Op::Lit(_) => raw_len += 1,
                Op::Match { len, .. } => raw_len += *len as usize,
                Op::Stored(s) => raw_len += s.len(),
                _ => {}
            }
        }
        out.push((b0, b1, comp_bytes, raw_len));
    }
    out
}

#[derive(Default, Clone, Debug)]
pub struct ChunkOpStats {
    pub raw_bytes: usize,
    pub comp_bytes: usize,
    pub lits: usize,
    pub matches: usize,
    pub match_bytes: usize,
    pub stored_bytes: usize,
    pub dyn_blks: usize,
    pub fix_blks: usize,
    pub stored_blks: usize,
    pub cmds: usize,
}

pub fn chunk_op_stats(member: &ParsedMember, b0: usize, b1: usize, comp_bytes: usize) -> ChunkOpStats {
    let op0 = member.block_starts[b0].1;
    let op1 = member.block_starts[b1 - 1].2;
    let mut st = ChunkOpStats {
        comp_bytes,
        ..Default::default()
    };
    let mut pending_lit = 0u32;
    for op in &member.ops[op0..op1] {
        match op {
            Op::BlockStart { btype, .. } => match btype {
                0 => st.stored_blks += 1,
                1 => st.fix_blks += 1,
                2 => st.dyn_blks += 1,
                _ => {}
            },
            Op::Lit(_) => {
                st.lits += 1;
                st.raw_bytes += 1;
                pending_lit += 1;
            }
            Op::Stored(s) => {
                st.stored_bytes += s.len();
                st.raw_bytes += s.len();
                pending_lit += s.len() as u32;
                while pending_lit > MAX_LIT_RUN {
                    let take = pending_lit.min(MAX_LIT_ONLY);
                    st.cmds += 1;
                    pending_lit -= take;
                }
            }
            Op::Match { len, .. } => {
                while pending_lit > MAX_LIT_RUN {
                    let take = pending_lit.min(MAX_LIT_ONLY);
                    st.cmds += 1;
                    pending_lit -= take;
                }
                st.cmds += 1;
                pending_lit = 0;
                st.matches += 1;
                st.match_bytes += *len as usize;
                st.raw_bytes += *len as usize;
            }
            Op::BlockEnd => {}
        }
    }
    while pending_lit > 0 {
        let take = pending_lit.min(MAX_LIT_ONLY);
        st.cmds += 1;
        pending_lit -= take;
    }
    st
}

#[derive(Clone, Debug)]
pub struct DomDecayChunk {
    pub chunk_idx: usize,
    pub raw_len: usize,
    pub milestones: BTreeMap<usize, (usize, usize, f64)>, // offset_kib -> (active_dom, u_free_win, marker_pct)
    pub end_active_dom: usize,
    pub end_u_free: usize,
    pub end_marker_pct: f64,
    pub first_le_128_off: Option<usize>,
    pub first_le_42_off: Option<usize>,
    pub first_le_16_off: Option<usize>,
    pub first_le_free_m16_off: Option<usize>,
    pub first_k0_off: Option<usize>,
}

/// Exact DOM_DECAY & free-byte census on speculative chunks (checks every 32 KiB after 32 KiB).
pub fn dom_decay_census(member: &ParsedMember, chunk_kib: usize) -> Vec<DomDecayChunk> {
    let chunks = plan_chunks(member, chunk_kib);
    let mut results = Vec::new();
    let sample_kibs: &[usize] = &[32, 64, 96, 128, 192, 256, 384, 512, 1024, 2048];

    for (ci, &(b0, b1, _, raw_len)) in chunks.iter().enumerate().skip(1) {
        let op0 = member.block_starts[b0].1;
        let op1 = member.block_starts[b1 - 1].2;
        let mut ring: Vec<u16> = (0..WINDOW as u16).map(|i| SYM_BASE | i).collect();
        let mut total_emitted = 0usize;
        let mut next_check = WINDOW;
        let mut milestones = BTreeMap::new();
        let mut first_le_128 = None;
        let mut first_le_42 = None;
        let mut first_le_16 = None;
        let mut first_le_free_m16 = None;
        let mut first_k0 = None;

        let measure_win = |r: &[u16]| -> (usize, usize, f64) {
            let w = &r[r.len() - WINDOW..];
            let mut seen_m = vec![false; WINDOW];
            let mut uniq_m = 0usize;
            let mut m_cnt = 0usize;
            let mut c_used = [0u64; 4];
            for &v in w {
                if v & SYM_BASE != 0 {
                    m_cnt += 1;
                    let idx = (v & 0x7FFF) as usize;
                    if !seen_m[idx] {
                        seen_m[idx] = true;
                        uniq_m += 1;
                    }
                } else {
                    bitset_set(&mut c_used, v as u8);
                }
            }
            let u_free = 256 - bitset_count(&c_used);
            (uniq_m, u_free, 100.0 * m_cnt as f64 / WINDOW as f64)
        };

        for op in &member.ops[op0..op1] {
            match op {
                Op::Lit(b) => {
                    if ring.len() >= WINDOW + 65_536 {
                        let o = ring.len();
                        ring.copy_within(o - WINDOW..o, 0);
                        ring.truncate(WINDOW);
                    }
                    ring.push(*b as u16);
                    total_emitted += 1;
                }
                Op::Stored(s) => {
                    if ring.len() + s.len() > WINDOW + 65_536 {
                        let o = ring.len();
                        ring.copy_within(o - WINDOW..o, 0);
                        ring.truncate(WINDOW);
                    }
                    for &b in s {
                        ring.push(b as u16);
                    }
                    total_emitted += s.len();
                }
                Op::Match { len, dist } => {
                    if ring.len() + *len as usize > WINDOW + 65_536 {
                        let o = ring.len();
                        ring.copy_within(o - WINDOW..o, 0);
                        ring.truncate(WINDOW);
                    }
                    let o = ring.len();
                    let s0 = o - *dist as usize;
                    for i in 0..*len as usize {
                        let v = ring[s0 + i];
                        ring.push(v);
                    }
                    total_emitted += *len as usize;
                }
                _ => {}
            }
            while total_emitted >= next_check {
                let (k, f, mp) = measure_win(&ring);
                let kib = next_check / 1024;
                if sample_kibs.contains(&kib) {
                    milestones.insert(kib, (k, f, mp));
                }
                if first_le_128.is_none() && k <= 128 {
                    first_le_128 = Some(next_check);
                }
                if first_le_42.is_none() && k <= 42 {
                    first_le_42 = Some(next_check);
                }
                if first_le_16.is_none() && k <= 16 {
                    first_le_16 = Some(next_check);
                }
                if first_le_free_m16.is_none() && k <= 128 && f >= k + 16 {
                    first_le_free_m16 = Some(next_check);
                }
                if first_k0.is_none() && k == 0 {
                    first_k0 = Some(next_check);
                }
                next_check += WINDOW;
            }
        }
        let (ek, ef, emp) = measure_win(&ring);
        results.push(DomDecayChunk {
            chunk_idx: ci,
            raw_len,
            milestones,
            end_active_dom: ek,
            end_u_free: ef,
            end_marker_pct: emp,
            first_le_128_off: first_le_128,
            first_le_42_off: first_le_42,
            first_le_16_off: first_le_16,
            first_le_free_m16_off: first_le_free_m16,
            first_k0_off: first_k0,
        });
    }
    results
}

/// Encode a chunk's ops into exact split-lane (lits, cmds) TokenStream AND verify exact replay.
pub fn encode_chunk_tokens(member: &ParsedMember, b0: usize, b1: usize) -> (Vec<u8>, Vec<u32>, usize) {
    let op0 = member.block_starts[b0].1;
    let op1 = member.block_starts[b1 - 1].2;
    let mut lits = Vec::new();
    let mut cmds = Vec::new();
    let mut pending = 0u32;
    let mut out_len = 0usize;

    for op in &member.ops[op0..op1] {
        match op {
            Op::Lit(b) => {
                lits.push(*b);
                pending += 1;
                out_len += 1;
            }
            Op::Stored(s) => {
                lits.extend_from_slice(s);
                pending += s.len() as u32;
                out_len += s.len();
                while pending > MAX_LIT_RUN {
                    let take = pending.min(MAX_LIT_ONLY);
                    cmds.push(LIT_ONLY_TAG | take);
                    pending -= take;
                }
            }
            Op::Match { len, dist } => {
                while pending > MAX_LIT_RUN {
                    let take = pending.min(MAX_LIT_ONLY);
                    cmds.push(LIT_ONLY_TAG | take);
                    pending -= take;
                }
                let cmd = (pending << 23) | (((*len as u32) - 3) << 15) | ((*dist as u32) - 1);
                cmds.push(cmd);
                pending = 0;
                out_len += *len as usize;
            }
            _ => {}
        }
    }
    while pending > 0 {
        let take = pending.min(MAX_LIT_ONLY);
        cmds.push(LIT_ONLY_TAG | take);
        pending -= take;
    }
    (lits, cmds, out_len)
}

pub fn replay_tokens_exact(
    lits: &[u8],
    cmds: &[u32],
    prev_win: &[u8; WINDOW],
    hist_len: usize,
    out: &mut Vec<u8>,
) -> Result<(), &'static str> {
    let start_o = out.len();
    let mut lp = 0usize;
    for &cmd in cmds {
        if cmd >= LIT_ONLY_TAG {
            let n = (cmd & MAX_LIT_ONLY) as usize;
            out.extend_from_slice(&lits[lp..lp + n]);
            lp += n;
        } else {
            let lr = (cmd >> 23) as usize;
            let len = (((cmd >> 15) & 0xFF) + 3) as usize;
            let dist = ((cmd & 0x7FFF) + 1) as usize;
            if lr > 0 {
                out.extend_from_slice(&lits[lp..lp + lr]);
                lp += lr;
            }
            let cur_local = out.len() - start_o;
            if dist > cur_local + hist_len {
                return Err("distance too far back");
            }
            for _ in 0..len {
                let loc = out.len() - start_o;
                let b = if dist <= loc {
                    out[out.len() - dist]
                } else {
                    let back = dist - loc;
                    prev_win[WINDOW - back]
                };
                out.push(b);
            }
        }
    }
    Ok(())
}
