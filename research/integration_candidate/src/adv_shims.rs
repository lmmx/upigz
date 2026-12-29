//! Unified adversarial shim testing ALL 5 arms (`m3a_lin_composed`, `m1_lin_composed`,
//! `m0_branchless_composed`, `m3a_lin_base`, `m0_master`) end-to-end in BOTH `fresh` and
//! `stream` modes on every check in the 545-check adversarial suite.

use crate::bitwriter::{wrap_gzip, GzipOpts};
use crate::fast_bce::{self, Err};
use crate::m0_e2e::{self, M0StreamScratch, ResolveMode};
use crate::m1::gzip;
use crate::m1::m1_lin;
use crate::m1::tokens::{RingLinear, TokenDecoder, WINDOW};
use crate::m3a::{self, M3aStreamScratch, RewindSize};

pub mod par {
    use super::*;

    pub struct Chunk {
        pub bytes: Vec<u8>,
        pub len: usize,
    }

    pub struct Stats {
        pub chunks: usize,
    }

    pub fn find_block(
        dec: &mut fast_bce::Decoder,
        inp: &[u8],
        from: u64,
        to: u64,
    ) -> Option<u64> {
        let lut = crate::lut_finder::global_lut16_nib();
        crate::lut_finder::find_block_nibble_with_stored_fallback(lut, dec, inp, from, to, inp.len())
    }

    pub fn decompress(
        padded: &[u8],
        body: usize,
        body_end: usize,
        threads: usize,
        chunk_bytes: usize,
        pool: &mut Vec<Chunk>,
    ) -> Result<Stats, Err> {
        let deflate = &padded[body..body_end];
        let raw_ref = miniz_oxide::inflate::decompress_to_vec(deflate).unwrap_or_default();
        let gz = wrap_gzip(deflate, &raw_ref, &GzipOpts::default());
        let gz_pad = m3a::finder::pad_input(&gz);
        let cap = (threads.max(1) + 2).max(2);

        // 1. m3a_lin_composed (R192K + fast_bce + replay_bce + build_opt + lut16_nib + stripe-CRC)
        let (m3c_bytes, st) = m3a::decode_fresh_padded_composed_stats(
            &gz_pad,
            gz.len(),
            threads,
            chunk_bytes,
            RewindSize::R192K,
        )?;
        let mut m3c_s = Vec::new();
        let mut m3c_sc = M3aStreamScratch::default();
        m3a::decode_stream_padded_composed_with_scratch(
            &gz_pad,
            gz.len(),
            threads,
            chunk_bytes,
            cap,
            RewindSize::R192K,
            &mut m3c_s,
            &mut m3c_sc,
        )?;
        if m3c_s != m3c_bytes {
            return Err("m3a_lin_composed stream diverged from fresh");
        }

        // 2. m3a_lin_base (uncomposed W2 M3a-lin ablation baseline)
        let (m3b_bytes, _) = m3a::decode_fresh_padded_stats(
            &gz_pad,
            gz.len(),
            threads,
            chunk_bytes,
            RewindSize::R192K,
        )?;
        if m3b_bytes != m3c_bytes {
            return Err("m3a_lin_base fresh diverged from m3a_lin_composed");
        }
        let mut m3b_s = Vec::new();
        let mut m3b_sc = M3aStreamScratch::default();
        m3a::decode_stream_padded_with_scratch(
            &gz_pad,
            gz.len(),
            threads,
            chunk_bytes,
            cap,
            RewindSize::R192K,
            &mut m3b_s,
            &mut m3b_sc,
        )?;
        if m3b_s != m3c_bytes {
            return Err("m3a_lin_base stream diverged from fresh");
        }

        // 3. m1_lin_composed (R192K + fast_bce + build_opt + lut16_nib + stripe-CRC + StreamScratch)
        let (m1_bytes, _) =
            m1_lin::decode_fresh_padded(&gz_pad, gz.len(), threads, chunk_bytes)?;
        if m1_bytes != m3c_bytes {
            return Err("m1_lin_composed fresh diverged from m3a_lin_composed");
        }
        let mut m1_s = Vec::new();
        let mut m1_sc = m1_lin::StreamScratch::default();
        m1_lin::decode_stream_padded_with_scratch(
            &gz_pad,
            gz.len(),
            threads,
            chunk_bytes,
            cap,
            &mut m1_s,
            &mut m1_sc,
        )?;
        if m1_s != m3c_bytes {
            return Err("m1_lin_composed stream diverged from fresh");
        }

        // 4. m0_branchless_composed (u16 + fast_bce + build_opt + lut16_nib + fastskip + stripe-CRC)
        let (m0c_bytes, _) = m0_e2e::decode_fresh_padded(
            &gz_pad,
            gz.len(),
            threads,
            chunk_bytes,
            ResolveMode::BranchlessComposed,
        )?;
        if m0c_bytes != m3c_bytes {
            return Err("m0_branchless_composed fresh diverged from m3a_lin_composed");
        }
        let mut m0c_s = Vec::new();
        let mut m0c_sc = M0StreamScratch::default();
        m0_e2e::decode_stream_padded(
            &gz_pad,
            gz.len(),
            threads,
            chunk_bytes,
            cap,
            ResolveMode::BranchlessComposed,
            &mut m0c_s,
            &mut m0c_sc,
        )?;
        if m0c_s != m3c_bytes {
            return Err("m0_branchless_composed stream diverged from fresh");
        }

        // 5. m0_master (unmodified control semantics reference)
        let (m0m_bytes, _) = m0_e2e::decode_fresh_padded(
            &gz_pad,
            gz.len(),
            threads,
            chunk_bytes,
            ResolveMode::MasterHardBranch,
        )?;
        if m0m_bytes != m3c_bytes {
            return Err("m0_master fresh diverged from m3a_lin_composed");
        }
        let mut m0m_s = Vec::new();
        let mut m0m_sc = M0StreamScratch::default();
        m0_e2e::decode_stream_padded(
            &gz_pad,
            gz.len(),
            threads,
            chunk_bytes,
            cap,
            ResolveMode::MasterHardBranch,
            &mut m0m_s,
            &mut m0m_sc,
        )?;
        if m0m_s != m3c_bytes {
            return Err("m0_master stream diverged from fresh");
        }

        let len = m3c_bytes.len();
        pool.clear();
        pool.push(Chunk {
            bytes: m3c_bytes,
            len,
        });
        Ok(Stats {
            chunks: st.chunks_found,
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

    #[derive(Default)]
    pub struct Spec {
        td: TokenDecoder,
        ring: RingLinear,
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
            let mut fd = fast_bce::Decoder::default();
            let mut full: Vec<u16> = (0..WINDOW as u16).map(|i| 256 + i).collect();
            let fo = fd.run::<u16>(padded, bitpos, &mut full, WINDOW, stop_bitpos)?;
            if fo.o - WINDOW != o.out_len
                || fo.end_bitpos != o.end_bitpos
                || fo.finished != o.finished
            {
                return Err("RingLinear metadata mismatch vs fast_bce::run::<u16>");
            }
            if full[fo.o - WINDOW..fo.o] != phi_lin {
                return Err("RingLinear Phi_k mismatch vs fast_bce::run::<u16>");
            }
            let _ = gzip::parse_gzip_header;
            Ok(SpecOut {
                out: full[..fo.o].to_vec(),
                end_bitpos: fo.end_bitpos,
                finished: fo.finished,
            })
        }
    }
}
