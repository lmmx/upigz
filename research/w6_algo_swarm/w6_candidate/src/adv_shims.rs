//! Adversarial shim wiring the 545-check W3/W5 adversarial suite directly onto
//! ALL Wave 6 modes (`Unified`, `PaletteOnly`, `SfTokOnly`) in BOTH `stream` and `fresh`,
//! plus exact `Φ_k` equivalence verification of Hardened `Palette-Direct` against `fast_bce::run::<u16>`.

use crate::base::bitwriter::{wrap_gzip, GzipOpts};
use crate::base::fast_bce::{self, Err};
use crate::base::pad_input;
use crate::w6::decoder::{run_chunk_bridge_palette, W6Slot};
use crate::w6::palette::{SlabPool, SYM_BASE, WINDOW};
use crate::w6::pipeline::{decode_fresh_padded_w6, decode_stream_padded_w6, W6Mode, W6StreamScratch};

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
        let lut = crate::base::lut_finder::global_lut16_nib();
        crate::base::lut_finder::find_block_nibble_with_stored_fallback(
            lut,
            dec,
            inp,
            from,
            to,
            inp.len(),
        )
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
        let gz_pad = pad_input(&gz);

        let mut last_chunks = 0usize;
        let mut ref_bytes: Option<Vec<u8>> = None;

        for mode in [W6Mode::Unified, W6Mode::PaletteOnly, W6Mode::SfTokOnly] {
            let (f_bytes, f_st) = decode_fresh_padded_w6(&gz_pad, gz.len(), chunk_bytes, threads, mode)?;
            let mut s_bytes = Vec::new();
            let mut sc = W6StreamScratch::default();
            decode_stream_padded_w6(
                &gz_pad,
                gz.len(),
                chunk_bytes,
                threads,
                mode,
                &mut sc,
                &mut s_bytes,
            )?;
            if s_bytes != f_bytes {
                return Err("W6 stream diverged from fresh");
            }
            if let Some(ref prev) = ref_bytes {
                if &f_bytes != prev {
                    return Err("W6 modes diverged from each other");
                }
            } else {
                ref_bytes = Some(f_bytes);
                last_chunks = f_st.chunks_found;
            }
        }

        let bytes = ref_bytes.unwrap();
        let len = bytes.len();
        pool.clear();
        pool.push(Chunk { bytes, len });
        Ok(Stats {
            chunks: last_chunks,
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
        pool: SlabPool,
    }

    impl Spec {
        pub fn run(
            &mut self,
            padded: &[u8],
            bitpos: u64,
            _max_out: usize,
            stop_bitpos: u64,
        ) -> Result<SpecOut, Err> {
            let raw_end = padded.len().saturating_sub(crate::base::IN_PAD);
            let mut slot = W6Slot::new();
            slot.reset(&mut self.pool, false);
            run_chunk_bridge_palette(
                padded,
                raw_end,
                bitpos,
                stop_bitpos,
                &mut slot,
                &mut self.pool,
                true,
                false,
            )?;
            slot.seal_for_commit();

            let mut fd = fast_bce::Decoder::default();
            let mut full: Vec<u16> = (0..WINDOW as u16).map(|i| 256 + i).collect();
            let fo = fd.run::<u16>(padded, bitpos, &mut full, WINDOW, stop_bitpos)?;
            let slot_bp_norm = if slot.finished {
                (slot.end_bitpos + 7) & !7
            } else {
                slot.end_bitpos
            };
            if fo.o - WINDOW != slot.total_out
                || fo.end_bitpos != slot_bp_norm
                || fo.finished != slot.finished
            {
                return Err("W6 Palette-Direct metadata mismatch vs fast_bce::run::<u16>");
            }
            for i in 0..WINDOW {
                let want = full[fo.o - WINDOW + i];
                let got = slot.phi[i];
                let want_norm = if want >= 256 {
                    SYM_BASE | (want - 256)
                } else {
                    want
                };
                if got != want_norm {
                    return Err("W6 Palette-Direct Phi_k mismatch vs fast_bce::run::<u16>");
                }
            }
            slot.reset(&mut self.pool, false);
            Ok(SpecOut {
                out: full[..fo.o].to_vec(),
                end_bitpos: fo.end_bitpos,
                finished: fo.finished,
            })
        }
    }
}
