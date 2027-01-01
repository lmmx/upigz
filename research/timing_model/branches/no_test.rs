//! The probe: pass 1 with no literal-or-match branch. make.py adds this to a copy of tokens.rs. Closed, and never in src/.

const AT: usize = 4096; // the distance table's place, and the flag in a length's entry that picks it
const N: usize = 1024;
const ROUNDS: usize = 384;

/// Literals into the symbolic window, 16 at a time
#[inline(always)]
fn place(buf: &mut [u16], o: usize, from: &[u8; N + 32], at: usize, n: usize) {
    let mut j = 0;
    loop {
        let s: &[u8; 16] = from[at + j..at + j + 16].try_into().unwrap();
        let d: &mut [u16; 16] = (&mut buf[o + j..o + j + 16]).try_into().unwrap();
        for (d, &s) in d.iter_mut().zip(s) { *d = s as u16; }
        j += 16;
        if j >= n { break; }
    }
}

impl TokenDecoder {
    #[inline(never)]
    fn join(&mut self) {
        for (d, &e) in self.both[..LIT_ENOUGH].iter_mut().zip(&self.lit[..]) {
            *d = e | if e & (LIT | EXC) == 0 { AT as u32 } else { 0 };
        }
        let (main, sub) = self.both[AT..].split_at_mut(2048);
        for c in main.chunks_exact_mut(256) { c.copy_from_slice(&self.dist[..256]); }
        sub[..DIST_ENOUGH - 256].copy_from_slice(&self.dist[256..]);
    }

    #[inline(never)]
    fn body_even(&self, b: &mut Bits<'_>, tok: &mut TokenStream, ring: &mut RingLinear, mut run: u32) -> Result<u32, Err> {
        let t: &[u32; 8192] = &self.both;
        let inp = b.inp;
        let (mut pos, mut bb, mut bc) = (b.pos, b.bb, b.bc);
        let in_end = inp.len().saturating_sub(8);
        let mut o = ring.o;
        let mut retired = ring.total_out - (o - WINDOW);
        let buf = &mut ring.buf;
        let mut lits = [0u8; N + 32];
        let mut cmds = [0u32; N];
        let (mut base, mut len) = (0u32, 0u32);
        let mut before = run as usize; // of `run`, those from before this body
        loop {
            let (mut nl, mut nc) = (0usize, 0usize);
            let mut ended = false;
            macro_rules! symbol { () => {{
                let mut e = t[((bb as u32 & 2047) | base) as usize];
                if e & EXC != 0 {
                    if e & SUB == 0 {
                        if e & EOB != 0 { bb = bb.wrapping_shr(e); bc = bc.wrapping_sub(e); ended = true; break; }
                        return Err("invalid code");
                    }
                    let (w, at) = if base == 0 { (LB, 0) } else { (DB, AT + 2048 - 256) };
                    bb >>= w; bc = bc.wrapping_sub(w);
                    e = t[(at + ((e >> 16) & 0x7fff) as usize + (bb & ((1 << ((e >> 8) & 0xf)) - 1)) as usize) & 8191];
                    if base == 0 && e & (LIT | EXC) == 0 { e |= AT as u32; }
                    if e & EXC != 0 {
                        if e & EOB != 0 { bb = bb.wrapping_shr(e); bc = bc.wrapping_sub(e); ended = true; break; }
                        return Err("invalid code");
                    }
                }
                let v = ((e >> 16) & 0x7fff) + extra_fast(bb, e & !(AT as u32)) as u32;
                bb = bb.wrapping_shr(e);
                bc = bc.wrapping_sub(e);
                let (is_lit, is_dist) = (e >> 31, base >> 12);
                lits[nl & (N - 1)] = v as u8;
                nl += is_lit as usize;
                if (run & is_dist.wrapping_neg()) > MAX_LIT_RUN {
                    cmds[nc & (N - 1)] = LIT_ONLY_TAG | run;
                    nc += 1;
                    run = 0;
                }
                cmds[nc & (N - 1)] = (run << 23) | len | v.wrapping_sub(1);
                nc += is_dist as usize;
                run = (run + is_lit) & is_dist.wrapping_sub(1);
                len = v.wrapping_sub(3) << 15;
                base = e & AT as u32;
            }}; }
            for _ in 0..ROUNDS {
                if pos > in_end { return Err("input overrun"); }
                let w: [u8; 8] = inp[pos..pos + 8].try_into().unwrap();
                bb |= u64::from_le_bytes(w).wrapping_shl(bc);
                pos += (7 - ((bc >> 3) & 7)) as usize;
                bc |= 56;
                symbol!();
                symbol!();
            }
            // The commands and literals of this batch, into the symbolic window
            let mut at = 0usize;
            for &c in &cmds[..nc] {
                let only = c >> 23 == 511;
                let n = if only { c & MAX_LIT_ONLY } else { c >> 23 } as usize - before;
                before = 0;
                if o + n >= REWIND_AT { retired += o - WINDOW; buf.copy_within(o - WINDOW..o, 0); o = WINDOW; }
                place(buf, o, &lits, at, n);
                at += n; o += n;
                if !only {
                    let (len, dst) = (((c >> 15) & 255) as usize + 3, (c & 0x7fff) as usize + 1);
                    if o >= REWIND_AT { retired += o - WINDOW; buf.copy_within(o - WINDOW..o, 0); o = WINDOW; }
                    super::replay::copy_groups::<u16, 16>(buf, o, len, dst);
                    o += len;
                }
            }
            if o >= REWIND_AT - N { retired += o - WINDOW; buf.copy_within(o - WINDOW..o, 0); o = WINDOW; }
            if at < nl { place(buf, o, &lits, at, nl - at); o += nl - at; before += nl - at; }
            tok.lits.try_reserve(nl).map_err(|_| OOM)?;
            tok.lits.extend_from_slice(&lits[..nl]);
            tok.cmds.try_reserve(nc).map_err(|_| OOM)?;
            tok.cmds.extend_from_slice(&cmds[..nc]);
            if ended { break; }
        }
        ring.o = o;
        ring.total_out = retired + (o - WINDOW);
        b.pos = pos; b.bb = bb; b.bc = bc & 0xff;
        Ok(run)
    }
}
