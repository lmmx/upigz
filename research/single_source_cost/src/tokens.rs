//! Split-lane token representation, 32-bit packing/unpacking (1-to-1 mirror of
//! `Upigz.TokenReplay`), and an exact RFC 1951 DEFLATE-to-TokenStream encoder for
//! testing and benchmarking on real compressed corpora.

pub const WINDOW: usize = 32_768;
pub const LIN_OUT_MARGIN: usize = 322;
pub const LIT_ONLY_TAG: u32 = 511u32 << 23;
pub const MAX_LIT_RUN: u32 = 510;
pub const MAX_LIT_ONLY: u32 = 0x007F_FFFF;
pub const STRIPE: usize = 65_536;

pub type Err = &'static str;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TokenCmd {
    Match {
        lit_run: usize,
        len: usize,
        dist: usize,
    },
    LitOnly(usize),
}

#[inline(always)]
pub fn pack_match_cmd(lit_run: usize, len: usize, dist: usize) -> Option<u32> {
    if lit_run <= MAX_LIT_RUN as usize && (3..=258).contains(&len) && (1..=WINDOW).contains(&dist) {
        Some(((lit_run as u32) << 23) | (((len - 3) as u32) << 15) | ((dist - 1) as u32))
    } else {
        None
    }
}

#[inline(always)]
pub fn pack_lit_only(n: usize) -> Option<u32> {
    if n <= MAX_LIT_ONLY as usize {
        Some(LIT_ONLY_TAG | (n as u32))
    } else {
        None
    }
}

#[inline(always)]
pub fn unpack_cmd(w: u32) -> TokenCmd {
    if w >= LIT_ONLY_TAG {
        TokenCmd::LitOnly((w & MAX_LIT_ONLY) as usize)
    } else {
        let lit_run = (w >> 23) as usize;
        let len = ((((w >> 15) & 0xFF) + 3) as usize).min(258);
        let dist = ((w & 0x7FFF) + 1) as usize;
        TokenCmd::Match { lit_run, len, dist }
    }
}

#[derive(Clone, Default)]
pub struct TokenStream {
    pub lits: Vec<u8>,
    pub lits_len: usize,
    pub cmds: Vec<u32>,
    pub prefix_len: usize,
    pub pending_lit_run: u32,
    pub finalized: bool,
}

impl TokenStream {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_literal(&mut self, b: u8) {
        self.lits.push(b);
        self.pending_lit_run += 1;
        self.prefix_len += 1;
        while self.pending_lit_run > MAX_LIT_ONLY {
            self.cmds.push(LIT_ONLY_TAG | MAX_LIT_ONLY);
            self.pending_lit_run -= MAX_LIT_ONLY;
        }
    }

    pub fn push_literals(&mut self, slice: &[u8]) {
        self.lits.extend_from_slice(slice);
        self.prefix_len += slice.len();
        let mut rem = slice.len();
        while rem > 0 {
            let take = rem.min((MAX_LIT_ONLY - self.pending_lit_run) as usize);
            self.pending_lit_run += take as u32;
            rem -= take;
            if self.pending_lit_run >= MAX_LIT_ONLY {
                self.cmds.push(LIT_ONLY_TAG | MAX_LIT_ONLY);
                self.pending_lit_run -= MAX_LIT_ONLY;
            }
        }
    }

    pub fn push_match(&mut self, len: usize, dist: usize) -> Result<(), Err> {
        if !(3..=258).contains(&len) || !(1..=WINDOW).contains(&dist) {
            return Err("invalid match bounds");
        }
        while self.pending_lit_run > MAX_LIT_RUN {
            let chunk = self.pending_lit_run.min(MAX_LIT_ONLY);
            self.cmds.push(LIT_ONLY_TAG | chunk);
            self.pending_lit_run -= chunk;
        }
        let w = pack_match_cmd(self.pending_lit_run as usize, len, dist)
            .ok_or("failed to pack match cmd")?;
        self.cmds.push(w);
        self.pending_lit_run = 0;
        self.prefix_len += len;
        Ok(())
    }

    /// Flush remaining pending literals, record exact `lits_len`, and append 8 zero pad bytes
    /// (exact mirror of W6 `TokenStream::finalize_cmds`).
    pub fn finalize_cmds(&mut self) {
        if self.finalized {
            return;
        }
        let mut r = self.pending_lit_run;
        while r > 0 {
            let chunk = r.min(MAX_LIT_ONLY);
            self.cmds.push(LIT_ONLY_TAG | chunk);
            r -= chunk;
        }
        self.pending_lit_run = 0;
        self.lits_len = self.lits.len();
        self.lits.extend_from_slice(&[0u8; 8]);
        self.finalized = true;
    }

    pub fn exact_lits(&self) -> &[u8] {
        let n = if self.finalized {
            self.lits_len
        } else {
            self.lits.len()
        };
        &self.lits[..n]
    }
}

// =========================================================================
// Minimal exact RFC 1951 DEFLATE parser -> TokenStream (for real corpora)
// =========================================================================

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

struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    bb: u64,
    bc: u32,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            bb: 0,
            bc: 0,
        }
    }

    fn refill(&mut self) {
        while self.bc <= 56 && self.pos < self.data.len() {
            self.bb |= (self.data[self.pos] as u64) << self.bc;
            self.pos += 1;
            self.bc += 8;
        }
    }

    fn take(&mut self, n: u32) -> Result<u32, Err> {
        self.refill();
        if self.bc < n {
            return Err("unexpected EOF in deflate stream");
        }
        let v = (self.bb & ((1u64 << n) - 1)) as u32;
        self.bb >>= n;
        self.bc -= n;
        Ok(v)
    }

    fn align(&mut self) {
        let drop = self.bc & 7;
        self.bb >>= drop;
        self.bc -= drop;
    }

    fn read_byte(&mut self) -> Result<u8, Err> {
        Ok(self.take(8)? as u8)
    }
}

struct HuffTable {
    max_bits: u32,
    /// `(sym, len)` indexed by bit-reversed codeword of width `max_bits`
    entries: Vec<(u16, u8)>,
}

impl HuffTable {
    fn build(lens: &[u8]) -> Result<Self, Err> {
        let max_bits = lens.iter().copied().max().unwrap_or(0) as u32;
        if max_bits == 0 || max_bits > 15 {
            return Err("invalid Huffman max_bits");
        }
        let mut bl_count = [0u32; 16];
        for &l in lens {
            if l > 0 {
                bl_count[l as usize] += 1;
            }
        }
        let mut next_code = [0u32; 16];
        let mut code = 0u32;
        for bits in 1..=15 {
            code = (code + bl_count[bits - 1]) << 1;
            next_code[bits] = code;
        }
        let size = 1usize << max_bits;
        let mut entries = vec![(0u16, 0u8); size];
        for (sym, &l) in lens.iter().enumerate() {
            if l == 0 {
                continue;
            }
            let c = next_code[l as usize];
            next_code[l as usize] += 1;
            // reverse `l` bits
            let mut rev = 0usize;
            for b in 0..l {
                if (c >> (l - 1 - b)) & 1 != 0 {
                    rev |= 1 << b;
                }
            }
            let step = 1usize << l;
            let mut idx = rev;
            while idx < size {
                entries[idx] = (sym as u16, l);
                idx += step;
            }
        }
        Ok(Self { max_bits, entries })
    }

    fn decode(&self, br: &mut BitReader<'_>) -> Result<u16, Err> {
        br.refill();
        let mask = (1u64 << self.max_bits) - 1;
        let (sym, len) = self.entries[(br.bb & mask) as usize];
        if len == 0 || br.bc < len as u32 {
            return Err("invalid Huffman symbol");
        }
        br.bb >>= len;
        br.bc -= len as u32;
        Ok(sym)
    }
}

/// Parse a raw RFC 1951 DEFLATE stream directly into a finalized split-lane `TokenStream`.
pub fn deflate_to_tokens(raw_deflate: &[u8]) -> Result<TokenStream, Err> {
    let mut br = BitReader::new(raw_deflate);
    let mut tok = TokenStream::new();
    loop {
        let bfinal = br.take(1)?;
        let btype = br.take(2)?;
        match btype {
            0 => {
                br.align();
                let lo = br.read_byte()? as u16;
                let hi = br.read_byte()? as u16;
                let len = lo | (hi << 8);
                let nlo = br.read_byte()? as u16;
                let nhi = br.read_byte()? as u16;
                let nlen = nlo | (nhi << 8);
                if len != !nlen {
                    return Err("stored block LEN/NLEN mismatch");
                }
                let mut tmp = Vec::with_capacity(len as usize);
                for _ in 0..len {
                    tmp.push(br.read_byte()?);
                }
                tok.push_literals(&tmp);
            }
            1 | 2 => {
                let (lit_tab, dist_tab) = if btype == 1 {
                    let mut ll = [0u8; 288];
                    ll[..144].fill(8);
                    ll[144..256].fill(9);
                    ll[256..280].fill(7);
                    ll[280..288].fill(8);
                    let dl = [5u8; 32];
                    (HuffTable::build(&ll)?, HuffTable::build(&dl)?)
                } else {
                    let hlit = br.take(5)? as usize + 257;
                    let hdist = br.take(5)? as usize + 1;
                    let hclen = br.take(4)? as usize + 4;
                    let mut cl = [0u8; 19];
                    for i in 0..hclen {
                        cl[CL_ORDER[i]] = br.take(3)? as u8;
                    }
                    let cl_tab = HuffTable::build(&cl)?;
                    let total = hlit + hdist;
                    let mut lens = vec![0u8; total];
                    let mut i = 0usize;
                    while i < total {
                        let sym = cl_tab.decode(&mut br)?;
                        match sym {
                            0..=15 => {
                                lens[i] = sym as u8;
                                i += 1;
                            }
                            16 => {
                                if i == 0 {
                                    return Err("repeat with no previous length");
                                }
                                let rep = 3 + br.take(2)? as usize;
                                let prev = lens[i - 1];
                                for _ in 0..rep {
                                    lens[i] = prev;
                                    i += 1;
                                }
                            }
                            17 => {
                                let rep = 3 + br.take(3)? as usize;
                                i += rep;
                            }
                            18 => {
                                let rep = 11 + br.take(7)? as usize;
                                i += rep;
                            }
                            _ => return Err("invalid cl sym"),
                        }
                    }
                    (
                        HuffTable::build(&lens[..hlit])?,
                        HuffTable::build(&lens[hlit..total])?,
                    )
                };
                loop {
                    let sym = lit_tab.decode(&mut br)?;
                    if sym < 256 {
                        tok.push_literal(sym as u8);
                    } else if sym == 256 {
                        break;
                    } else if sym <= 285 {
                        let li = (sym - 257) as usize;
                        let len = LEN_BASE[li] as usize + br.take(LEN_EXTRA[li] as u32)? as usize;
                        let dsym = dist_tab.decode(&mut br)? as usize;
                        if dsym >= 30 {
                            return Err("invalid distance symbol");
                        }
                        let dist =
                            DIST_BASE[dsym] as usize + br.take(DIST_EXTRA[dsym] as u32)? as usize;
                        tok.push_match(len, dist)?;
                    } else {
                        return Err("invalid litlen symbol");
                    }
                }
            }
            _ => return Err("invalid BTYPE"),
        }
        if bfinal == 1 {
            break;
        }
    }
    tok.finalize_cmds();
    Ok(tok)
}
