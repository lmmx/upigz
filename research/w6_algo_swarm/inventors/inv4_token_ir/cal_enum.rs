#![forbid(unsafe_code)]
//! Exact calibration-only operation enumerator and byte-exact verifier for
//! Wave 6 Inventor 4 (`inv4_token_ir`) mechanisms:
//!   - Mechanism 1: DAC (Domain-Collapsed In-Band Direct u8 IR with Huffman-Trap
//!     Collision Guards & Dynamic Palette Re-Compaction)
//!   - Mechanism 2: CCIR (Concrete-Coalesced Short-Match Token IR)
//!   - Diagnostic / Killed-Mechanism Counters: PPL-IR (Pre-Positioned Literals
//!     64B cache-line pollution), Match-Class / Copy-Chain / Same-Dist / Last-Chunk.
//!
//! Strictly operates ONLY on the 5 calibration corpora listed in `corpus_split.json`.

use std::env;
use std::fs;
use std::path::Path;

const WINDOW: usize = 32_768;
const SYM_BASE: u16 = 0x8000;
const MAX_LIT_RUN: u32 = 510;
const MAX_LIT_ONLY: u32 = 0x007F_FFFF;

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

fn crc32_ieee(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for i in 0..256 {
        let mut c = i as u32;
        for _ in 0..8 {
            if c & 1 != 0 {
                c = 0xEDB8_8320 ^ (c >> 1);
            } else {
                c >>= 1;
            }
        }
        table[i] = c;
    }
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc = table[((crc ^ b as u32) & 0xFF) as usize] ^ (crc >> 8);
    }
    !crc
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
    fn bits_left(&self) -> usize {
        (self.data.len() * 8).saturating_sub(self.bitpos)
    }
    #[inline]
    fn read_bits(&mut self, n: u32) -> Result<u32, &'static str> {
        if n == 0 {
            return Ok(0);
        }
        if self.bits_left() < n as usize {
            return Err("eof");
        }
        let mut val = 0u32;
        for i in 0..n {
            let bp = self.bitpos + i as usize;
            let bit = (self.data[bp >> 3] >> (bp & 7)) & 1;
            val |= (bit as u32) << i;
        }
        self.bitpos += n as usize;
        Ok(val)
    }
    #[inline]
    fn align_byte(&mut self) {
        let rem = self.bitpos & 7;
        if rem != 0 {
            self.bitpos += 8 - rem;
        }
    }
    #[inline]
    fn read_u16_aligned(&mut self) -> Result<u16, &'static str> {
        let idx = self.bitpos >> 3;
        if idx + 2 > self.data.len() {
            return Err("eof");
        }
        let v = u16::from_le_bytes([self.data[idx], self.data[idx + 1]]);
        self.bitpos += 16;
        Ok(v)
    }
}

struct HuffTable {
    lut: Vec<u32>,
    max_bits: u32,
}

impl HuffTable {
    fn build(lengths: &[u8]) -> Result<Self, &'static str> {
        let mut bl_count = [0u32; 16];
        let mut max_bits = 0u32;
        for &l in lengths {
            if l > 15 {
                return Err("len > 15");
            }
            if l > 0 {
                bl_count[l as usize] += 1;
                max_bits = max_bits.max(l as u32);
            }
        }
        if max_bits == 0 {
            return Ok(Self {
                lut: vec![0; 2],
                max_bits: 1,
            });
        }
        let mut next_code = [0u32; 16];
        let mut code = 0u32;
        for bits in 1..=15 {
            code = (code + bl_count[bits - 1]) << 1;
            next_code[bits] = code;
        }
        let size = 1usize << max_bits;
        let mut lut = vec![0u32; size];
        for (sym, &len) in lengths.iter().enumerate() {
            if len == 0 {
                continue;
            }
            let l = len as u32;
            let c = next_code[l as usize];
            next_code[l as usize] += 1;
            let rev = c.reverse_bits() >> (32 - l);
            let step = 1usize << l;
            let entry = ((sym as u32) << 5) | l;
            let mut idx = rev as usize;
            while idx < size {
                lut[idx] = entry;
                idx += step;
            }
        }
        Ok(Self { lut, max_bits })
    }

    #[inline]
    fn decode(&self, br: &mut BitReader<'_>) -> Result<u32, &'static str> {
        let avail = br.bits_left().min(self.max_bits as usize);
        if avail == 0 {
            return Err("eof");
        }
        let mut bits = 0u32;
        let bp0 = br.bitpos;
        for i in 0..avail {
            let bp = bp0 + i;
            let bit = (br.data[bp >> 3] >> (bp & 7)) & 1;
            bits |= (bit as u32) << i;
        }
        let entry = self.lut[bits as usize];
        let len = entry & 31;
        if len == 0 || (len as usize) > avail {
            return Err("invalid huff");
        }
        br.bitpos += len as usize;
        Ok(entry >> 5)
    }
}

fn parse_gzip_header(data: &[u8]) -> Result<usize, &'static str> {
    if data.len() < 18 || data[0] != 0x1f || data[1] != 0x8b || data[2] != 8 {
        return Err("bad gzip header");
    }
    let flg = data[3];
    let mut pos = 10usize;
    if flg & 4 != 0 {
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
    Ok(pos)
}

#[derive(Clone)]
enum Op {
    Lit(u8),
    Match { len: u16, dist: u16 },
    Stored(Vec<u8>),
    BlockEnd { btype: u8 },
}

fn decode_all_blocks(data: &[u8], body_start: usize) -> Result<(Vec<Op>, Vec<usize>, Vec<u8>), &'static str> {
    let mut br = BitReader::new(data, body_start * 8);
    let mut ops = Vec::new();
    let mut block_starts_bitpos = Vec::new();
    let mut raw = Vec::new();

    let fixed_lit = {
        let mut l = [0u8; 288];
        for i in 0..=143 { l[i] = 8; }
        for i in 144..=255 { l[i] = 9; }
        for i in 256..=279 { l[i] = 7; }
        for i in 280..=287 { l[i] = 8; }
        HuffTable::build(&l)?
    };
    let fixed_dist = HuffTable::build(&[5u8; 32])?;

    loop {
        block_starts_bitpos.push(br.bitpos);
        let bfinal = br.read_bits(1)?;
        let btype = br.read_bits(2)? as u8;
        match btype {
            0 => {
                br.align_byte();
                let len = br.read_u16_aligned()? as usize;
                let nlen = br.read_u16_aligned()?;
                if (len as u16) != !nlen {
                    return Err("bad stored nlen");
                }
                let idx = br.bitpos >> 3;
                let slice = &data[idx..idx + len];
                br.bitpos += len * 8;
                raw.extend_from_slice(slice);
                ops.push(Op::Stored(slice.to_vec()));
                ops.push(Op::BlockEnd { btype: 0 });
            }
            1 | 2 => {
                let (lt_owned, dt_owned);
                let (lt, dt) = if btype == 1 {
                    (&fixed_lit, &fixed_dist)
                } else {
                    let hlit = br.read_bits(5)? as usize + 257;
                    let hdist = br.read_bits(5)? as usize + 1;
                    let hclen = br.read_bits(4)? as usize + 4;
                    let mut cl = [0u8; 19];
                    for i in 0..hclen {
                        cl[CL_ORDER[i]] = br.read_bits(3)? as u8;
                    }
                    let clt = HuffTable::build(&cl)?;
                    let mut lens = Vec::with_capacity(hlit + hdist);
                    while lens.len() < hlit + hdist {
                        let s = clt.decode(&mut br)?;
                        match s {
                            0..=15 => lens.push(s as u8),
                            16 => {
                                let prev = *lens.last().ok_or("rle16")?;
                                let rep = br.read_bits(2)? as usize + 3;
                                for _ in 0..rep { lens.push(prev); }
                            }
                            17 => {
                                let rep = br.read_bits(3)? as usize + 3;
                                for _ in 0..rep { lens.push(0); }
                            }
                            18 => {
                                let rep = br.read_bits(7)? as usize + 11;
                                for _ in 0..rep { lens.push(0); }
                            }
                            _ => return Err("bad cl"),
                        }
                    }
                    lt_owned = HuffTable::build(&lens[..hlit])?;
                    dt_owned = HuffTable::build(&lens[hlit..hlit + hdist])?;
                    (&lt_owned, &dt_owned)
                };

                loop {
                    let sym = lt.decode(&mut br)?;
                    if sym < 256 {
                        let b = sym as u8;
                        raw.push(b);
                        ops.push(Op::Lit(b));
                    } else if sym == 256 {
                        break;
                    } else if sym <= 285 {
                        let li = (sym - 257) as usize;
                        let len = LEN_BASE[li] as usize + br.read_bits(LEN_EXTRA[li] as u32)? as usize;
                        let ds = dt.decode(&mut br)? as usize;
                        let dist = DIST_BASE[ds] as usize + br.read_bits(DIST_EXTRA[ds] as u32)? as usize;
                        let start = raw.len() - dist;
                        for i in 0..len {
                            let b = raw[start + i];
                            raw.push(b);
                        }
                        ops.push(Op::Match { len: len as u16, dist: dist as u16 });
                    } else {
                        return Err("bad litlen");
                    }
                }
                ops.push(Op::BlockEnd { btype });
            }
            _ => return Err("btype 3"),
        }
        if bfinal != 0 {
            break;
        }
    }
    // Verify gzip trailer CRC-32 and ISIZE!
    br.align_byte();
    let t_idx = br.bitpos >> 3;
    let exp_crc = u32::from_le_bytes(data[t_idx..t_idx + 4].try_into().unwrap());
    let exp_isize = u32::from_le_bytes(data[t_idx + 4..t_idx + 8].try_into().unwrap());
    let got_crc = crc32_ieee(&raw);
    assert_eq!(got_crc, exp_crc, "CRC32 mismatch");
    assert_eq!(raw.len() as u32, exp_isize, "ISIZE mismatch");
    Ok((ops, block_starts_bitpos, raw))
}

#[derive(Clone)]
struct DacEpoch {
    seg_start: usize, // relative to tail_buf (starting at WINDOW)
    seg_end: usize,
    palette_src: [u16; 256], // 0xFFFF = concrete, else slot w in 0..32768
    palette_size: usize,
    ascii_highbit: bool, // true iff all markers >= 0x80 and all concrete < 0x80
}

#[derive(Default)]
struct DacStats {
    raw_bytes: u64,
    chunks: u64,
    chunks_collapsed: u64,
    chunks_extinct_6a: u64,
    pre_bytes: u64,
    pre_lits: u64,
    pre_matches: u64,
    pre_match_bytes: u64,
    pre_cmds: u64,
    pre_rewinds: u64,
    dac_p0_bytes: u64,
    dac_p1_8_bytes: u64,
    dac_p9_16_bytes: u64,
    dac_p17_32_bytes: u64,
    dac_p33_64_bytes: u64,
    dac_p65_128_bytes: u64,
    dac_p129_255_bytes: u64,
    dac_ascii_bytes: u64,
    dac_lits: u64,
    dac_matches: u64,
    dac_match_bytes: u64,
    transitions_to_dac: u64,
    transitions_to_6a: u64,
    recompact_scans: u64,
    recompact_upgrades: u64,
    recompact_to_6a: u64,
    collision_traps: u64,
    dead_evictions: u64,
    live_remaps: u64,
    token_fallbacks: u64,
    epochs_total: u64,
    palette_weighted_sum: u64,
    dac_total_bytes: u64,
    max_palette_used: usize,
    collapse_offs: Vec<usize>,
    // Top-k marker frequency inside DAC bytes
    dac_tainted_bytes: u64,
    dac_top8_tainted_bytes: u64,
    dac_top16_tainted_bytes: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DacMode {
    Token,
    InBand,
}

fn simulate_dac_chunk(
    ops: &[Op],
    incoming_win: &[u8; WINDOW],
    hist_len: usize,
    expected_out: &[u8],
    ring_stride: usize,
    recompact_stride: usize,
    max_palette_cap: usize,
    free_margin: usize,
) -> DacStats {
    let mut st = DacStats::default();
    st.chunks = 1;
    st.raw_bytes = expected_out.len() as u64;

    // Reference full symbolic state for pre-collapse token replay verification
    let mut mode = DacMode::Token;
    let mut ring: Vec<u16> = Vec::with_capacity(WINDOW + ring_stride + 512);
    for i in 0..WINDOW {
        ring.push(SYM_BASE | (i as u16));
    }
    let rewind_at = WINDOW + ring_stride;

    // Multi-segment representation so clean fallback -> token -> DAC is exact!
    enum Seg {
        Tokens { lits: Vec<u8>, cmds: Vec<(u32, u16, u16)>, out_len: usize }, // (lit_run, len, dist); len=0 => lit_only
        Dac { buf: Vec<u8>, epochs: Vec<DacEpoch> }, // buf[..WINDOW] is init win, buf[WINDOW..] is output
    }
    let mut segs: Vec<Seg> = Vec::new();

    // Active Token segment state
    let mut tok_lits: Vec<u8> = Vec::new();
    let mut tok_cmds: Vec<(u32, u16, u16)> = Vec::new();
    let mut tok_lit_run: u32 = 0;
    let mut tok_out_len: usize = 0;
    let mut total_emitted: usize = 0;

    // Active DAC segment state
    let mut dac_buf: Vec<u8> = Vec::new();
    let mut dac_epochs: Vec<DacEpoch> = Vec::new();
    let mut cur_epoch_start: usize = WINDOW;
    let mut palette_src: [u16; 256] = [0xFFFF; 256];
    let mut palette_size: usize = 0;
    let mut ascii_highbit: bool = false;
    let mut next_recompact_at: usize = 0;
    let mut ever_collapsed = false;
    let mut ever_extinct = false;

    let flush_lit_run_fn = |cmds: &mut Vec<(u32, u16, u16)>, lr: &mut u32, st: &mut DacStats| {
        while *lr > MAX_LIT_RUN {
            let c = (*lr).min(MAX_LIT_ONLY);
            cmds.push((c, 0, 0));
            st.pre_cmds += 1;
            *lr -= c;
        }
    };
    let finalize_tok_fn = |lits: &mut Vec<u8>, cmds: &mut Vec<(u32, u16, u16)>, lr: &mut u32, out_len: &mut usize, segs: &mut Vec<Seg>, st: &mut DacStats| {
        while *lr > 0 {
            let c = (*lr).min(MAX_LIT_ONLY);
            cmds.push((c, 0, 0));
            st.pre_cmds += 1;
            *lr -= c;
        }
        if *out_len > 0 {
            segs.push(Seg::Tokens {
                lits: std::mem::take(lits),
                cmds: std::mem::take(cmds),
                out_len: *out_len,
            });
            *out_len = 0;
        }
    };

    // Helper: try collapsing ring[o-WINDOW..o] to DAC / 6A
    let try_collapse = |ring: &[u16],
                        total_emitted: usize,
                        tok_lits: &mut Vec<u8>,
                        tok_cmds: &mut Vec<(u32, u16, u16)>,
                        tok_lit_run: &mut u32,
                        tok_out_len: &mut usize,
                        segs: &mut Vec<Seg>,
                        dac_buf: &mut Vec<u8>,
                        dac_epochs: &mut Vec<DacEpoch>,
                        cur_epoch_start: &mut usize,
                        palette_src: &mut [u16; 256],
                        palette_size: &mut usize,
                        ascii_highbit: &mut bool,
                        next_recompact_at: &mut usize,
                        ever_collapsed: &mut bool,
                        ever_extinct: &mut bool,
                        st: &mut DacStats|
     -> bool {
        if total_emitted < WINDOW {
            return false;
        }
        let win = &ring[ring.len() - WINDOW..];
        let mut used_concrete = [false; 256];
        let mut marker_map: Vec<u16> = Vec::new();
        let mut seen_marker = [0u16; WINDOW]; // 0 = unseen, else idx+1
        let mut marker_freq = [0u32; WINDOW];
        for &v in win {
            if v & SYM_BASE == 0 {
                used_concrete[v as usize] = true;
            } else {
                let w = (v & 0x7FFF) as usize;
                marker_freq[w] += 1;
                if seen_marker[w] == 0 {
                    marker_map.push(w as u16);
                    seen_marker[w] = marker_map.len() as u16;
                }
            }
        }
        let n_markers = marker_map.len();
        if n_markers == 0 {
            // Exact 6A extinction!
            finalize_tok_fn(tok_lits, tok_cmds, tok_lit_run, tok_out_len, segs, st);
            dac_buf.clear();
            dac_buf.reserve(WINDOW + 262_144);
            for &v in win {
                dac_buf.push(v as u8);
            }
            dac_epochs.clear();
            *cur_epoch_start = WINDOW;
            *palette_src = [0xFFFF; 256];
            *palette_size = 0;
            *ascii_highbit = true;
            *next_recompact_at = usize::MAX;
            st.transitions_to_6a += 1;
            if !*ever_collapsed {
                *ever_collapsed = true;
                st.collapse_offs.push(total_emitted);
            }
            *ever_extinct = true;
            return true;
        }
        // Check available free concrete bytes
        let mut free_hi: Vec<u8> = Vec::new();
        let mut free_lo: Vec<u8> = Vec::new();
        for b in 128..256 {
            if !used_concrete[b] {
                free_hi.push(b as u8);
            }
        }
        for b in 0..128 {
            if !used_concrete[b] {
                free_lo.push(b as u8);
            }
        }
        let total_free = free_hi.len() + free_lo.len();
        if n_markers > max_palette_cap || n_markers + free_margin > total_free {
            return false;
        }
        // Sort markers by descending frequency so top-8 / top-16 get lowest codes 0x80..0x8F!
        marker_map.sort_by(|&a, &b| marker_freq[b as usize].cmp(&marker_freq[a as usize]));

        let all_ascii = free_hi.len() == 128 && n_markers <= 128;
        let mut free_codes: Vec<u8> = Vec::with_capacity(total_free);
        free_codes.extend_from_slice(&free_hi);
        free_codes.extend_from_slice(&free_lo);

        finalize_tok_fn(tok_lits, tok_cmds, tok_lit_run, tok_out_len, segs, st);
        *palette_src = [0xFFFF; 256];
        let mut slot_to_code = [0u8; WINDOW];
        for (idx, &w) in marker_map.iter().enumerate() {
            let code = free_codes[idx];
            palette_src[code as usize] = w;
            slot_to_code[w as usize] = code;
        }
        dac_buf.clear();
        dac_buf.reserve(WINDOW + 262_144);
        for &v in win {
            if v & SYM_BASE == 0 {
                dac_buf.push(v as u8);
            } else {
                dac_buf.push(slot_to_code[(v & 0x7FFF) as usize]);
            }
        }
        dac_epochs.clear();
        *cur_epoch_start = WINDOW;
        *palette_size = n_markers;
        *ascii_highbit = all_ascii;
        *next_recompact_at = WINDOW + recompact_stride;
        st.transitions_to_dac += 1;
        st.max_palette_used = st.max_palette_used.max(n_markers);
        if !*ever_collapsed {
            *ever_collapsed = true;
            st.collapse_offs.push(total_emitted);
        }
        true
    };

    // Helper: handle a colliding concrete byte `b` during DAC mode
    let handle_collision = |b: u8,
                            mode: &mut DacMode,
                            ring: &mut Vec<u16>,
                            dac_buf: &mut Vec<u8>,
                            dac_epochs: &mut Vec<DacEpoch>,
                            cur_epoch_start: &mut usize,
                            palette_src: &mut [u16; 256],
                            palette_size: &mut usize,
                            ascii_highbit: &mut bool,
                            segs: &mut Vec<Seg>,
                            st: &mut DacStats| {
        st.collision_traps += 1;
        let o = dac_buf.len();
        let win = &dac_buf[o - WINDOW..o];
        let mut present = [false; 256];
        for &x in win {
            present[x as usize] = true;
        }
        if !present[b as usize] {
            // Marker `b` is dead in the last 32 KiB!
            if o > *cur_epoch_start {
                dac_epochs.push(DacEpoch {
                    seg_start: *cur_epoch_start,
                    seg_end: o,
                    palette_src: *palette_src,
                    palette_size: *palette_size,
                    ascii_highbit: *ascii_highbit,
                });
                st.epochs_total += 1;
            }
            *cur_epoch_start = o;
            palette_src[b as usize] = 0xFFFF;
            *palette_size -= 1;
            if b >= 128 {
                *ascii_highbit = false;
            }
            st.dead_evictions += 1;
            return;
        }
        // Marker `b` is live; try to remap `b -> c_free` if non-overlapping with previous epoch!
        let mut c_free: Option<u8> = None;
        for cand in (128..256).chain(0..128) {
            if palette_src[cand] == 0xFFFF && !present[cand] && cand as u8 != b {
                c_free = Some(cand as u8);
                break;
            }
        }
        if let Some(cf) = c_free {
            if o - WINDOW >= *cur_epoch_start {
                if o - WINDOW > *cur_epoch_start {
                    dac_epochs.push(DacEpoch {
                        seg_start: *cur_epoch_start,
                        seg_end: o - WINDOW,
                        palette_src: *palette_src,
                        palette_size: *palette_size,
                        ascii_highbit: *ascii_highbit,
                    });
                    st.epochs_total += 1;
                }
                for x in &mut dac_buf[o - WINDOW..o] {
                    if *x == b {
                        *x = cf;
                    }
                }
                let w = palette_src[b as usize];
                palette_src[b as usize] = 0xFFFF;
                palette_src[cf as usize] = w;
                if b >= 128 || cf < 128 {
                    *ascii_highbit = false;
                }
                *cur_epoch_start = o - WINDOW;
                st.live_remaps += 1;
                return;
            }
        }
        // Clean fallback to Token mode!
        st.token_fallbacks += 1;
        if o > *cur_epoch_start {
            dac_epochs.push(DacEpoch {
                seg_start: *cur_epoch_start,
                seg_end: o,
                palette_src: *palette_src,
                palette_size: *palette_size,
                ascii_highbit: *ascii_highbit,
            });
            st.epochs_total += 1;
        }
        // Re-inflate last 32 KiB of dac_buf into ring[u16]
        ring.clear();
        for &x in &dac_buf[o - WINDOW..o] {
            let ps = palette_src[x as usize];
            if ps == 0xFFFF {
                ring.push(x as u16);
            } else {
                ring.push(SYM_BASE | ps);
            }
        }
        segs.push(Seg::Dac {
            buf: std::mem::take(dac_buf),
            epochs: std::mem::take(dac_epochs),
        });
        *mode = DacMode::Token;
    };

    // Helper: periodic re-compaction in DAC mode
    let try_recompact = |dac_buf: &mut Vec<u8>,
                         dac_epochs: &mut Vec<DacEpoch>,
                         cur_epoch_start: &mut usize,
                         palette_src: &mut [u16; 256],
                         palette_size: &mut usize,
                         ascii_highbit: &mut bool,
                         next_recompact_at: &mut usize,
                         ever_extinct: &mut bool,
                         st: &mut DacStats| {
        if *palette_size == 0 {
            return;
        }
        st.recompact_scans += 1;
        let o = dac_buf.len();
        let win = &dac_buf[o - WINDOW..o];
        let mut counts = [0u32; 256];
        for &x in win {
            counts[x as usize] += 1;
        }
        let mut live_markers: Vec<(u32, u8, u16)> = Vec::new();
        for c in 0..256 {
            if palette_src[c] != 0xFFFF && counts[c] > 0 {
                live_markers.push((counts[c], c as u8, palette_src[c]));
            }
        }
        let new_k = live_markers.len();
        if new_k == 0 {
            if o > *cur_epoch_start {
                dac_epochs.push(DacEpoch {
                    seg_start: *cur_epoch_start,
                    seg_end: o,
                    palette_src: *palette_src,
                    palette_size: *palette_size,
                    ascii_highbit: *ascii_highbit,
                });
                st.epochs_total += 1;
            }
            *cur_epoch_start = o;
            *palette_src = [0xFFFF; 256];
            *palette_size = 0;
            *ascii_highbit = true;
            *next_recompact_at = usize::MAX;
            *ever_extinct = true;
            st.recompact_to_6a += 1;
            return;
        }
        let tier = |k: usize| -> usize {
            if k == 0 { 0 }
            else if k <= 8 { 1 }
            else if k <= 16 { 2 }
            else if k <= 32 { 3 }
            else if k <= 64 { 4 }
            else { 5 }
        };
        if tier(new_k) < tier(*palette_size) && o - WINDOW >= *cur_epoch_start {
            // Re-pack live markers into contiguous codes (preferring 0x80..)
            live_markers.sort_by(|a, b| b.0.cmp(&a.0));
            let mut concrete_used = [false; 256];
            for c in 0..256 {
                if palette_src[c] == 0xFFFF && counts[c] > 0 {
                    concrete_used[c] = true;
                }
            }
            let mut free_hi = Vec::new();
            let mut free_lo = Vec::new();
            for b in 128..256 {
                if !concrete_used[b] {
                    free_hi.push(b as u8);
                }
            }
            for b in 0..128 {
                if !concrete_used[b] {
                    free_lo.push(b as u8);
                }
            }
            let all_ascii = free_hi.len() == 128 && new_k <= 128;
            let mut free_codes = Vec::new();
            free_codes.extend_from_slice(&free_hi);
            free_codes.extend_from_slice(&free_lo);

            if o - WINDOW > *cur_epoch_start {
                dac_epochs.push(DacEpoch {
                    seg_start: *cur_epoch_start,
                    seg_end: o - WINDOW,
                    palette_src: *palette_src,
                    palette_size: *palette_size,
                    ascii_highbit: *ascii_highbit,
                });
                st.epochs_total += 1;
            }
            let mut remap = [0u8; 256];
            for i in 0..256 {
                remap[i] = i as u8;
            }
            let mut new_pal = [0xFFFFu16; 256];
            for (idx, &(_, old_c, w)) in live_markers.iter().enumerate() {
                let nc = free_codes[idx];
                remap[old_c as usize] = nc;
                new_pal[nc as usize] = w;
            }
            for x in &mut dac_buf[o - WINDOW..o] {
                *x = remap[*x as usize];
            }
            *palette_src = new_pal;
            *palette_size = new_k;
            *ascii_highbit = all_ascii;
            *cur_epoch_start = o - WINDOW;
            st.recompact_upgrades += 1;
        }
        *next_recompact_at = o + recompact_stride;
    };

    for op in ops {
        match op {
            Op::Lit(b) => {
                if mode == DacMode::Token && ring.len() >= rewind_at {
                    if try_collapse(
                        &ring, total_emitted, &mut tok_lits, &mut tok_cmds, &mut tok_lit_run,
                        &mut tok_out_len, &mut segs, &mut dac_buf, &mut dac_epochs,
                        &mut cur_epoch_start, &mut palette_src, &mut palette_size,
                        &mut ascii_highbit, &mut next_recompact_at, &mut ever_collapsed,
                        &mut ever_extinct, &mut st,
                    ) {
                        mode = DacMode::InBand;
                    } else {
                        let start = ring.len() - WINDOW;
                        ring.copy_within(start.., 0);
                        ring.truncate(WINDOW);
                        st.pre_rewinds += 1;
                    }
                }
                if mode == DacMode::InBand && palette_src[*b as usize] != 0xFFFF {
                    handle_collision(
                        *b, &mut mode, &mut ring, &mut dac_buf, &mut dac_epochs,
                        &mut cur_epoch_start, &mut palette_src, &mut palette_size,
                        &mut ascii_highbit, &mut segs, &mut st,
                    );
                }
                match mode {
                    DacMode::Token => {
                        ring.push(*b as u16);
                        tok_lits.push(*b);
                        tok_lit_run += 1;
                        tok_out_len += 1;
                        st.pre_lits += 1;
                        st.pre_bytes += 1;
                    }
                    DacMode::InBand => {
                        dac_buf.push(*b);
                        st.dac_lits += 1;
                        if dac_buf.len() >= next_recompact_at {
                            try_recompact(
                                &mut dac_buf, &mut dac_epochs, &mut cur_epoch_start,
                                &mut palette_src, &mut palette_size, &mut ascii_highbit,
                                &mut next_recompact_at, &mut ever_extinct, &mut st,
                            );
                        }
                    }
                }
                total_emitted += 1;
            }
            Op::Stored(slice) => {
                if slice.len() >= WINDOW {
                    // Instant O(1) 6A extinction!
                    if mode == DacMode::Token {
                        finalize_tok_fn(&mut tok_lits, &mut tok_cmds, &mut tok_lit_run, &mut tok_out_len, &mut segs, &mut st);
                        dac_buf.clear();
                        dac_buf.resize(WINDOW, 0);
                        dac_epochs.clear();
                        cur_epoch_start = WINDOW;
                        mode = DacMode::InBand;
                        st.transitions_to_6a += 1;
                    } else if palette_size > 0 {
                        let o = dac_buf.len();
                        if o > cur_epoch_start {
                            dac_epochs.push(DacEpoch {
                                seg_start: cur_epoch_start,
                                seg_end: o,
                                palette_src,
                                palette_size,
                                ascii_highbit,
                            });
                            st.epochs_total += 1;
                        }
                        cur_epoch_start = o;
                        st.recompact_to_6a += 1;
                    }
                    palette_src = [0xFFFF; 256];
                    palette_size = 0;
                    ascii_highbit = true;
                    next_recompact_at = usize::MAX;
                    ever_extinct = true;
                    if !ever_collapsed {
                        ever_collapsed = true;
                        st.collapse_offs.push(total_emitted);
                    }
                    dac_buf.extend_from_slice(slice);
                    total_emitted += slice.len();
                } else {
                    for &b in slice {
                        if mode == DacMode::InBand && palette_src[b as usize] != 0xFFFF {
                            handle_collision(
                                b, &mut mode, &mut ring, &mut dac_buf, &mut dac_epochs,
                                &mut cur_epoch_start, &mut palette_src, &mut palette_size,
                                &mut ascii_highbit, &mut segs, &mut st,
                            );
                        }
                        match mode {
                            DacMode::Token => {
                                if ring.len() >= rewind_at {
                                    let start = ring.len() - WINDOW;
                                    ring.copy_within(start.., 0);
                                    ring.truncate(WINDOW);
                                    st.pre_rewinds += 1;
                                }
                                ring.push(b as u16);
                                tok_lits.push(b);
                                tok_lit_run += 1;
                                tok_out_len += 1;
                                st.pre_bytes += 1;
                            }
                            DacMode::InBand => {
                                dac_buf.push(b);
                            }
                        }
                        total_emitted += 1;
                    }
                    if mode == DacMode::Token && tok_lit_run > MAX_LIT_RUN {
                        flush_lit_run_fn(&mut tok_cmds, &mut tok_lit_run, &mut st);
                    }
                }
            }
            Op::Match { len, dist } => {
                let l = *len as usize;
                let d = *dist as usize;
                if mode == DacMode::Token && ring.len() >= rewind_at {
                    if try_collapse(
                        &ring, total_emitted, &mut tok_lits, &mut tok_cmds, &mut tok_lit_run,
                        &mut tok_out_len, &mut segs, &mut dac_buf, &mut dac_epochs,
                        &mut cur_epoch_start, &mut palette_src, &mut palette_size,
                        &mut ascii_highbit, &mut next_recompact_at, &mut ever_collapsed,
                        &mut ever_extinct, &mut st,
                    ) {
                        mode = DacMode::InBand;
                    } else {
                        let start = ring.len() - WINDOW;
                        ring.copy_within(start.., 0);
                        ring.truncate(WINDOW);
                        st.pre_rewinds += 1;
                    }
                }
                match mode {
                    DacMode::Token => {
                        let s0 = ring.len() - d;
                        for i in 0..l {
                            let v = ring[s0 + i];
                            ring.push(v);
                        }
                        if tok_lit_run > MAX_LIT_RUN {
                            flush_lit_run_fn(&mut tok_cmds, &mut tok_lit_run, &mut st);
                        }
                        tok_cmds.push((tok_lit_run, *len, *dist));
                        tok_lit_run = 0;
                        tok_out_len += l;
                        st.pre_cmds += 1;
                        st.pre_matches += 1;
                        st.pre_match_bytes += l as u64;
                        st.pre_bytes += l as u64;
                    }
                    DacMode::InBand => {
                        let s0 = dac_buf.len() - d;
                        for i in 0..l {
                            let b = dac_buf[s0 + i];
                            dac_buf.push(b);
                        }
                        st.dac_matches += 1;
                        st.dac_match_bytes += l as u64;
                        if dac_buf.len() >= next_recompact_at {
                            try_recompact(
                                &mut dac_buf, &mut dac_epochs, &mut cur_epoch_start,
                                &mut palette_src, &mut palette_size, &mut ascii_highbit,
                                &mut next_recompact_at, &mut ever_extinct, &mut st,
                            );
                        }
                    }
                }
                total_emitted += l;
            }
            Op::BlockEnd { .. } => {}
        }
    }

    // Finalize active segment
    match mode {
        DacMode::Token => {
            finalize_tok_fn(&mut tok_lits, &mut tok_cmds, &mut tok_lit_run, &mut tok_out_len, &mut segs, &mut st);
        }
        DacMode::InBand => {
            let o = dac_buf.len();
            if o > cur_epoch_start {
                dac_epochs.push(DacEpoch {
                    seg_start: cur_epoch_start,
                    seg_end: o,
                    palette_src,
                    palette_size,
                    ascii_highbit,
                });
                st.epochs_total += 1;
            }
            segs.push(Seg::Dac {
                buf: dac_buf,
                epochs: dac_epochs,
            });
        }
    }

    if ever_collapsed {
        st.chunks_collapsed = 1;
    }
    if ever_extinct {
        st.chunks_extinct_6a = 1;
    }

    // Pass 2 Verification & Tier Accounting!
    let mut resolved: Vec<u8> = Vec::with_capacity(expected_out.len());
    for seg in &segs {
        match seg {
            Seg::Tokens { lits, cmds, out_len } => {
                let seg_base = resolved.len();
                let mut lp = 0usize;
                for &(lr, len, dist) in cmds {
                    let lr = lr as usize;
                    if lr > 0 {
                        resolved.extend_from_slice(&lits[lp..lp + lr]);
                        lp += lr;
                    }
                    if len > 0 {
                        let d = dist as usize;
                        let l = len as usize;
                        let o = resolved.len();
                        assert!(d > 0 && d <= o + hist_len, "bad dist in DAC token seg");
                        for _ in 0..l {
                            let cur_o = resolved.len();
                            let b = if d <= cur_o {
                                resolved[cur_o - d]
                            } else {
                                incoming_win[WINDOW - (d - cur_o)]
                            };
                            resolved.push(b);
                        }
                    }
                }
                assert_eq!(resolved.len() - seg_base, *out_len, "token seg len mismatch");
            }
            Seg::Dac { buf, epochs } => {
                for ep in epochs {
                    let n = ep.seg_end - ep.seg_start;
                    st.dac_total_bytes += n as u64;
                    st.palette_weighted_sum += (n as u64) * (ep.palette_size as u64);
                    if ep.ascii_highbit {
                        st.dac_ascii_bytes += n as u64;
                    }
                    match ep.palette_size {
                        0 => st.dac_p0_bytes += n as u64,
                        1..=8 => st.dac_p1_8_bytes += n as u64,
                        9..=16 => st.dac_p9_16_bytes += n as u64,
                        17..=32 => st.dac_p17_32_bytes += n as u64,
                        33..=64 => st.dac_p33_64_bytes += n as u64,
                        65..=128 => st.dac_p65_128_bytes += n as u64,
                        _ => st.dac_p129_255_bytes += n as u64,
                    }
                    let mut lut = [0u8; 256];
                    for c in 0..256 {
                        let ps = ep.palette_src[c];
                        if ps == 0xFFFF {
                            lut[c] = c as u8;
                        } else {
                            let w = ps as usize;
                            assert!(w >= WINDOW - hist_len, "short-history invalid marker in DAC");
                            lut[c] = incoming_win[w];
                        }
                    }
                    // Count marker frequencies in this epoch
                    let mut cfreq = [0u64; 256];
                    for &x in &buf[ep.seg_start..ep.seg_end] {
                        if ep.palette_src[x as usize] != 0xFFFF {
                            cfreq[x as usize] += 1;
                            st.dac_tainted_bytes += 1;
                        }
                        resolved.push(lut[x as usize]);
                    }
                    let mut mcounts: Vec<u64> = cfreq.iter().copied().filter(|&v| v > 0).collect();
                    mcounts.sort_by(|a, b| b.cmp(a));
                    st.dac_top8_tainted_bytes += mcounts.iter().take(8).sum::<u64>();
                    st.dac_top16_tainted_bytes += mcounts.iter().take(16).sum::<u64>();
                }
            }
        }
    }

    assert_eq!(resolved.len(), expected_out.len(), "DAC resolved len mismatch");
    assert_eq!(resolved.as_slice(), expected_out, "DAC resolved bytes mismatch!");
    st
}

#[derive(Default)]
struct CcirKStats {
    k: usize,
    cmds_before: u64,
    cmds_after: u64,
    sentinels_after: u64,
    matches_inlined: u64,
    inlined_bytes: u64,
    lits_before: u64,
    lits_after: u64,
    // lit_run histogram of remaining match cmds: [==0, 1..=8, 9..=32, 33..=510]
    lr_bins_before: [u64; 4],
    lr_bins_after: [u64; 4],
    rem_match_bytes: u64,
}

#[derive(Default)]
struct DiagStats {
    raw_bytes: u64,
    lits: u64,
    matches: u64,
    match_bytes: u64,
    // Match len bins: [3, 4, 5, 6, 7..=8, 9..=16, 17..=32, 33..=258]
    len_hist: [u64; 8],
    len_hist_concrete: [u64; 8],
    // Match dispatch characteristics
    m_dist_ge32: u64,
    m_len_le32: u64,
    m_dist_ge32_len_le32: u64,
    m_dist1: u64,
    m_overlap: u64,
    m_lit_run_zero: u64,
    m_same_dist: u64,
    // PPL-IR (Pre-Positioned Literals) 64B cache-line pollution
    total_64b_lines: u64,
    lit_dirty_64b_lines: u64,
    ppl_skip_sentinels: u64,
}

fn simulate_ccir_and_diag(
    ops: &[Op],
    incoming_win: &[u8; WINDOW],
    hist_len: usize,
    expected_out: &[u8],
    ks: &[usize],
) -> (Vec<CcirKStats>, DiagStats) {
    let mut diag = DiagStats::default();
    diag.raw_bytes = expected_out.len() as u64;

    // Maintain exact symbolic window in linear Vec for ground-truth concreteness
    let mut syms: Vec<u16> = Vec::with_capacity(WINDOW + expected_out.len());
    for i in 0..WINDOW {
        syms.push(SYM_BASE | (i as u16));
    }

    // Track CCIR per K
    struct KState {
        k: usize,
        lits: Vec<u8>,
        cmds: Vec<(u32, u16, u16)>,
        lit_run: u32,
        st: CcirKStats,
    }
    let mut kstates: Vec<KState> = ks
        .iter()
        .map(|&k| KState {
            k,
            lits: Vec::new(),
            cmds: Vec::new(),
            lit_run: 0,
            st: CcirKStats { k, ..Default::default() },
        })
        .collect();

    let n_lines = (expected_out.len() + 63) / 64;
    diag.total_64b_lines = n_lines as u64;
    let mut line_has_lit = vec![false; n_lines];

    let mut base_lit_run = 0u32;
    let mut prev_dist = 0u16;

    let lr_bin = |lr: u32| -> usize {
        if lr == 0 { 0 }
        else if lr <= 8 { 1 }
        else if lr <= 32 { 2 }
        else { 3 }
    };
    let lbin = |len: usize| -> usize {
        match len {
            3 => 0,
            4 => 1,
            5 => 2,
            6 => 3,
            7..=8 => 4,
            9..=16 => 5,
            17..=32 => 6,
            _ => 7,
        }
    };

    for op in ops {
        match op {
            Op::Lit(b) => {
                let loc = syms.len() - WINDOW;
                line_has_lit[loc / 64] = true;
                syms.push(*b as u16);
                diag.lits += 1;
                base_lit_run += 1;
                for ks in &mut kstates {
                    ks.lits.push(*b);
                    ks.lit_run += 1;
                    ks.st.lits_before += 1;
                    ks.st.lits_after += 1;
                }
            }
            Op::Stored(slice) => {
                for &b in slice {
                    let loc = syms.len() - WINDOW;
                    line_has_lit[loc / 64] = true;
                    syms.push(b as u16);
                }
                base_lit_run += slice.len() as u32;
                while base_lit_run > MAX_LIT_RUN {
                    let c = base_lit_run.min(MAX_LIT_ONLY);
                    diag.ppl_skip_sentinels += 1;
                    base_lit_run -= c;
                    for ks in &mut kstates {
                        ks.st.cmds_before += 1;
                    }
                }
                for ks in &mut kstates {
                    ks.lits.extend_from_slice(slice);
                    ks.lit_run += slice.len() as u32;
                    ks.st.lits_before += slice.len() as u64;
                    ks.st.lits_after += slice.len() as u64;
                    while ks.lit_run > MAX_LIT_RUN {
                        let c = ks.lit_run.min(MAX_LIT_ONLY);
                        ks.cmds.push((c, 0, 0));
                        ks.st.cmds_after += 1;
                        ks.st.sentinels_after += 1;
                        ks.lit_run -= c;
                    }
                }
            }
            Op::Match { len, dist } => {
                let l = *len as usize;
                let d = *dist as usize;
                let s0 = syms.len() - d;
                let mut or_bits = 0u16;
                for i in 0..l {
                    let v = syms[s0 + i];
                    or_bits |= v;
                    syms.push(v);
                }
                let is_concrete = (or_bits & SYM_BASE) == 0;

                while base_lit_run > MAX_LIT_RUN {
                    let c = base_lit_run.min(MAX_LIT_ONLY);
                    diag.ppl_skip_sentinels += 1;
                    base_lit_run -= c;
                    for ks in &mut kstates {
                        ks.st.cmds_before += 1;
                    }
                }
                if base_lit_run == 0 {
                    diag.m_lit_run_zero += 1;
                }
                if *dist == prev_dist {
                    diag.m_same_dist += 1;
                }
                prev_dist = *dist;
                diag.matches += 1;
                diag.match_bytes += l as u64;
                diag.len_hist[lbin(l)] += 1;
                if is_concrete {
                    diag.len_hist_concrete[lbin(l)] += 1;
                }
                if d >= 32 {
                    diag.m_dist_ge32 += 1;
                }
                if l <= 32 {
                    diag.m_len_le32 += 1;
                }
                if d >= 32 && l <= 32 {
                    diag.m_dist_ge32_len_le32 += 1;
                }
                if d == 1 {
                    diag.m_dist1 += 1;
                }
                if d < l {
                    diag.m_overlap += 1;
                }

                let bb = lr_bin(base_lit_run);
                base_lit_run = 0;

                let tail_start = syms.len() - l;
                for ks in &mut kstates {
                    ks.st.cmds_before += 1;
                    ks.st.lr_bins_before[bb] += 1;
                    if is_concrete && l <= ks.k {
                        for &v in &syms[tail_start..] {
                            ks.lits.push(v as u8);
                        }
                        ks.lit_run += l as u32;
                        ks.st.matches_inlined += 1;
                        ks.st.inlined_bytes += l as u64;
                        ks.st.lits_after += l as u64;
                    } else {
                        while ks.lit_run > MAX_LIT_RUN {
                            let c = ks.lit_run.min(MAX_LIT_ONLY);
                            ks.cmds.push((c, 0, 0));
                            ks.st.cmds_after += 1;
                            ks.st.sentinels_after += 1;
                            ks.lit_run -= c;
                        }
                        ks.st.lr_bins_after[lr_bin(ks.lit_run)] += 1;
                        ks.cmds.push((ks.lit_run, *len, *dist));
                        ks.st.cmds_after += 1;
                        ks.st.rem_match_bytes += l as u64;
                        ks.lit_run = 0;
                    }
                }
            }
            Op::BlockEnd { .. } => {}
        }
    }
    while base_lit_run > 0 {
        let c = base_lit_run.min(MAX_LIT_ONLY);
        diag.ppl_skip_sentinels += 1;
        base_lit_run -= c;
        for ks in &mut kstates {
            ks.st.cmds_before += 1;
        }
    }
    for ks in &mut kstates {
        while ks.lit_run > 0 {
            let c = ks.lit_run.min(MAX_LIT_ONLY);
            ks.cmds.push((c, 0, 0));
            ks.st.cmds_after += 1;
            ks.st.sentinels_after += 1;
            ks.lit_run -= c;
        }
    }
    diag.lit_dirty_64b_lines = line_has_lit.iter().filter(|&&x| x).count() as u64;

    // Verify byte-exact replay for K=4 and K=8 (and all K!)
    for ks in &kstates {
        let mut out = Vec::with_capacity(expected_out.len());
        let mut lp = 0usize;
        for &(lr, len, dist) in &ks.cmds {
            let lr = lr as usize;
            if lr > 0 {
                out.extend_from_slice(&ks.lits[lp..lp + lr]);
                lp += lr;
            }
            if len > 0 {
                let d = dist as usize;
                let l = len as usize;
                assert!(d > 0 && d <= out.len() + hist_len);
                for _ in 0..l {
                    let o = out.len();
                    let b = if d <= o {
                        out[o - d]
                    } else {
                        incoming_win[WINDOW - (d - o)]
                    };
                    out.push(b);
                }
            }
        }
        assert_eq!(out.as_slice(), expected_out, "CCIR K={} replay mismatch!", ks.k);
    }

    (kstates.into_iter().map(|ks| ks.st).collect(), diag)
}

fn merge_dac(dst: &mut DacStats, src: &DacStats) {
    dst.raw_bytes += src.raw_bytes;
    dst.chunks += src.chunks;
    dst.chunks_collapsed += src.chunks_collapsed;
    dst.chunks_extinct_6a += src.chunks_extinct_6a;
    dst.pre_bytes += src.pre_bytes;
    dst.pre_lits += src.pre_lits;
    dst.pre_matches += src.pre_matches;
    dst.pre_match_bytes += src.pre_match_bytes;
    dst.pre_cmds += src.pre_cmds;
    dst.pre_rewinds += src.pre_rewinds;
    dst.dac_p0_bytes += src.dac_p0_bytes;
    dst.dac_p1_8_bytes += src.dac_p1_8_bytes;
    dst.dac_p9_16_bytes += src.dac_p9_16_bytes;
    dst.dac_p17_32_bytes += src.dac_p17_32_bytes;
    dst.dac_p33_64_bytes += src.dac_p33_64_bytes;
    dst.dac_p65_128_bytes += src.dac_p65_128_bytes;
    dst.dac_p129_255_bytes += src.dac_p129_255_bytes;
    dst.dac_ascii_bytes += src.dac_ascii_bytes;
    dst.dac_lits += src.dac_lits;
    dst.dac_matches += src.dac_matches;
    dst.dac_match_bytes += src.dac_match_bytes;
    dst.transitions_to_dac += src.transitions_to_dac;
    dst.transitions_to_6a += src.transitions_to_6a;
    dst.recompact_scans += src.recompact_scans;
    dst.recompact_upgrades += src.recompact_upgrades;
    dst.recompact_to_6a += src.recompact_to_6a;
    dst.collision_traps += src.collision_traps;
    dst.dead_evictions += src.dead_evictions;
    dst.live_remaps += src.live_remaps;
    dst.token_fallbacks += src.token_fallbacks;
    dst.epochs_total += src.epochs_total;
    dst.palette_weighted_sum += src.palette_weighted_sum;
    dst.dac_total_bytes += src.dac_total_bytes;
    dst.max_palette_used = dst.max_palette_used.max(src.max_palette_used);
    dst.collapse_offs.extend_from_slice(&src.collapse_offs);
    dst.dac_tainted_bytes += src.dac_tainted_bytes;
    dst.dac_top8_tainted_bytes += src.dac_top8_tainted_bytes;
    dst.dac_top16_tainted_bytes += src.dac_top16_tainted_bytes;
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let base = "/home/antigravity/upigz-perf-corpora";
    let corpora: Vec<(&str, &str, Vec<usize>)> = vec![
        ("cg_wd-16", "cg_wd-16.json.gz", vec![256, 512, 1024]),
        ("cg_source-8", "cg_source-8.tar.gz", vec![256, 512, 1024]),
        ("cg_binary-8", "cg_binary-8.tar.gz", vec![256, 512, 1024]),
        ("source-small", "source-small.tar.gz", vec![64, 128]),
        ("cal_wd-2", "cal_wd-2.json.gz", vec![64, 128]),
    ];

    let ks = [3usize, 4, 6, 8, 12, 16, 258];
    let mut json_rows: Vec<String> = Vec::new();
    let filter = args.get(1).map(|s| s.as_str());

    for (name, fname, chunk_sizes) in corpora {
        if let Some(f) = filter {
            if f != name && f != "all" {
                continue;
            }
        }
        let path = Path::new(base).join(fname);
        let data = fs::read(&path).expect("read calibration corpus");
        let body_start = parse_gzip_header(&data).expect("gzip header");
        let (ops, block_starts, raw) = decode_all_blocks(&data, body_start).expect("decode");

        // Map blocks -> op ranges and raw byte ranges
        let mut block_op_ranges: Vec<(usize, usize, usize, usize, usize)> = Vec::new();
        let mut cur_op_start = 0usize;
        let mut cur_raw_start = 0usize;
        let mut cur_raw_end = 0usize;
        let mut blk_i = 0usize;
        for (i, op) in ops.iter().enumerate() {
            match op {
                Op::Lit(_) => cur_raw_end += 1,
                Op::Match { len, .. } => cur_raw_end += *len as usize,
                Op::Stored(s) => cur_raw_end += s.len(),
                Op::BlockEnd { .. } => {
                    block_op_ranges.push((
                        block_starts[blk_i],
                        cur_op_start,
                        i + 1,
                        cur_raw_start,
                        cur_raw_end,
                    ));
                    cur_op_start = i + 1;
                    cur_raw_start = cur_raw_end;
                    blk_i += 1;
                }
            }
        }
        assert_eq!(cur_raw_end, raw.len());

        println!(
            "========================================================================\n\
             CORPUS: {} (gz={} B, raw={} B, ratio={:.3}x, blocks={})\n\
             ========================================================================",
            name,
            data.len(),
            raw.len(),
            raw.len() as f64 / data.len() as f64,
            block_op_ranges.len()
        );

        for chunk_kib in chunk_sizes {
            let chunk_bits = chunk_kib * 1024 * 8;
            let mut chunk_blk_starts = vec![0usize];
            let mut target = body_start * 8 + chunk_bits;
            for (bi, &(bp, _, _, _, _)) in block_op_ranges.iter().enumerate().skip(1) {
                if bp >= target {
                    chunk_blk_starts.push(bi);
                    target = bp + chunk_bits;
                }
            }
            chunk_blk_starts.push(block_op_ranges.len());
            let n_chunks = chunk_blk_starts.len() - 1;
            if n_chunks <= 1 {
                continue;
            }
            let c0_raw = block_op_ranges[chunk_blk_starts[1] - 1].4;
            let last_c_b0 = chunk_blk_starts[n_chunks - 1];
            let last_c_b1 = chunk_blk_starts[n_chunks];
            let last_chunk_raw = block_op_ranges[last_c_b1 - 1].4 - block_op_ranges[last_c_b0].3;

            let mut dac_64k = DacStats::default();
            let mut dac_160k = DacStats::default();
            let mut ccir_agg: Vec<CcirKStats> = ks.iter().map(|&k| CcirKStats { k, ..Default::default() }).collect();
            let mut diag_agg = DiagStats::default();
            let mut spec_raw_total = 0u64;

            for c in 1..n_chunks {
                let b0 = chunk_blk_starts[c];
                let b1 = chunk_blk_starts[c + 1];
                let op0 = block_op_ranges[b0].1;
                let op1 = block_op_ranges[b1 - 1].2;
                let r0 = block_op_ranges[b0].3;
                let r1 = block_op_ranges[b1 - 1].4;
                spec_raw_total += (r1 - r0) as u64;

                let hist_len = r0.min(WINDOW);
                let mut inc_win = [0u8; WINDOW];
                if hist_len > 0 {
                    inc_win[WINDOW - hist_len..WINDOW].copy_from_slice(&raw[r0 - hist_len..r0]);
                }

                // DAC with 64K ring stride (true 192 KiB L2-resident ring!), 256K recompact, cap=128, margin=8
                let d64 = simulate_dac_chunk(&ops[op0..op1], &inc_win, hist_len, &raw[r0..r1], 65_536, 262_144, 128, 8);
                merge_dac(&mut dac_64k, &d64);

                // DAC with 160K ring stride (W5 stride), 256K recompact, cap=128, margin=8
                let d160 = simulate_dac_chunk(&ops[op0..op1], &inc_win, hist_len, &raw[r0..r1], 163_518, 262_144, 128, 8);
                merge_dac(&mut dac_160k, &d160);

                // CCIR & Diagnostics
                let (ck, dg) = simulate_ccir_and_diag(&ops[op0..op1], &inc_win, hist_len, &raw[r0..r1], &ks);
                for (a, b) in ccir_agg.iter_mut().zip(ck.iter()) {
                    a.cmds_before += b.cmds_before;
                    a.cmds_after += b.cmds_after;
                    a.sentinels_after += b.sentinels_after;
                    a.matches_inlined += b.matches_inlined;
                    a.inlined_bytes += b.inlined_bytes;
                    a.lits_before += b.lits_before;
                    a.lits_after += b.lits_after;
                    a.rem_match_bytes += b.rem_match_bytes;
                    for i in 0..4 {
                        a.lr_bins_before[i] += b.lr_bins_before[i];
                        a.lr_bins_after[i] += b.lr_bins_after[i];
                    }
                }
                diag_agg.raw_bytes += dg.raw_bytes;
                diag_agg.lits += dg.lits;
                diag_agg.matches += dg.matches;
                diag_agg.match_bytes += dg.match_bytes;
                for i in 0..8 {
                    diag_agg.len_hist[i] += dg.len_hist[i];
                    diag_agg.len_hist_concrete[i] += dg.len_hist_concrete[i];
                }
                diag_agg.m_dist_ge32 += dg.m_dist_ge32;
                diag_agg.m_len_le32 += dg.m_len_le32;
                diag_agg.m_dist_ge32_len_le32 += dg.m_dist_ge32_len_le32;
                diag_agg.m_dist1 += dg.m_dist1;
                diag_agg.m_overlap += dg.m_overlap;
                diag_agg.m_lit_run_zero += dg.m_lit_run_zero;
                diag_agg.m_same_dist += dg.m_same_dist;
                diag_agg.total_64b_lines += dg.total_64b_lines;
                diag_agg.lit_dirty_64b_lines += dg.lit_dirty_64b_lines;
                diag_agg.ppl_skip_sentinels += dg.ppl_skip_sentinels;
            }

            let rb = spec_raw_total as f64;
            println!(
                "\n--- [{} | chunk={} KiB | n_chunks={} | C0={:.1}% | spec={:.2} MiB | last_chunk={:.1}% of spec] ---",
                name, chunk_kib, n_chunks, 100.0 * c0_raw as f64 / raw.len() as f64,
                rb / 1048576.0, 100.0 * last_chunk_raw as f64 / rb
            );
            for (label, d) in [("DAC-64K", &dac_64k), ("DAC-160K", &dac_160k)] {
                let dac_cov = 100.0 * d.dac_total_bytes as f64 / rb;
                let avg_p = if d.dac_total_bytes > 0 {
                    d.palette_weighted_sum as f64 / d.dac_total_bytes as f64
                } else { 0.0 };
                let tok_pre_bb = (d.pre_lits + 4 * d.pre_cmds) as f64 / rb;
                println!(
                    "  [{}] collapsed={}/{} (6A={}/{}) | cov={:.2}% (pre={:.2}%, p0={:.2}%, p1-8={:.2}%, p9-16={:.2}%, p17-32={:.2}%, p33-64={:.2}%, p65-128={:.2}%) | ascii={:.1}% | avg_|P|={:.1} max_|P|={}",
                    label, d.chunks_collapsed, d.chunks, d.chunks_extinct_6a, d.chunks,
                    dac_cov,
                    100.0 * d.pre_bytes as f64 / rb,
                    100.0 * d.dac_p0_bytes as f64 / rb,
                    100.0 * d.dac_p1_8_bytes as f64 / rb,
                    100.0 * d.dac_p9_16_bytes as f64 / rb,
                    100.0 * d.dac_p17_32_bytes as f64 / rb,
                    100.0 * d.dac_p33_64_bytes as f64 / rb,
                    100.0 * d.dac_p65_128_bytes as f64 / rb,
                    100.0 * d.dac_ascii_bytes as f64 / d.dac_total_bytes.max(1) as f64,
                    avg_p, d.max_palette_used
                );
                println!(
                    "           pre_tok={:.4} B/B (cmds={}, rewinds={}) | trans_dac={} trans_6a={} recomp_scans={} upg={} to_6a={} | traps={} (dead={} remap={} fb={}) epochs={}",
                    tok_pre_bb, d.pre_cmds, d.pre_rewinds,
                    d.transitions_to_dac, d.transitions_to_6a,
                    d.recompact_scans, d.recompact_upgrades, d.recompact_to_6a,
                    d.collision_traps, d.dead_evictions, d.live_remaps, d.token_fallbacks,
                    d.epochs_total
                );
                if d.dac_tainted_bytes > 0 {
                    println!(
                        "           DAC tainted={:.2}% of DAC bytes | top8_cov={:.1}% | top16_cov={:.1}% | offs={:?}",
                        100.0 * d.dac_tainted_bytes as f64 / d.dac_total_bytes.max(1) as f64,
                        100.0 * d.dac_top8_tainted_bytes as f64 / d.dac_tainted_bytes as f64,
                        100.0 * d.dac_top16_tainted_bytes as f64 / d.dac_tainted_bytes as f64,
                        d.collapse_offs
                    );
                } else {
                    println!("           DAC offs={:?}", d.collapse_offs);
                }
            }

            println!("  [CCIR Concrete Short-Match Coalescing (ALL spec chunks, fresh-compatible)]:");
            let base_tok_bb = (ccir_agg[0].lits_before + 4 * ccir_agg[0].cmds_before) as f64 / rb;
            println!("    Baseline M3a: cmds={}, lits={} B, tok={:.4} B/B",
                ccir_agg[0].cmds_before, ccir_agg[0].lits_before, base_tok_bb);
            for ck in &ccir_agg {
                let tok_bb = (ck.lits_after + 4 * ck.cmds_after) as f64 / rb;
                let saved_cmds = 100.0 * (1.0 - ck.cmds_after as f64 / ck.cmds_before.max(1) as f64);
                let delta_bb = tok_bb - base_tok_bb;
                let tot_m_after = (ck.lr_bins_after.iter().sum::<u64>()).max(1) as f64;
                println!(
                    "    K={:3}: cmds={:7} ({:5.1}% saved) | inlined={:7} ({:.1}% of matches) | tok={:.4} B/B ({:+.4} B/B) | lr==0:{:.1}% lr1-8:{:.1}% lr9-32:{:.1}% lr>32:{:.1}%",
                    ck.k, ck.cmds_after, saved_cmds, ck.matches_inlined,
                    100.0 * ck.matches_inlined as f64 / diag_agg.matches.max(1) as f64,
                    tok_bb, delta_bb,
                    100.0 * ck.lr_bins_after[0] as f64 / tot_m_after,
                    100.0 * ck.lr_bins_after[1] as f64 / tot_m_after,
                    100.0 * ck.lr_bins_after[2] as f64 / tot_m_after,
                    100.0 * ck.lr_bins_after[3] as f64 / tot_m_after,
                );
            }

            let ms = diag_agg.matches.max(1) as f64;
            println!(
                "  [DIAG] PPL lit_dirty_64B_lines={:.1}% ({}/{}) | dist>=32:{:.1}% len<=32:{:.1}% both:{:.1}% dist==1:{:.1}% overlap:{:.1}% lr==0:{:.1}% same_dist:{:.1}%",
                100.0 * diag_agg.lit_dirty_64b_lines as f64 / diag_agg.total_64b_lines.max(1) as f64,
                diag_agg.lit_dirty_64b_lines, diag_agg.total_64b_lines,
                100.0 * diag_agg.m_dist_ge32 as f64 / ms,
                100.0 * diag_agg.m_len_le32 as f64 / ms,
                100.0 * diag_agg.m_dist_ge32_len_le32 as f64 / ms,
                100.0 * diag_agg.m_dist1 as f64 / ms,
                100.0 * diag_agg.m_overlap as f64 / ms,
                100.0 * diag_agg.m_lit_run_zero as f64 / ms,
                100.0 * diag_agg.m_same_dist as f64 / ms,
            );
            let lnames = ["3", "4", "5", "6", "7-8", "9-16", "17-32", "33+"];
            print!("  [LEN ALL/CONC]: ");
            for i in 0..8 {
                print!("{}={:.1}%/{:.1}% ", lnames[i],
                    100.0 * diag_agg.len_hist[i] as f64 / ms,
                    100.0 * diag_agg.len_hist_concrete[i] as f64 / ms);
            }
            println!();

            // Emit compact JSON row
            let d = &dac_64k;
            let k4 = &ccir_agg[1];
            let k8 = &ccir_agg[3];
            let row = format!(
                concat!(
                    "{{\"corpus\":\"{}\",\"chunk_kib\":{},\"total_raw\":{},\"c0_raw\":{},\"spec_raw\":{},\"last_chunk_raw\":{},",
                    "\"spec_lits\":{},\"spec_matches\":{},\"spec_match_bytes\":{},\"base_cmds\":{},\"base_tok_bb\":{:.5},",
                    "\"dac64_pre_bytes\":{},\"dac64_pre_lits\":{},\"dac64_pre_matches\":{},\"dac64_pre_match_bytes\":{},\"dac64_pre_cmds\":{},\"dac64_pre_rewinds\":{},",
                    "\"dac64_p0\":{},\"dac64_p1_8\":{},\"dac64_p9_16\":{},\"dac64_p17_32\":{},\"dac64_p33_64\":{},\"dac64_p65_128\":{},\"dac64_p129_255\":{},",
                    "\"dac64_ascii\":{},\"dac64_lits\":{},\"dac64_matches\":{},\"dac64_match_bytes\":{},",
                    "\"dac64_traps\":{},\"dac64_fallbacks\":{},\"dac64_epochs\":{},\"dac64_recomp_scans\":{},\"dac64_recomp_upg\":{},\"dac64_recomp_6a\":{},",
                    "\"ccir_k4_cmds\":{},\"ccir_k4_inlined\":{},\"ccir_k4_tok_bb\":{:.5},",
                    "\"ccir_k8_cmds\":{},\"ccir_k8_inlined\":{},\"ccir_k8_tok_bb\":{:.5},",
                    "\"ppl_lit_dirty_64b_pct\":{:.2}}}"
                ),
                name, chunk_kib, raw.len(), c0_raw, spec_raw_total, last_chunk_raw,
                diag_agg.lits, diag_agg.matches, diag_agg.match_bytes, k4.cmds_before, base_tok_bb,
                d.pre_bytes, d.pre_lits, d.pre_matches, d.pre_match_bytes, d.pre_cmds, d.pre_rewinds,
                d.dac_p0_bytes, d.dac_p1_8_bytes, d.dac_p9_16_bytes, d.dac_p17_32_bytes, d.dac_p33_64_bytes, d.dac_p65_128_bytes, d.dac_p129_255_bytes,
                d.dac_ascii_bytes, d.dac_lits, d.dac_matches, d.dac_match_bytes,
                d.collision_traps, d.token_fallbacks, d.epochs_total, d.recompact_scans, d.recompact_upgrades, d.recompact_to_6a,
                k4.cmds_after, k4.matches_inlined, (k4.lits_after + 4 * k4.cmds_after) as f64 / rb,
                k8.cmds_after, k8.matches_inlined, (k8.lits_after + 4 * k8.cmds_after) as f64 / rb,
                100.0 * diag_agg.lit_dirty_64b_lines as f64 / diag_agg.total_64b_lines.max(1) as f64
            );
            json_rows.push(row);
        }
    }

    let out_json = format!("[\n  {}\n]\n", json_rows.join(",\n  "));
    fs::write(
        "/home/antigravity/lmmx/upigz/research/w6_algo_swarm/inventors/inv4_token_ir/cal_enum_results.json",
        out_json,
    )
    .expect("write json");
    println!("\nWrote cal_enum_results.json successfully (all byte-exact assertions passed!).");
}
