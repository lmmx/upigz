use crate::fast::{Decoder, Err};

pub const WINDOW: usize = 32768;
pub const IN_PAD: usize = 64;

pub struct GzMember {
    pub data: Vec<u8>, // full gzip bytes with IN_PAD trailing zero bytes
    pub body: usize,
    pub body_end: usize,
    pub raw_len_mod32: u32,
}

pub fn load_gz(path: &str) -> Result<GzMember, String> {
    let mut data = std::fs::read(path).map_err(|e| format!("read {path}: {e}"))?;
    if data.len() < 18 || data[0] != 0x1f || data[1] != 0x8b || data[2] != 8 {
        return Err(format!("not a valid gzip file: {path}"));
    }
    let flg = data[3];
    let mut p = 10usize;
    if flg & 4 != 0 {
        let xlen = u16::from_le_bytes([data[p], data[p + 1]]) as usize;
        p += 2 + xlen;
    }
    for bit in [8u8, 16] {
        if flg & bit != 0 {
            while data[p] != 0 {
                p += 1;
            }
            p += 1;
        }
    }
    if flg & 2 != 0 {
        p += 2;
    }
    let body_end = data.len() - 8;
    let raw_len_mod32 = u32::from_le_bytes(data[data.len() - 4..].try_into().unwrap());
    data.resize(data.len() + IN_PAD, 0);
    Ok(GzMember {
        data,
        body: p,
        body_end,
        raw_len_mod32,
    })
}

/// Cheap prefilter matching `src/par.rs`.
#[inline(always)]
pub fn precheck(inp: &[u8], bitpos: u64) -> bool {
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

#[derive(Default, Clone, Copy)]
pub struct FinderStats {
    pub ranges_searched: usize,
    pub candidates_found: usize,
    pub bits_scanned: u64,
    pub precheck_passes: u64,
    pub header_ok_calls: u64,
    pub header_ok_passes: u64,
    pub false_positives: usize,
    pub skipped_after_fp: usize,
}

#[derive(Clone, Copy)]
pub struct ChunkRange {
    pub start: u64,
    pub end: u64,
    pub finished: bool,
    pub raw_start: usize,
    pub raw_len: usize,
}

/// Find candidate block starts and chain them using `fast::Decoder::run::<u8>` over the real
/// output so every returned `ChunkRange` has a certified true start, end, and known raw window
/// offset `raw_start`. False positives are counted and skipped by extending the preceding chunk.
pub fn find_and_chain(
    gz: &GzMember,
    chunk_bytes: usize,
) -> Result<(Vec<ChunkRange>, FinderStats), Err> {
    let mut dec = Decoder::default();
    let mut fstats = FinderStats::default();
    let n0 = ((gz.body_end - gz.body) + chunk_bytes - 1) / chunk_bytes;
    let mut cands: Vec<u64> = Vec::with_capacity(n0 + 1);
    cands.push(gz.body as u64 * 8);

    for k in 1..n0 {
        fstats.ranges_searched += 1;
        let from = (gz.body + k * chunk_bytes) as u64 * 8;
        let to = ((gz.body + (k + 1) * chunk_bytes).min(gz.body_end)) as u64 * 8;
        let mut b = from;
        while b < to {
            fstats.bits_scanned += 1;
            if precheck(&gz.data, b) {
                fstats.precheck_passes += 1;
                fstats.header_ok_calls += 1;
                if dec.header_ok(&gz.data, b) {
                    fstats.header_ok_passes += 1;
                    fstats.candidates_found += 1;
                    cands.push(b);
                    break;
                }
            }
            b += 1;
        }
    }
    cands.push(u64::MAX);

    let mut out_u8: Vec<u8> = Vec::new();
    let mut raw_pos = 0usize;
    let mut chunks = Vec::with_capacity(cands.len() - 1);
    let mut cur_start = cands[0];
    let mut next_idx = 1usize;

    while next_idx < cands.len() {
        let stop = cands[next_idx];
        let o0 = raw_pos;
        if out_u8.len() < o0 + (1 << 20) + 16 {
            out_u8.resize(o0 + (1 << 20) + 16, 0);
        }
        let r = dec.run::<u8>(&gz.data, cur_start, &mut out_u8, o0, stop)?;
        let chunk_len = r.o - o0;
        if r.finished {
            chunks.push(ChunkRange {
                start: cur_start,
                end: r.end_bitpos,
                finished: true,
                raw_start: o0,
                raw_len: chunk_len,
            });
            break;
        }
        if r.end_bitpos == stop {
            chunks.push(ChunkRange {
                start: cur_start,
                end: r.end_bitpos,
                finished: false,
                raw_start: o0,
                raw_len: chunk_len,
            });
            raw_pos = r.o;
            cur_start = stop;
            next_idx += 1;
        } else {
            // `stop` was a finder false positive; extend this chunk past all candidates <= end_bitpos
            fstats.false_positives += 1;
            let mut j = next_idx + 1;
            while j < cands.len() && cands[j] <= r.end_bitpos {
                fstats.skipped_after_fp += 1;
                j += 1;
            }
            // Re-run cleanly from cur_start to cands[j] so ChunkRange is exact
            // (advance raw_pos only when chunk commits)
            next_idx = j;
            if next_idx >= cands.len() {
                break;
            }
        }
    }

    Ok((chunks, fstats))
}
