//! Streaming converter from Valgrind Lackey (`--trace-mem=yes`) stdin/file to `dstl 1`.
//!
//! Never buffers the raw text trace on disk: reads line by line and writes binary records
//! directly to a temporary payload buffer (or file), then prepends the `dstl 1` header with exact
//! `records` count and per-stage `instructions`.
//!
//! Marker protocol: traced binaries store to sentinel addresses listed in a marker file
//! (`ADDR STAGE_ID` per line, hex addr), switching the active stage id cleanly.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

const STAGES_DEFAULT: &[&str] = &[
    "before",
    "decode",
    "after",
];

pub struct LackeySummary {
    pub records: u64,
    pub total_insns: u64,
    pub stage_insns: Vec<(String, u64)>,
    pub stage_recs: Vec<(String, u64)>,
}

fn load_markers(path: Option<&Path>) -> (Vec<String>, HashMap<u64, u8>) {
    let mut map = HashMap::new();
    let Some(p) = path else {
        return (STAGES_DEFAULT.iter().map(|s| s.to_string()).collect(), map);
    };
    let txt = std::fs::read_to_string(p).unwrap_or_else(|e| panic!("read markers {}: {e}", p.display()));
    let mut stages: Vec<String> = Vec::new();
    for line in txt.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let kind = parts.next().unwrap_or("");
        if kind == "stage" {
            let id: usize = parts.next().unwrap().parse().unwrap();
            let name = parts.next().unwrap().to_string();
            while stages.len() <= id {
                stages.push(format!("s{}", stages.len()));
            }
            stages[id] = name;
        } else if kind == "mark" {
            let addr_s = parts.next().unwrap().trim_start_matches("0x");
            let addr = u64::from_str_radix(addr_s, 16).unwrap();
            let id: u8 = parts.next().unwrap().parse().unwrap();
            map.insert(addr, id);
        }
    }
    if stages.is_empty() {
        stages = STAGES_DEFAULT.iter().map(|s| s.to_string()).collect();
    }
    (stages, map)
}

#[inline]
fn write_rec(w: &mut impl Write, addr: u64, size: u16, kind: u8, stage: u8) -> std::io::Result<()> {
    let mut buf = [0u8; 16];
    buf[0..8].copy_from_slice(&addr.to_le_bytes());
    buf[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
    buf[12..14].copy_from_slice(&size.to_le_bytes());
    buf[14] = kind;
    buf[15] = stage;
    w.write_all(&buf)
}

pub fn convert_stream(
    input: impl Read,
    out_path: &Path,
    markers_path: Option<&Path>,
    note: &str,
) -> std::io::Result<LackeySummary> {
    let (stages, marks) = load_markers(markers_path);
    let ns = stages.len().max(1);
    let mut insns = vec![0u64; ns];
    let mut recs = vec![0u64; ns];

    let tmp_path = out_path.with_extension("dstl.body.tmp");
    let mut body = BufWriter::with_capacity(1 << 20, std::fs::File::create(&tmp_path)?);
    let mut reader = BufReader::with_capacity(1 << 20, input);
    let mut line = String::with_capacity(128);
    let mut stage: u8 = 0;
    let mut total_recs: u64 = 0;
    let mut total_insns: u64 = 0;

    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        let b = line.as_bytes();
        if b.len() < 4 {
            continue;
        }
        if b[0] == b'I' {
            insns[usize::from(stage)] += 1;
            total_insns += 1;
            continue;
        }
        if b[0] != b' ' {
            continue;
        }
        let kind = b[1];
        if kind != b'L' && kind != b'S' && kind != b'M' {
            continue;
        }
        let rest = &line[3..];
        let Some((a, s)) = rest.split_once(',') else { continue };
        let Ok(addr) = u64::from_str_radix(a.trim(), 16) else { continue };
        let Ok(sz_raw) = s.trim().parse::<usize>() else { continue };
        let size = sz_raw.max(1).min(u16::MAX as usize) as u16;
        if (kind == b'S' || kind == b'M') && !marks.is_empty() {
            if let Some(&new_st) = marks.get(&addr) {
                if usize::from(new_st) < ns {
                    stage = new_st;
                    continue;
                }
            }
        }
        match kind {
            b'L' => {
                write_rec(&mut body, addr, size, 0, stage)?;
                recs[usize::from(stage)] += 1;
                total_recs += 1;
            }
            b'S' => {
                write_rec(&mut body, addr, size, 1, stage)?;
                recs[usize::from(stage)] += 1;
                total_recs += 1;
            }
            b'M' => {
                write_rec(&mut body, addr, size, 0, stage)?;
                write_rec(&mut body, addr, size, 1, stage)?;
                recs[usize::from(stage)] += 2;
                total_recs += 2;
            }
            _ => {}
        }
    }
    body.flush()?;
    drop(body);

    let mut out = BufWriter::with_capacity(1 << 20, std::fs::File::create(out_path)?);
    writeln!(out, "dstl 1")?;
    writeln!(out, "meta recorder valgrind-lackey")?;
    writeln!(out, "meta dependences none (binary trace; addresses only)")?;
    if !note.is_empty() {
        writeln!(out, "meta note {note}")?;
    }
    let insn_str: Vec<String> = stages
        .iter()
        .enumerate()
        .map(|(i, name)| format!("{name} {}", insns[i]))
        .collect();
    writeln!(out, "meta instructions {}", insn_str.join(" "))?;
    writeln!(out, "region 0 address-space 0x0 {}", 1u64 << 62)?;
    for (i, name) in stages.iter().enumerate() {
        writeln!(out, "stage {i} {name}")?;
    }
    writeln!(out, "records {total_recs}")?;
    writeln!(out, "end")?;

    let mut f = std::fs::File::open(&tmp_path)?;
    f.seek(SeekFrom::Start(0))?;
    std::io::copy(&mut f, &mut out)?;
    out.flush()?;
    drop(f);
    let _ = std::fs::remove_file(&tmp_path);

    let stage_insns = stages.iter().enumerate().map(|(i, s)| (s.clone(), insns[i])).collect();
    let stage_recs = stages.iter().enumerate().map(|(i, s)| (s.clone(), recs[i])).collect();
    Ok(LackeySummary {
        records: total_recs,
        total_insns,
        stage_insns,
        stage_recs,
    })
}
