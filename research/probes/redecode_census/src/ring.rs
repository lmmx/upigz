//! Bounded 64 KiB-entry (128 KiB byte) cache-resident `u16` ring Pass-1 decoder.
//!
//! Layout: `[u16; 65536]` = 131,072 bytes (128 KiB).
//! - Entries `[0, o)` hold the live rolling history + recently decoded symbols.
//! - Initialized with window markers `256 + i` in `[0..WINDOW]`, `o = WINDOW`.
//! - When `o` crosses `OUT_END = RING_LEN - SLACK - OUT_MARGIN`, the trailing
//!   `WINDOW` (32,768) symbols slide to `[0..WINDOW]` and `o` resets to `WINDOW`,
//!   adding the evicted count to `base`.
//! - Keeps zero modulo operations in the hot loop and preserves exact overlapping
//!   copies (`dst < len`), stored blocks of arbitrary length, fixed/dynamic blocks,
//!   and short chunks (`< 32 KiB`).

use crate::fast::{
    build, dist_entry, lit_entry, Err, DB, DIST_ENOUGH, EOB, EXC, INVALID, LB, LIT, LIT_ENOUGH,
    SLACK, SUB,
};
use crate::gz::WINDOW;

pub const RING_LEN: usize = 65536; // 64 KiB entries = 128 KiB total working set
const OUT_MARGIN: usize = 258 + 64;
const OUT_END: usize = RING_LEN - SLACK - OUT_MARGIN; // 65,198

#[cfg(not(feature = "unchecked"))]
macro_rules! get {
    ($s:expr, $i:expr) => {
        $s[$i]
    };
}
#[cfg(feature = "unchecked")]
macro_rules! get {
    ($s:expr, $i:expr) => {
        unsafe { *$s.get_unchecked($i) }
    };
}
#[cfg(not(feature = "unchecked"))]
macro_rules! put {
    ($s:expr, $i:expr, $v:expr) => {
        $s[$i] = $v
    };
}
#[cfg(feature = "unchecked")]
macro_rules! put {
    ($s:expr, $i:expr, $v:expr) => {
        unsafe { *$s.get_unchecked_mut($i) = $v }
    };
}
#[cfg(not(feature = "unchecked"))]
macro_rules! rd_u8x8 {
    ($s:expr, $i:expr) => {{
        let a: [u8; 8] = $s[$i..$i + 8].try_into().unwrap();
        a
    }};
}
#[cfg(feature = "unchecked")]
macro_rules! rd_u8x8 {
    ($s:expr, $i:expr) => {
        unsafe { ($s.as_ptr().add($i) as *const [u8; 8]).read_unaligned() }
    };
}
#[cfg(not(feature = "unchecked"))]
macro_rules! rdw_u16 {
    ($s:expr, $i:expr) => {{
        let a: [u16; 4] = $s[$i..$i + 4].try_into().unwrap();
        a
    }};
}
#[cfg(feature = "unchecked")]
macro_rules! rdw_u16 {
    ($s:expr, $i:expr) => {
        unsafe { ($s.as_ptr().add($i) as *const [u16; 4]).read_unaligned() }
    };
}
#[cfg(not(feature = "unchecked"))]
macro_rules! wrw_u16 {
    ($s:expr, $i:expr, $w:expr) => {
        $s[$i..$i + 4].copy_from_slice(&$w)
    };
}
#[cfg(feature = "unchecked")]
macro_rules! wrw_u16 {
    ($s:expr, $i:expr, $w:expr) => {
        unsafe { ($s.as_mut_ptr().add($i) as *mut [u16; 4]).write_unaligned($w) }
    };
}

#[inline(always)]
fn extra_fast(saved: u64, e: u32) -> usize {
    let low = saved & ((1u64 << (e & 31)) - 1);
    low.wrapping_shr(e >> 8) as usize
}

#[inline(always)]
fn extra(saved: u64, e: u32) -> usize {
    ((saved & !(u64::MAX << (e & 0x3f))) >> ((e >> 8) & 0xf)) as usize
}

struct Bits<'a> {
    inp: &'a [u8],
    pos: usize,
    bb: u64,
    bc: u32,
}

impl Bits<'_> {
    fn at(inp: &[u8], bitpos: u64) -> Result<Bits<'_>, Err> {
        let mut b = Bits {
            inp,
            pos: (bitpos / 8) as usize,
            bb: 0,
            bc: 0,
        };
        let skip = (bitpos % 8) as u32;
        if skip != 0 {
            b.take(skip)?;
        }
        Ok(b)
    }
    #[inline(always)]
    fn refill(&mut self) -> Result<(), Err> {
        let w = self
            .inp
            .get(self.pos..self.pos + 8)
            .ok_or("input overrun")?;
        self.bb |= u64::from_le_bytes(w.try_into().unwrap()) << self.bc;
        self.pos += (7 - ((self.bc >> 3) & 7)) as usize;
        self.bc |= 56;
        Ok(())
    }
    fn take(&mut self, n: u32) -> Result<u32, Err> {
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

pub struct RingOut {
    pub len: usize,
    pub end_bitpos: u64,
    pub finished: bool,
    pub blocks: usize,
    pub slides: usize,
}

pub struct RingDecoder {
    lit: Box<[u32; LIT_ENOUGH]>,
    dist: Box<[u32; DIST_ENOUGH]>,
    ring: Box<[u16; RING_LEN]>,
}

impl Default for RingDecoder {
    fn default() -> Self {
        RingDecoder {
            lit: Box::new([INVALID; LIT_ENOUGH]),
            dist: Box::new([INVALID; DIST_ENOUGH]),
            ring: Box::new([0u16; RING_LEN]),
        }
    }
}

impl RingDecoder {
    /// Run bounded 64 KiB-entry (128 KiB) `u16` ring Pass-1 from `bitpos` until the final
    /// block ends or a block starts at or past `stop_bitpos`. Writes the exact final 32 KiB
    /// `Φ_k` into `phi_out`.
    pub fn run(
        &mut self,
        inp: &[u8],
        bitpos: u64,
        stop_bitpos: u64,
        phi_out: &mut [u16; WINDOW],
    ) -> Result<RingOut, Err> {
        let mut b = Bits::at(inp, bitpos)?;
        // Seed window markers 256..256+WINDOW
        for (i, v) in self.ring[..WINDOW].iter_mut().enumerate() {
            *v = 256 + i as u16;
        }
        let mut o = WINDOW;
        let mut base = 0usize;
        let mut blocks = 0usize;
        let mut slides = 0usize;

        loop {
            let bp = b.bitpos();
            if bp >= stop_bitpos {
                phi_out.copy_from_slice(&self.ring[o - WINDOW..o]);
                return Ok(RingOut {
                    len: base + (o - WINDOW),
                    end_bitpos: bp,
                    finished: false,
                    blocks,
                    slides,
                });
            }
            blocks += 1;
            let last = b.take(1)? == 1;
            let t = b.take(2)?;
            if t == 0 {
                self.stored(&mut b, &mut o, &mut base, &mut slides)?;
            } else {
                self.tables(&mut b, t)?;
                self.body(&mut b, &mut o, &mut base, &mut slides)?;
            }
            if last {
                b.align();
                phi_out.copy_from_slice(&self.ring[o - WINDOW..o]);
                return Ok(RingOut {
                    len: base + (o - WINDOW),
                    end_bitpos: b.bitpos(),
                    finished: true,
                    blocks,
                    slides,
                });
            }
        }
    }

    fn stored(
        &mut self,
        b: &mut Bits<'_>,
        o: &mut usize,
        base: &mut usize,
        slides: &mut usize,
    ) -> Result<(), Err> {
        b.align();
        let inp = b.inp;
        let p = b.byte_pos();
        let h = inp.get(p..p + 4).ok_or("input overrun")?;
        let len = u16::from_le_bytes([h[0], h[1]]) as usize;
        if len != !u16::from_le_bytes([h[2], h[3]]) as usize {
            return Err("stored length mismatch");
        }
        let mut rem = len;
        let mut sp = p + 4;
        inp.get(sp..sp + len).ok_or("input overrun")?;
        let limit = RING_LEN - SLACK;
        while rem > 0 {
            let room = limit.saturating_sub(*o);
            if room == 0 {
                self.ring.copy_within(*o - WINDOW..*o, 0);
                *base += *o - WINDOW;
                *o = WINDOW;
                *slides += 1;
                continue;
            }
            let take = rem.min(room);
            for (d, &x) in self.ring[*o..*o + take]
                .iter_mut()
                .zip(&inp[sp..sp + take])
            {
                *d = x as u16;
            }
            *o += take;
            sp += take;
            rem -= take;
        }
        *b = Bits {
            inp,
            pos: p + 4 + len,
            bb: 0,
            bc: 0,
        };
        Ok(())
    }

    fn tables(&mut self, b: &mut Bits<'_>, t: u32) -> Result<(), Err> {
        match t {
            1 => {
                let mut l = [0u8; 320];
                l[..144].fill(8);
                l[144..256].fill(9);
                l[256..280].fill(7);
                l[280..288].fill(8);
                l[288..320].fill(5);
                build(&mut self.lit[..], &l[..288], LB, lit_entry)?;
                build(&mut self.dist[..], &l[288..320], DB, dist_entry)
            }
            2 => self.dynamic_header(b),
            _ => Err("invalid block type"),
        }
    }

    fn dynamic_header(&mut self, b: &mut Bits<'_>) -> Result<(), Err> {
        let hlit = b.take(5)? as usize + 257;
        let hdist = b.take(5)? as usize + 1;
        let hclen = b.take(4)? as usize + 4;
        const ORD: [usize; 19] = [
            16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
        ];
        let mut pl = [0u8; 19];
        for &i in &ORD[..hclen] {
            pl[i] = b.take(3)? as u8;
        }
        let mut pt = [INVALID; 128];
        build(&mut pt, &pl, 7, |s, l| ((s as u32) << 16) | l)?;
        let total = hlit + hdist;
        let mut l = [0u8; 320 + 160];
        let mut i = 0;
        'lens: while i < total {
            if b.bc < 56 {
                b.refill()?;
            }
            for _ in 0..4 {
                let e = pt[(b.bb & 127) as usize];
                if e & EXC != 0 {
                    return Err("invalid precode");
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
                        return Err("repeat with no previous length");
                    }
                    let n = 3 + (b.bb & 3) as usize;
                    b.bb >>= 2;
                    b.bc -= 2;
                    let v = l[i - 1];
                    l[i..i + 8].copy_from_slice(&[v; 8]);
                    i += n;
                } else if sym == 17 {
                    let n = 3 + (b.bb & 7) as usize;
                    b.bb >>= 3;
                    b.bc -= 3;
                    l[i..i + 16].copy_from_slice(&[0; 16]);
                    i += n;
                } else {
                    let n = 11 + (b.bb & 127) as usize;
                    b.bb >>= 7;
                    b.bc -= 7;
                    l[i..i + 138].fill(0);
                    i += n;
                }
                if i >= total {
                    break 'lens;
                }
            }
        }
        if i > total {
            return Err("code lengths overflow");
        }
        if l[256] == 0 {
            return Err("no end-of-block code");
        }
        build(&mut self.lit[..], &l[..hlit], LB, lit_entry)?;
        build(&mut self.dist[..], &l[hlit..total], DB, dist_entry)
    }

    #[inline(never)]
    fn body(
        &mut self,
        b: &mut Bits<'_>,
        o_ref: &mut usize,
        base_ref: &mut usize,
        slides_ref: &mut usize,
    ) -> Result<(), Err> {
        let lit: &[u32; LIT_ENOUGH] = &self.lit;
        let dist: &[u32; DIST_ENOUGH] = &self.dist;
        let out: &mut [u16; RING_LEN] = &mut self.ring;
        let inp = b.inp;
        let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
        let mut o = *o_ref;
        let mut base = *base_ref;
        let mut slides = *slides_ref;
        let in_end = inp.len().saturating_sub(8);
        const LM: u64 = (1 << LB) - 1;
        const DM: u64 = (1 << DB) - 1;
        const PW: usize = 4;

        macro_rules! refill {
            () => {{
                let w: [u8; 8] = rd_u8x8!(inp, pos);
                bb |= u64::from_le_bytes(w).wrapping_shl(bc);
                pos += (7 - ((bc >> 3) & 7)) as usize;
                bc |= 56;
            }};
        }
        macro_rules! consume {
            ($x:expr) => {{
                bb = bb.wrapping_shr($x);
                bc = bc.wrapping_sub($x);
            }};
        }
        macro_rules! slide {
            () => {{
                out.copy_within(o - WINDOW..o, 0);
                base += o - WINDOW;
                o = WINDOW;
                slides += 1;
            }};
        }

        if o > OUT_END {
            slide!();
        }
        if pos <= in_end && (bc & 0xff) < 56 {
            refill!();
        }
        let mut e = lit[(bb & LM) as usize];
        let ended = 'fast: loop {
            if pos > in_end {
                break false;
            }
            if o > OUT_END {
                slide!();
            }
            let mut saved = bb;
            consume!(e);
            if e & LIT != 0 {
                let l = ((e >> 16) & 0xff) as u16;
                e = lit[(bb & LM) as usize];
                saved = bb;
                consume!(e);
                put!(out, o, l);
                o += 1;
                if e & LIT != 0 {
                    let l = ((e >> 16) & 0xff) as u16;
                    e = lit[(bb & LM) as usize];
                    saved = bb;
                    consume!(e);
                    put!(out, o, l);
                    o += 1;
                    if e & LIT != 0 {
                        let l = ((e >> 16) & 0xff) as u16;
                        e = lit[(bb & LM) as usize];
                        refill!();
                        put!(out, o, l);
                        o += 1;
                        continue;
                    }
                }
            }
            if e & EXC != 0 {
                if e & SUB == 0 {
                    if e & EOB != 0 {
                        break true;
                    }
                    return Err("invalid literal/length code");
                }
                e = get!(
                    lit,
                    ((e >> 16) & 0x7fff) as usize + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize
                );
                saved = bb;
                consume!(e);
                if e & LIT != 0 {
                    let l = ((e >> 16) & 0xff) as u16;
                    e = lit[(bb & LM) as usize];
                    refill!();
                    put!(out, o, l);
                    o += 1;
                    continue;
                }
                if e & EXC != 0 {
                    if e & EOB != 0 {
                        break true;
                    }
                    return Err("invalid literal/length code");
                }
            }
            let len = (e >> 16) as usize + extra_fast(saved, e);
            let mut d = dist[(bb & DM) as usize];
            if d & EXC != 0 {
                if d & SUB == 0 {
                    return Err("invalid distance code");
                }
                if (bc & 0xff) < 28 + 11 {
                    refill!();
                }
                consume!(DB);
                d = get!(
                    dist,
                    ((d >> 16) & 0x7fff) as usize + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize
                );
                if d & EXC != 0 {
                    return Err("invalid distance code");
                }
            } else if (bc & 0xff) < 28 + 11 {
                refill!();
            }
            let saved = bb;
            consume!(d);
            let dst = (d >> 16) as usize + extra_fast(saved, d);
            if dst > o {
                return Err("distance too far back");
            }
            let end = o + len;
            e = lit[(bb & LM) as usize];
            refill!();
            let mut s = o - dst;
            let mut t = o;
            if dst >= PW {
                macro_rules! w5 {
                    () => {
                        let v = rdw_u16!(out, s);
                        wrw_u16!(out, t, v);
                        let v = rdw_u16!(out, s + PW);
                        wrw_u16!(out, t + PW, v);
                        let v = rdw_u16!(out, s + 2 * PW);
                        wrw_u16!(out, t + 2 * PW, v);
                        let v = rdw_u16!(out, s + 3 * PW);
                        wrw_u16!(out, t + 3 * PW, v);
                        let v = rdw_u16!(out, s + 4 * PW);
                        wrw_u16!(out, t + 4 * PW, v);
                        s += 5 * PW;
                        t += 5 * PW;
                    };
                }
                w5!();
                while t < end {
                    w5!();
                }
            } else if dst == 1 {
                let v = [get!(out, s); 4];
                wrw_u16!(out, t, v);
                wrw_u16!(out, t + PW, v);
                wrw_u16!(out, t + 2 * PW, v);
                wrw_u16!(out, t + 3 * PW, v);
                t += 4 * PW;
                while t < end {
                    wrw_u16!(out, t, v);
                    t += PW;
                }
            } else {
                while t < end {
                    put!(out, t, get!(out, s));
                    s += 1;
                    t += 1;
                }
            }
            o = end;
            continue 'fast;
        };
        bc &= 0xff;
        if ended {
            b.pos = pos;
            b.bb = bb;
            b.bc = bc;
            *o_ref = o;
            *base_ref = base;
            *slides_ref = slides;
            return Ok(());
        }

        // ---- checked slow loop ----
        let limit = RING_LEN - SLACK;
        loop {
            if o + 258 > limit {
                slide!();
            }
            if bc < 56 {
                let w = inp.get(pos..pos + 8).ok_or("input overrun")?;
                bb |= u64::from_le_bytes(w.try_into().unwrap()) << bc;
                pos += (7 - ((bc >> 3) & 7)) as usize;
                bc |= 56;
            }
            let mut e = lit[(bb & LM) as usize];
            if e & SUB != 0 {
                bb >>= e & 0x3f;
                bc -= e & 0xff;
                e = lit
                    [((e >> 16) & 0x7fff) as usize + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize];
            }
            if e & LIT != 0 {
                bb >>= e & 0x3f;
                bc -= e & 0xff;
                out[o] = ((e >> 16) & 0xff) as u16;
                o += 1;
                continue;
            }
            if e & EXC != 0 {
                if e & EOB != 0 {
                    bb >>= e & 0x3f;
                    bc -= e & 0xff;
                    break;
                }
                return Err("invalid literal/length code");
            }
            let saved = bb;
            bb >>= e & 0x3f;
            bc -= e & 0xff;
            let len = (e >> 16) as usize + extra(saved, e);
            let mut d = dist[(bb & DM) as usize];
            if d & SUB != 0 {
                bb >>= d & 0x3f;
                bc -= d & 0xff;
                d = dist
                    [((d >> 16) & 0x7fff) as usize + (bb & ((1 << ((d >> 8) & 0xf)) - 1)) as usize];
            }
            if d & EXC != 0 {
                return Err("invalid distance code");
            }
            let saved = bb;
            bb >>= d & 0x3f;
            bc -= d & 0xff;
            let dst = (d >> 16) as usize + extra(saved, d);
            if dst > o {
                return Err("distance too far back");
            }
            for t in o..o + len {
                out[t] = out[t - dst];
            }
            o += len;
        }
        b.pos = pos;
        b.bb = bb;
        b.bc = bc;
        *o_ref = o;
        *base_ref = base;
        *slides_ref = slides;
        Ok(())
    }
}
