//! Unified adversarial shim testing M3a-lin, M1-lin, M0-branchless, and M0-fastskip
//! end-to-end (both fresh and streaming) on every check in the 545-check adversarial suite.

use crate::bitwriter::{wrap_gzip, GzipOpts};
use crate::m0_e2e::{self, M0StreamScratch, ResolveMode};
use crate::m1::fast::{self, Err};
use crate::m1::gzip;
use crate::m1::m1_lin;
use crate::m1::tokens::{RingLinear, TokenDecoder, WINDOW};
use crate::m3a::{self, RewindSize};

pub mod par {
    use super::*;

    pub struct Chunk {
        pub bytes: Vec<u8>,
        pub len: usize,
    }

    pub struct Stats {
        pub chunks: usize,
    }

    pub use crate::m1::gzip::find_block;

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

        // 1. M1-lin fresh & stream
        let (m1_bytes, st) = m1_lin::decode_fresh_padded(&gz_pad, gz.len(), threads, chunk_bytes)?;
        let mut m1_s = Vec::new();
        let mut m1_sc = m1_lin::StreamScratch::default();
        m1_lin::decode_stream_padded_with_scratch(
            &gz_pad, gz.len(), threads, chunk_bytes, cap, &mut m1_s, &mut m1_sc,
        )?;
        if m1_s != m1_bytes {
            return Err("m1_lin stream diverged from fresh");
        }

        // 2. M3a-lin (R192K) fresh & stream
        let (m3_bytes, _) = m3a::decode_fresh_padded_stats(
            &gz_pad, gz.len(), threads, chunk_bytes, RewindSize::R192K,
        )?;
        if m3_bytes != m1_bytes {
            return Err("m3a_lin fresh diverged from m1_lin");
        }
        let mut m3_s = Vec::new();
        m3a::decode_stream_padded(
            &gz_pad, gz.len(), threads, chunk_bytes, cap, RewindSize::R192K, &mut m3_s,
        )?;
        if m3_s != m1_bytes {
            return Err("m3a_lin stream diverged from fresh");
        }

        // 3. M0-branchless (8x GP) fresh & stream
        let (m0_bytes, _) = m0_e2e::decode_fresh_padded(
            &gz_pad, gz.len(), threads, chunk_bytes, ResolveMode::Branchless8xGp,
        )?;
        if m0_bytes != m1_bytes {
            return Err("m0_branchless fresh diverged from m1_lin");
        }
        let mut m0_s = Vec::new();
        let mut m0_sc = M0StreamScratch::default();
        m0_e2e::decode_stream_padded(
            &gz_pad, gz.len(), threads, chunk_bytes, cap, ResolveMode::Branchless8xGp, &mut m0_s, &mut m0_sc,
        )?;
        if m0_s != m1_bytes {
            return Err("m0_branchless stream diverged from fresh");
        }

        // 4. M0-fastskip fresh & stream
        let (m0f_bytes, _) = m0_e2e::decode_fresh_padded(
            &gz_pad, gz.len(), threads, chunk_bytes, ResolveMode::FastSkip8x,
        )?;
        if m0f_bytes != m1_bytes {
            return Err("m0_fastskip fresh diverged from m1_lin");
        }
        let mut m0f_s = Vec::new();
        let mut m0f_sc = M0StreamScratch::default();
        m0_e2e::decode_stream_padded(
            &gz_pad, gz.len(), threads, chunk_bytes, cap, ResolveMode::FastSkip8x, &mut m0f_s, &mut m0f_sc,
        )?;
        if m0f_s != m1_bytes {
            return Err("m0_fastskip stream diverged from fresh");
        }

        let len = m1_bytes.len();
        pool.clear();
        pool.push(Chunk { bytes: m1_bytes, len });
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
            let mut fd = fast::Decoder::default();
            let mut full: Vec<u16> = (0..WINDOW as u16).map(|i| 256 + i).collect();
            let fo = fd.run::<u16>(padded, bitpos, &mut full, WINDOW, stop_bitpos)?;
            if fo.o - WINDOW != o.out_len || fo.end_bitpos != o.end_bitpos || fo.finished != o.finished {
                return Err("RingLinear metadata mismatch vs fast::run::<u16>");
            }
            if full[fo.o - WINDOW..fo.o] != phi_lin {
                return Err("RingLinear Phi_k mismatch vs fast::run::<u16>");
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
