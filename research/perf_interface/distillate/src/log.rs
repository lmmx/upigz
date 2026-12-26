//! Streaming `dstl 1` writer with region/stage validation and exactness metadata.

use std::io::{BufWriter, Write};
use std::path::Path;

pub const NONE: u32 = u32::MAX;

pub const STAGES: &[&str] = &[
    "finder",         // 0
    "hdr_build",      // 1
    "huff_decode",    // 2
    "tok_construct",  // 3
    "ring_copy",      // 4
    "history_win",    // 5
    "replay_resolve", // 6
    "crc",            // 7
    "alloc_touch",    // 8
    "handoff_sync",   // 9
    "stored_copy",    // 10
];

#[derive(Clone, Copy)]
pub struct Rec {
    pub addr: u64,
    pub dep: u32,
    pub size: u16,
    pub kind: u8,
    pub stage: u8,
}

pub struct Region {
    pub name: &'static str,
    pub base: u64,
    pub bytes: u64,
}

pub struct Log {
    pub meta: Vec<(String, String)>,
    pub regions: Vec<Region>,
    pub stages: Vec<&'static str>,
    pub recs: Vec<Rec>,
    pub enabled: bool,
    pub max_recs: usize,
    pub truncated: bool,
    pub out_ring_bytes: usize,
}

impl Log {
    pub fn new(stages: &[&'static str], enabled: bool, max_recs: usize) -> Log {
        Log {
            meta: Vec::new(),
            regions: Vec::new(),
            stages: stages.to_vec(),
            recs: if enabled { Vec::with_capacity(1 << 20) } else { Vec::new() },
            enabled,
            max_recs,
            truncated: false,
            out_ring_bytes: 0,
        }
    }

    pub fn region(&mut self, name: &'static str, base: u64, bytes: u64) -> u8 {
        self.regions.push(Region { name, base, bytes: bytes.max(1) });
        (self.regions.len() - 1) as u8
    }

    pub fn meta(&mut self, k: &str, v: impl ToString) {
        self.meta.push((k.to_string(), v.to_string()));
    }

    #[inline]
    fn push(&mut self, region: u8, off: usize, size: usize, kind: u8, stage: u8, dep: u32) -> u32 {
        if !self.enabled {
            return NONE;
        }
        if self.max_recs > 0 && self.recs.len() >= self.max_recs {
            self.truncated = true;
            return NONE;
        }
        let r = &self.regions[region as usize];
        let eff_off = if self.out_ring_bytes > 0 && r.name == "out_buf" {
            off % self.out_ring_bytes
        } else {
            off
        };
        let sz = size.max(1).min(u16::MAX as usize);
        let safe_off = (eff_off as u64).min(r.bytes.saturating_sub(1));
        let safe_sz = (sz as u64).min(r.bytes.saturating_sub(safe_off)).max(1) as u16;
        let valid_dep = if dep != NONE && (dep as usize) < self.recs.len() && self.recs[dep as usize].kind == 0 {
            dep
        } else {
            NONE
        };
        let id = self.recs.len() as u32;
        self.recs.push(Rec {
            addr: r.base + safe_off,
            dep: valid_dep,
            size: safe_sz,
            kind,
            stage,
        });
        id
    }

    #[inline]
    pub fn ld(&mut self, region: u8, off: usize, size: usize, stage: u8, dep: u32) -> u32 {
        self.push(region, off, size, 0, stage, dep)
    }

    #[inline]
    pub fn st(&mut self, region: u8, off: usize, size: usize, stage: u8, dep: u32) {
        self.push(region, off, size, 1, stage, dep);
    }

    pub fn copy(&mut self, from: (u8, usize), to: (u8, usize), len: usize, chunk: usize, stage: u8, dep: u32) {
        if !self.enabled || len == 0 {
            return;
        }
        let c = chunk.max(1);
        let mut i = 0usize;
        while i < len {
            let k = c.min(len - i);
            let l = self.ld(from.0, from.1 + i, k, stage, dep);
            self.st(to.0, to.1 + i, k, stage, if l != NONE { l } else { dep });
            i += k;
        }
    }

    pub fn fill(&mut self, to: (u8, usize), len: usize, chunk: usize, stage: u8) {
        if !self.enabled || len == 0 {
            return;
        }
        let c = chunk.max(1);
        let mut i = 0usize;
        while i < len {
            let k = c.min(len - i);
            self.st(to.0, to.1 + i, k, stage, NONE);
            i += k;
        }
    }

    pub fn scan(&mut self, from: (u8, usize), len: usize, chunk: usize, stage: u8) {
        if !self.enabled || len == 0 {
            return;
        }
        let c = chunk.max(1);
        let mut i = 0usize;
        while i < len {
            let k = c.min(len - i);
            self.ld(from.0, from.1 + i, k, stage, NONE);
            i += k;
        }
    }

    pub fn write(&self, path: &Path) -> std::io::Result<()> {
        let mut w = BufWriter::with_capacity(1 << 20, std::fs::File::create(path)?);
        writeln!(w, "dstl 1")?;
        for (k, v) in &self.meta {
            writeln!(w, "meta {k} {v}")?;
        }
        if self.truncated {
            writeln!(w, "meta truncated 1")?;
        }
        for (i, r) in self.regions.iter().enumerate() {
            writeln!(w, "region {i} {} {:#x} {}", r.name, r.base, r.bytes)?;
        }
        for (i, s) in self.stages.iter().enumerate() {
            writeln!(w, "stage {i} {s}")?;
        }
        writeln!(w, "records {}", self.recs.len())?;
        writeln!(w, "end")?;
        for r in &self.recs {
            w.write_all(&r.addr.to_le_bytes())?;
            w.write_all(&r.dep.to_le_bytes())?;
            w.write_all(&r.size.to_le_bytes())?;
            w.write_all(&[r.kind, r.stage])?;
        }
        w.flush()
    }
}
