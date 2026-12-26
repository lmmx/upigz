#![forbid(unsafe_code)]
//! Wave 4 calibrated price model, matched-scheduler & barrier ablation harness,
//! clean safe `direct_u8` baseline, and stream-agnostic `direct_chunk0_bypass` hybrid.

pub mod bypass;
pub mod census;
pub mod direct_u8;
pub mod probes;
pub mod scheduler;
pub mod verify;

pub struct CountingSink(pub u64);

impl std::io::Write for CountingSink {
    #[inline]
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0 += buf.len() as u64;
        Ok(buf.len())
    }
    #[inline]
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
