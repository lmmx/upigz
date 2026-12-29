//! Screen possible dynamic headers for the fresh-output finder.
//! Same candidates, in the same order, as lut_find_block_nibble. Search
//! intervals here are whole bytes, but the header can start on any bit.

use upigz_integration_candidate::fast_bce::Decoder;

/// Bit i is one if bits starting at i might describe a non-final
/// dynamic block. The low three bits must equal 0b100 (BFINAL is bit 0).
/// HLIT and HDIST must be <= 29, so forbid four high ones in either.
#[inline]
fn mask(w: u32) -> u8 {
    let dynamic = !(w | (w >> 1)) & (w >> 2);
    let high = w & (w >> 1) & (w >> 2) & (w >> 3);
    (dynamic & !((high >> 4) | (high >> 9))) as u8
}

// Three 3-bit lengths occupy nine bits. Express Kraft's sum in units
// of 1/128. Zero means absent. A complete precode uses exactly 128.
// Even 19 one-bit lengths total just 1216, which fits in a u16.
const TRIPLE: [u16; 512] = {
    let mut t = [0; 512];
    let mut i = 0;
    while i < t.len() {
        let mut j = 0;
        while j < 9 {
            let len = (i >> j) & 7;
            if len != 0 {
                t[i] += 128 >> len;
            }
            j += 3;
        }
        i += 1;
    }
    t
};

#[inline]
fn complete(lengths: u64, count: u32) -> bool {
    let lengths = lengths & ((1 << (3 * count)) - 1);
    let group = |shift: u32| TRIPLE[((lengths >> shift) & 511) as usize];
    group(0) + group(9) + group(18) + group(27) + group(36) + group(45) + group(54) == 128
}

/// Caller supplies a padded input (at least 16 bytes after its logical
/// end) and a half-open interval within the input, both ends on whole
/// bytes. The interval bounds candidate starts, not header lookahead.
pub(super) fn dynamic(dec: &mut Decoder, inp: &[u8], from: u64, to: u64) -> Option<u64> {
    debug_assert_eq!((from | to) & 7, 0);
    // At most 7 + 17 + 3*19 = 81 bits from p. As with the original
    // filter, the 16 bytes of required decoder padding cover both loads.
    for p in (from / 8) as usize..(to / 8) as usize {
        let w = u32::from_le_bytes(inp[p..p + 4].try_into().unwrap());
        let mut bits = mask(w);
        while bits != 0 {
            let bit = bits.trailing_zeros();
            bits &= bits - 1;
            let n = ((w >> (13 + bit)) & 15) + 4;
            let q = p + ((17 + bit) / 8) as usize;
            let lengths = u64::from_le_bytes(inp[q..q + 8].try_into().unwrap()) >> ((17 + bit) % 8);
            if complete(lengths, n) {
                let pos = p as u64 * 8 + u64::from(bit);
                if dec.header_ok(inp, pos) {
                    return Some(pos);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use upigz_integration_candidate::lut_finder::{global_lut16_nib, lut_find_block_nibble};

    #[test]
    fn every_header_mask() {
        // All 13 bits at every offset, including mutually overlapping starts.
        for w in 0u32..1 << 20 {
            let mut want = 0;
            for k in 0..8 {
                let v = w >> k;
                if v & 7 == 4 && (v >> 3) & 31 <= 29 && (v >> 8) & 31 <= 29 {
                    want |= 1 << k;
                }
            }
            assert_eq!(mask(w), want);
        }
    }

    #[test]
    fn groups_and_unused_lengths() {
        for (i, &v) in TRIPLE.iter().enumerate() {
            let len = |j| (i >> j) & 7usize;
            let want = [0usize, 3, 6]
                .into_iter()
                .map(len)
                .filter(|&n| n != 0)
                .map(|n| 1u16 << (7 - n))
                .sum::<u16>();
            assert_eq!(want, v);
        }
        let mut x = 4137u64;
        for count in 4..=19 {
            for _ in 0..4096 {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                let mut free = 128;
                for i in 0..count {
                    let len = (x >> (3 * i)) & 7;
                    if len != 0 {
                        free -= 128 >> len;
                    }
                }
                assert_eq!(complete(x, count), free == 0);
            }
        }
    }

    #[test]
    fn truncated_and_malformed_searches_with_mixed_fallbacks() {
        // Simulate a stretch beginning part way through a byte.
        // The following search intervals are still whole bytes.
        let mut x = 0x8173523u64;
        let mut raw = vec![0; 8192];
        for v in &mut raw {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            *v = x as u8;
        }
        for i in (64..raw.len() - 12).step_by(303) {
            // Two valid stored headers and a fixed one in otherwise
            // arbitrary data. Some intervals contain no headers at all.
            raw[i..i + 12].copy_from_slice(&[0, 0, 0, 255, 255, 0, 0, 0, 255, 255, 3, 0]);
        }
        for (n, step) in [(15, 2), (65, 5), (1035, 41), (8192, 511)] {
            let input = crate::pad_input(&raw[..n]);
            for cut in [None, Some(0), Some(1), Some(63), Some(1024)] {
                for end in [n - 1, n] {
                    assert_eq!(
                        starts::<true>(&input, end, n, step, cut),
                        starts::<false>(&input, end, n, step, cut)
                    );
                }
            }
        }
    }

    fn starts<const FRESH: bool>(
        input: &[u8],
        end: usize,
        body_end: usize,
        step: usize,
        cut: Option<usize>,
    ) -> Vec<u64> {
        crate::finder::Searches::new(input, 5, end, body_end, step, cut).find_chunks::<FRESH>(1)
    }

    // HCLEN=19. Precode 0 has length 1, 15 and either 1 or 16 have
    // length 2. In the bad header a repeat precedes any code length.
    fn header(offset: usize, valid: bool) -> Vec<u8> {
        let mut data = vec![0u8; 44];
        let mut at = offset;
        let mut put = |value: u32, width: usize| {
            for i in 0..width {
                data[at / 8] |= (((value >> i) & 1) as u8) << (at % 8);
                at += 1;
            }
        };
        put(4, 3);
        put(0, 5);
        put(1, 5);
        put(15, 4);
        for i in 0..19 {
            let len = match i {
                3 => 1,
                18 => 2,
                17 if valid => 2,
                0 if !valid => 2,
                _ => 0,
            };
            put(len, 3);
        }
        if valid {
            // Literal 0, end of block and both distances have length 1.
            put(1, 2);
            for _ in 1..256 {
                put(0, 1);
            }
            for _ in 0..3 {
                put(1, 2);
            }
        } else {
            put(3, 2);
            put(0, 2);
        }
        data
    }

    #[test]
    fn maximum_precode_and_stored_priority() {
        const STEP: usize = 131_072;
        let bit = |n: usize| ((STEP + n) * 8) as u64;
        for offset in [6, 7] {
            let valid = header(offset, true);
            let bad = header(offset, false);
            let mut dec = Decoder::default();
            assert!(dec.header_ok(&crate::pad_input(&valid), offset as u64));
            assert!(!dec.header_ok(&crate::pad_input(&bad), offset as u64));
            for stored in [65_548, 65_549] {
                let mut raw = vec![0xff; 2 * STEP];
                for (at, bytes) in [(16, &bad), (70_000, &valid), (85_000, &valid)] {
                    raw[STEP + at..STEP + at + bytes.len()].copy_from_slice(bytes);
                }
                raw[STEP + stored..STEP + stored + 12]
                    .copy_from_slice(&[0, 0, 0, 255, 255, 0, 0, 0, 255, 255, 3, 0]);
                let input = crate::pad_input(&raw);
                for cut in [
                    None,
                    Some(0),
                    Some(1),
                    Some(65_536),
                    Some(69_999),
                    Some(70_000),
                    Some(70_001),
                    Some(STEP + 1),
                ] {
                    let old = starts::<false>(&input, raw.len(), raw.len(), STEP, cut);
                    let new = starts::<true>(&input, raw.len(), raw.len(), STEP, cut);
                    assert_eq!(new, old);
                    let near = cut.is_some_and(|n| n <= 70_000 && stored < n + 65_548);
                    let want = if near {
                        bit(stored)
                    } else {
                        bit(70_000) + offset as u64
                    };
                    assert_eq!(new, [5, want, u64::MAX], "{cut:?} stored={stored}");
                }
            }
            // Last complete search byte with exactly 16 bytes of
            // lookahead. Padding is not required to contain zeros.
            for fill in [0, 0xa5] {
                let mut tail = [fill; 17];
                tail[..3].copy_from_slice(&valid[..3]);
                assert_eq!(
                    dynamic(&mut dec, &tail, 0, 8),
                    lut_find_block_nibble(global_lut16_nib(), &mut dec, &tail, 0, 8)
                );
            }
        }
    }

    #[test]
    fn same_first_dynamic_start_at_every_offset() {
        // Insert a real non-final dynamic header with unrelated leading
        // and trailing data. Cover end-of-range and padding explicitly.
        let mut x = 9817u64;
        let mut byte = || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x as u8
        };
        let text: Vec<u8> = (0..90_000).map(|_| b'a' + (byte() % 24)).collect();
        let dynamic_block = miniz_oxide::deflate::compress_to_vec(&text, 6);
        assert_eq!(dynamic_block[0] & 7, 4);
        let mut old = Decoder::default();
        let mut new = Decoder::default();
        for bit in 0..8 {
            let mut raw: Vec<u8> = (0..157).map(|_| byte()).collect();
            let first = raw.len();
            let mut carry = 0;
            for &b in &dynamic_block {
                let pair = (u16::from(b) << bit) | carry;
                raw.push(pair as u8);
                carry = pair >> 8;
            }
            raw.push(carry as u8);
            let padded = crate::pad_input(&raw);
            assert_eq!(
                dynamic(&mut new, &padded, first as u64 * 8, first as u64 * 8 + 8),
                Some(first as u64 * 8 + bit)
            );
            for (start, end) in [
                (0, 0),
                (0, first),
                (0, first + 1),
                (first, first + 1),
                (first + 1, raw.len()),
                (raw.len() - 1, raw.len()),
            ] {
                let (a, b) = (start as u64 * 8, end as u64 * 8);
                assert_eq!(
                    dynamic(&mut new, &padded, a, b),
                    lut_find_block_nibble(global_lut16_nib(), &mut old, &padded, a, b)
                );
            }
        }
    }
}
