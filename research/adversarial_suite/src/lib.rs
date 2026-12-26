//! Standalone adversarial differential & counterexample suite for `upigz`.
//!
//! Includes verbatim copies of the unmodified control modules (`src/fast.rs`, `src/spec.rs`,
//! `src/par.rs`) so Wave 2 survivors can be checked against the exact same deterministic
//! adversarial DEFLATE/gzip corpus without depending on `csrc/isal_shim.c`.

#[path = "control/fast.rs"]
pub mod fast;
#[path = "control/par.rs"]
pub mod par;
#[path = "control/spec.rs"]
pub mod spec;

pub mod bitwriter;
pub mod suite;
pub mod zcat_probe;

pub const IN_PAD: usize = 16;
pub const WINDOW: usize = 32768;

/// Pad compressed bytes with trailing zero bytes so fast 64-bit refills stay in bounds.
pub fn pad_input(bytes: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(bytes.len() + IN_PAD);
    v.extend_from_slice(bytes);
    v.resize(bytes.len() + IN_PAD, 0);
    v
}

/// Minimal gzip header parser matching `src/main.rs::gz_body` (unchecked header bounds)
/// plus a safe bounds-checked variant for adversarial header tests.
pub fn gz_body_checked(f: &[u8], at: usize) -> Result<usize, &'static str> {
    if at + 10 > f.len() {
        return Err("truncated gzip header");
    }
    if f[at] != 0x1f || f[at + 1] != 0x8b {
        return Err("bad gzip magic");
    }
    if f[at + 2] != 8 {
        return Err("unsupported compression method");
    }
    let flg = f[at + 3];
    if flg & 0xe0 != 0 {
        return Err("reserved gzip header flags set");
    }
    let mut p = at + 10;
    if flg & 4 != 0 {
        if p + 2 > f.len() {
            return Err("truncated FEXTRA length");
        }
        let xlen = u16::from_le_bytes([f[p], f[p + 1]]) as usize;
        p += 2;
        if p + xlen > f.len() {
            return Err("truncated FEXTRA payload");
        }
        p += xlen;
    }
    for bit in [8u8, 16] {
        if flg & bit != 0 {
            let start = p;
            while p < f.len() && f[p] != 0 {
                p += 1;
            }
            if p >= f.len() {
                return Err("unterminated gzip header string");
            }
            let _ = start;
            p += 1;
        }
    }
    if flg & 2 != 0 {
        if p + 2 > f.len() {
            return Err("truncated FHCRC");
        }
        let want = u16::from_le_bytes([f[p], f[p + 1]]);
        let mut h = crc32fast::Hasher::new();
        h.update(&f[at..p]);
        let got = (h.finalize() & 0xffff) as u16;
        if want != got {
            return Err("FHCRC mismatch");
        }
        p += 2;
    }
    Ok(p)
}
