//! Thin adapters letting the imported 545-check adversarial suite verify our hardened
//! `m1_lin` (end-to-end parallel), `fast::Decoder`, `RingLinear <= 192 KiB`, and `M3c`.

use crate::bitwriter::{wrap_gzip, GzipOpts};
use crate::fast::Err;
use crate::m1_lin;
use crate::m3c::{compute_phi_jump_bucket_batch, CheckpointedTokens, CkTokenDecoder, JumpScratch};
use crate::tokens::{replay_u8_fast, RingLinear, TokenDecoder, WINDOW};

pub mod par {
    use super::*;

    pub struct Chunk {
        pub bytes: Vec<u8>,
        pub len: usize,
    }

    pub struct Stats {
        pub chunks: usize,
    }

    pub use crate::gzip::find_block;

    /// Wraps raw DEFLATE into a valid gzip stream and delegates straight to `m1_lin::decode_fresh`
    /// so every `short_chunk` and `finder_fp` check exercises the real parallel pipeline.
    pub fn decompress(
        padded: &[u8],
        body: usize,
        body_end: usize,
        threads: usize,
        chunk_bytes: usize,
        pool: &mut Vec<Chunk>,
    ) -> Result<Stats, Err> {
        let deflate = &padded[body..body_end];
        // Note: decode_fresh verifies CRC-32 and ISIZE; compute reference via miniz_oxide
        // ONLY to construct a valid gzip wrapper for the test harness (if deflate is valid).
        // If deflate is malformed, wrap with dummy trailer so decode_fresh rejects the body.
        let raw_ref = miniz_oxide::inflate::decompress_to_vec(deflate).unwrap_or_default();
        let gz = wrap_gzip(deflate, &raw_ref, &GzipOpts::default());
        let (bytes, st) = m1_lin::decode_fresh(&gz, threads, chunk_bytes)?;
        let len = bytes.len();
        // Also cross-check streaming mode on every adversarial test!
        let mut s_out = Vec::new();
        m1_lin::decode_stream(&gz, threads, chunk_bytes, &mut s_out)?;
        if s_out != bytes {
            return Err("decode_stream diverged from decode_fresh");
        }
        pool.clear();
        pool.push(Chunk { bytes, len });
        Ok(Stats {
            chunks: st.chunks_total,
        })
    }
}

pub mod spec {
    use super::*;

    pub struct SpecOut {
        pub out: Vec<u16>,
        pub end_bitpos: u64,
        pub finished: bool,
    }

    /// Tests `RingLinear <= 192 KiB` AND exact slot-for-slot agreement with `M3c`
    /// (`run_tokens_only_ck::<12>` + `compute_phi_jump_bucket_batch`) AND `replay_u8_fast`.
    #[derive(Default)]
    pub struct Spec {
        td: TokenDecoder,
        ring: RingLinear,
        ck_dec: CkTokenDecoder,
        ct: CheckpointedTokens,
        sc: JumpScratch,
    }

    impl Spec {
        pub fn run(
            &mut self,
            padded: &[u8],
            bitpos: u64,
            _max_out: usize,
            stop_bitpos: u64,
        ) -> Result<SpecOut, Err> {
            let mut phi_lin = [0u16; WINDOW];
            let o = self
                .td
                .run_linring(padded, bitpos, stop_bitpos, &mut self.ring, &mut phi_lin)?;

            // Cross-check M3c slot-for-slot on the exact same input.
            let mut phi_m3c = [0u16; WINDOW];
            self.ck_dec
                .run_tokens_only_ck::<12>(padded, bitpos, stop_bitpos, &mut self.ct)?;
            compute_phi_jump_bucket_batch(&self.ct, &mut self.sc, &mut phi_m3c)?;
            if phi_lin != phi_m3c {
                return Err("M3c Phi_k mismatch vs RingLinear");
            }
            if self.ct.tok.out_len != o.out_len
                || self.ct.tok.end_bitpos != o.end_bitpos
                || self.ct.tok.finished != o.finished
            {
                return Err("M3c metadata mismatch vs RingLinear");
            }

            // Use fast::run::<u16> for full output vector when checking all positions
            // (not just the last 32 KiB) in overlap_boundary tests.
            let mut fd = crate::fast::Decoder::default();
            let mut full: Vec<u16> = (0..WINDOW as u16).map(|i| 256 + i).collect();
            let fo = fd.run::<u16>(padded, bitpos, &mut full, WINDOW, stop_bitpos)?;
            if fo.o - WINDOW != o.out_len || fo.end_bitpos != o.end_bitpos || fo.finished != o.finished
            {
                return Err("RingLinear metadata mismatch vs fast::run::<u16>");
            }
            if full[fo.o - WINDOW..fo.o] != phi_lin {
                return Err("RingLinear Phi_k mismatch vs fast::run::<u16>");
            }

            // Also verify replay_u8_fast matches full resolved output if valid window exists.
            let mut dummy_win = [0u8; WINDOW];
            for (i, w) in dummy_win.iter_mut().enumerate() {
                *w = (i & 0xFF) as u8;
            }
            let mut rep_out = vec![0u8; WINDOW + self.ct.tok.out_len];
            if replay_u8_fast(&self.ct.tok, &dummy_win, &mut rep_out).is_ok() {
                let mut ref_out = Vec::with_capacity(self.ct.tok.out_len);
                for &v in &full[WINDOW..fo.o] {
                    ref_out.push(if v < 256 {
                        v as u8
                    } else {
                        dummy_win[(v - 256) as usize]
                    });
                }
                if rep_out[WINDOW..WINDOW + self.ct.tok.out_len] != ref_out[..] {
                    return Err("replay_u8_fast mismatch vs resolved fast::run::<u16>");
                }
            }

            Ok(SpecOut {
                out: full[..fo.o].to_vec(),
                end_bitpos: fo.end_bitpos,
                finished: fo.finished,
            })
        }
    }
}
