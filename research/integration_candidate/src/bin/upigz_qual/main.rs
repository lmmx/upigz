//! Qualification harness binary (`upigz_qual`) for bare-metal i9-10900K Track A / Track B runs.
//!
//! Subcommands:
//!   verify --corpora-dir <DIR> [--manifest <JSON>]
//!   bench-stream --corpora-dir <DIR> --manifest <JSON> --corpus-chunks <spec> \
//!                --threads <list> --rounds <N> --csv <PATH> [--arms <list>]
//!   bench-fresh  --corpora-dir <DIR> --manifest <JSON> --corpus-chunks <spec> \
//!                --threads <list> --rounds <N> --alloc-modes <list> --csv <PATH> \
//!                [--allow-skip-hugetlb] [--arms <list>]

mod json;
mod sha256;
mod sys;

use upigz_integration_candidate::adversarial_suite;
use upigz_integration_candidate::m0_e2e::{self, M0StreamScratch, ResolveMode};
use upigz_integration_candidate::m1::m1_lin::{self, StreamScratch as M1StreamScratch};
use upigz_integration_candidate::m3a::finder;
use upigz_integration_candidate::m3a::pipeline::{self as m3a_pipe, M3aStreamScratch};
use upigz_integration_candidate::m3a::RewindSize;

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

const CSV_HEADER: &str = "round,track,corpus,chunk_kib,threads,arm,alloc_mode,metric,ms,drop_ms,minflt,sys_ms,maxrss_kb,anon_huge_kb,madvise_rc,status,exact";

const DEFAULT_ARMS: [&str; 6] = [
    "m3a_lin_composed",
    "m3a_lin_composed_aa1",
    "m3a_lin_composed_aa2",
    "m1_lin_composed",
    "m0_branchless_composed",
    "m0_master",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Arm {
    M3aLinComposed,
    M3aLinComposedAa1,
    M3aLinComposedAa2,
    M1LinComposed,
    M0BranchlessComposed,
    M0Master,
}

impl Arm {
    fn name(self) -> &'static str {
        match self {
            Arm::M3aLinComposed => "m3a_lin_composed",
            Arm::M3aLinComposedAa1 => "m3a_lin_composed_aa1",
            Arm::M3aLinComposedAa2 => "m3a_lin_composed_aa2",
            Arm::M1LinComposed => "m1_lin_composed",
            Arm::M0BranchlessComposed => "m0_branchless_composed",
            Arm::M0Master => "m0_master",
        }
    }

    fn parse(s: &str) -> Result<Self, String> {
        match s {
            "m3a_lin_composed" => Ok(Arm::M3aLinComposed),
            "m3a_lin_composed_aa1" => Ok(Arm::M3aLinComposedAa1),
            "m3a_lin_composed_aa2" => Ok(Arm::M3aLinComposedAa2),
            "m1_lin_composed" => Ok(Arm::M1LinComposed),
            "m0_branchless_composed" => Ok(Arm::M0BranchlessComposed),
            "m0_master" => Ok(Arm::M0Master),
            other => Err(format!("unknown arm '{other}'")),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AllocMode {
    Calloc4k,
    MadvHugepage,
    MapHugetlb,
}

impl AllocMode {
    fn name(self) -> &'static str {
        match self {
            AllocMode::Calloc4k => "calloc_4k",
            AllocMode::MadvHugepage => "madv_hugepage",
            AllocMode::MapHugetlb => "map_hugetlb",
        }
    }

    fn parse(s: &str) -> Result<Self, String> {
        match s {
            "calloc_4k" => Ok(AllocMode::Calloc4k),
            "madv_hugepage" => Ok(AllocMode::MadvHugepage),
            "map_hugetlb" => Ok(AllocMode::MapHugetlb),
            other => Err(format!(
                "invalid alloc_mode '{other}'; allowed: calloc_4k, madv_hugepage, map_hugetlb"
            )),
        }
    }
}

enum FreshBacking {
    Calloc4k(Vec<u8>),
    Mmap(sys::MmapRegion),
}

impl FreshBacking {
    fn alloc(mode: AllocMode, len: usize) -> io::Result<(Self, i32)> {
        match mode {
            AllocMode::Calloc4k => Ok((FreshBacking::Calloc4k(vec![0u8; len]), 0)),
            AllocMode::MadvHugepage => {
                let reg = sys::MmapRegion::alloc_madv_hugepage(len)?;
                let rc = reg.madvise_rc;
                Ok((FreshBacking::Mmap(reg), rc))
            }
            AllocMode::MapHugetlb => {
                let reg = sys::MmapRegion::alloc_hugetlb(len)?;
                let rc = reg.madvise_rc;
                Ok((FreshBacking::Mmap(reg), rc))
            }
        }
    }

    fn as_mut_slice(&mut self) -> &mut [u8] {
        match self {
            FreshBacking::Calloc4k(v) => v.as_mut_slice(),
            FreshBacking::Mmap(r) => r.as_mut_slice(),
        }
    }
}

#[derive(Clone, Debug)]
struct ManifestEntry {
    key: String,
    filename: String,
    gz_bytes: u64,
    gz_sha256: String,
    raw_bytes: u64,
    raw_sha256: String,
    chunk_kib: usize,
}

fn load_manifest(path: &Path) -> Result<BTreeMap<String, ManifestEntry>, String> {
    let text = fs::read_to_string(path)
        .map_err(|e| format!("failed to read manifest '{}': {e}", path.display()))?;
    let val = json::parse(&text)?;
    let root = val
        .as_obj()
        .ok_or_else(|| "manifest root must be a JSON object".to_string())?;
    let corpora = root
        .get("corpora")
        .and_then(|v| v.as_arr())
        .ok_or_else(|| "manifest missing 'corpora' array".to_string())?;

    let mut out = BTreeMap::new();
    for item in corpora {
        let obj = item
            .as_obj()
            .ok_or_else(|| "manifest corpus entry must be an object".to_string())?;
        let key = obj
            .get("key")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "manifest entry missing 'key'".to_string())?
            .to_string();
        let filename = obj
            .get("filename")
            .and_then(|v| v.as_str())
            .ok_or_else(|| format!("manifest entry '{key}' missing 'filename'"))?
            .to_string();
        let gz_bytes = obj
            .get("gz_bytes")
            .and_then(|v| v.as_u64())
            .ok_or_else(|| format!("manifest entry '{key}' missing 'gz_bytes'"))?;
        let gz_sha256 = obj
            .get("gz_sha256")
            .and_then(|v| v.as_str())
            .ok_or_else(|| format!("manifest entry '{key}' missing 'gz_sha256'"))?
            .to_string();
        let raw_bytes = obj
            .get("raw_bytes")
            .and_then(|v| v.as_u64())
            .ok_or_else(|| format!("manifest entry '{key}' missing 'raw_bytes'"))?;
        let raw_sha256 = obj
            .get("raw_sha256")
            .and_then(|v| v.as_str())
            .ok_or_else(|| format!("manifest entry '{key}' missing 'raw_sha256'"))?
            .to_string();
        let chunk_kib = obj
            .get("chunk_kib")
            .and_then(|v| v.as_u64())
            .unwrap_or(1024) as usize;
        if gz_sha256.len() != 64 || raw_sha256.len() != 64 {
            return Err(format!("manifest entry '{key}' has invalid SHA-256 length"));
        }
        out.insert(
            key.clone(),
            ManifestEntry {
                key,
                filename,
                gz_bytes,
                gz_sha256,
                raw_bytes,
                raw_sha256,
                chunk_kib,
            },
        );
    }
    Ok(out)
}

fn load_and_verify_compressed(corpora_dir: &Path, entry: &ManifestEntry) -> Result<Vec<u8>, String> {
    let path = corpora_dir.join(&entry.filename);
    let data = fs::read(&path)
        .map_err(|e| format!("failed to read corpus '{}': {e}", path.display()))?;
    if data.len() as u64 != entry.gz_bytes {
        return Err(format!(
            "corpus '{}' gz_bytes mismatch: expected {}, got {}",
            entry.key,
            entry.gz_bytes,
            data.len()
        ));
    }
    let got_sha = sha256::sha256_bytes(&data);
    if got_sha != entry.gz_sha256 {
        return Err(format!(
            "corpus '{}' gz_sha256 mismatch: expected {}, got {}",
            entry.key, entry.gz_sha256, got_sha
        ));
    }
    Ok(data)
}

struct HashSink {
    hasher: sha256::Sha256,
    bytes: u64,
}

impl HashSink {
    fn new() -> Self {
        Self {
            hasher: sha256::Sha256::new(),
            bytes: 0,
        }
    }
    fn finish(self) -> (u64, String) {
        (self.bytes, self.hasher.finalize_hex())
    }
}

impl Write for HashSink {
    #[inline]
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.hasher.update(buf);
        self.bytes += buf.len() as u64;
        Ok(buf.len())
    }
    #[inline]
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct CountingSink(u64);
impl Write for CountingSink {
    #[inline]
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0 += buf.len() as u64;
        Ok(buf.len())
    }
    #[inline]
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[derive(Default)]
struct StreamPools {
    m3a_c: M3aStreamScratch,
    m3a_aa1: M3aStreamScratch,
    m3a_aa2: M3aStreamScratch,
    m1_c: M1StreamScratch,
    m0_c: M0StreamScratch,
    m0_m: M0StreamScratch,
}

fn run_stream_sink(
    arm: Arm,
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    cap: usize,
    pools: &mut StreamPools,
    sink: &mut impl Write,
) -> Result<(), &'static str> {
    match arm {
        Arm::M3aLinComposed => {
            m3a_pipe::decode_stream_padded_composed_with_scratch(
                padded, data_len, threads, chunk_bytes, cap, RewindSize::R192K, sink, &mut pools.m3a_c,
            )?;
        }
        Arm::M3aLinComposedAa1 => {
            m3a_pipe::decode_stream_padded_composed_with_scratch(
                padded, data_len, threads, chunk_bytes, cap, RewindSize::R192K, sink, &mut pools.m3a_aa1,
            )?;
        }
        Arm::M3aLinComposedAa2 => {
            m3a_pipe::decode_stream_padded_composed_with_scratch(
                padded, data_len, threads, chunk_bytes, cap, RewindSize::R192K, sink, &mut pools.m3a_aa2,
            )?;
        }
        Arm::M1LinComposed => {
            m1_lin::decode_stream_padded_with_scratch(
                padded, data_len, threads, chunk_bytes, cap, sink, &mut pools.m1_c,
            )?;
        }
        Arm::M0BranchlessComposed => {
            m0_e2e::decode_stream_padded(
                padded, data_len, threads, chunk_bytes, cap, ResolveMode::BranchlessComposed, sink, &mut pools.m0_c,
            )?;
        }
        Arm::M0Master => {
            m0_e2e::decode_stream_padded(
                padded, data_len, threads, chunk_bytes, cap, ResolveMode::MasterHardBranch, sink, &mut pools.m0_m,
            )?;
        }
    }
    Ok(())
}

fn run_fresh_into(
    arm: Arm,
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    dst: &mut [u8],
) -> Result<u64, &'static str> {
    match arm {
        Arm::M3aLinComposed | Arm::M3aLinComposedAa1 | Arm::M3aLinComposedAa2 => {
            let st = m3a_pipe::decode_fresh_into_padded_composed_stats(
                padded, data_len, threads, chunk_bytes, RewindSize::R192K, dst,
            )?;
            Ok(st.out_bytes as u64)
        }
        Arm::M1LinComposed => {
            let st = m1_lin::decode_fresh_into_padded(padded, data_len, threads, chunk_bytes, dst)?;
            Ok(st.total_out_bytes)
        }
        Arm::M0BranchlessComposed => {
            let st = m0_e2e::decode_fresh_into_padded(
                padded, data_len, threads, chunk_bytes, ResolveMode::BranchlessComposed, dst,
            )?;
            Ok(st.out_bytes)
        }
        Arm::M0Master => {
            let st = m0_e2e::decode_fresh_into_padded(
                padded, data_len, threads, chunk_bytes, ResolveMode::MasterHardBranch, dst,
            )?;
            Ok(st.out_bytes)
        }
    }
}

fn verify_decoded_raw_stream(
    arm: Arm,
    entry: &ManifestEntry,
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
    pools: &mut StreamPools,
) -> Result<(), String> {
    let mut sink = HashSink::new();
    run_stream_sink(arm, padded, data_len, threads, chunk_bytes, threads + 2, pools, &mut sink)
        .map_err(|e| format!("stream verify {} {} t={threads}: {e}", entry.key, arm.name()))?;
    let (bytes, sha) = sink.finish();
    if bytes != entry.raw_bytes {
        return Err(format!(
            "stream verify {} {} raw_bytes mismatch: expected {}, got {bytes}",
            entry.key, arm.name(), entry.raw_bytes
        ));
    }
    if sha != entry.raw_sha256 {
        return Err(format!(
            "stream verify {} {} raw_sha256 mismatch: expected {}, got {sha}",
            entry.key, arm.name(), entry.raw_sha256
        ));
    }
    Ok(())
}

fn verify_decoded_raw_fresh(
    arm: Arm,
    entry: &ManifestEntry,
    padded: &[u8],
    data_len: usize,
    threads: usize,
    chunk_bytes: usize,
) -> Result<(), String> {
    let mut dst = vec![0u8; entry.raw_bytes as usize];
    let n = run_fresh_into(arm, padded, data_len, threads, chunk_bytes, &mut dst)
        .map_err(|e| format!("fresh verify {} {} t={threads}: {e}", entry.key, arm.name()))?;
    if n != entry.raw_bytes {
        return Err(format!(
            "fresh verify {} {} raw_bytes mismatch: expected {}, got {n}",
            entry.key, arm.name(), entry.raw_bytes
        ));
    }
    let sha = sha256::sha256_bytes(&dst);
    if sha != entry.raw_sha256 {
        return Err(format!(
            "fresh verify {} {} raw_sha256 mismatch: expected {}, got {sha}",
            entry.key, arm.name(), entry.raw_sha256
        ));
    }
    Ok(())
}

fn xorshift64(s: &mut u64) -> u64 {
    let mut x = *s;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *s = x;
    x
}

fn parse_corpus_chunks(spec: &str) -> Result<Vec<(String, usize)>, String> {
    let mut out = Vec::new();
    for part in spec.split(',') {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        let (k, v) = p
            .split_once(':')
            .ok_or_else(|| format!("invalid corpus-chunks entry '{p}'; expected name:kib"))?;
        let kib: usize = v
            .trim()
            .parse()
            .map_err(|_| format!("invalid chunk KiB in '{p}'"))?;
        if kib == 0 {
            return Err(format!("chunk KiB must be > 0 in '{p}'"));
        }
        out.push((k.trim().to_string(), kib));
    }
    if out.is_empty() {
        return Err("corpus-chunks cannot be empty".to_string());
    }
    Ok(out)
}

fn parse_threads(spec: &str) -> Result<Vec<usize>, String> {
    let mut out = Vec::new();
    for part in spec.split(',') {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        let t: usize = p
            .parse()
            .map_err(|_| format!("invalid thread count '{p}'"))?;
        if t == 0 {
            return Err("thread count must be >= 1".to_string());
        }
        out.push(t);
    }
    if out.is_empty() {
        return Err("threads list cannot be empty".to_string());
    }
    Ok(out)
}

fn parse_arms(spec: Option<&str>) -> Result<Vec<Arm>, String> {
    match spec {
        None => DEFAULT_ARMS.iter().map(|s| Arm::parse(s)).collect(),
        Some(s) => {
            let mut out = Vec::new();
            for p in s.split(',') {
                let name = p.trim();
                if !name.is_empty() {
                    out.push(Arm::parse(name)?);
                }
            }
            if out.is_empty() {
                return Err("arms list cannot be empty".to_string());
            }
            Ok(out)
        }
    }
}

fn parse_flags(args: &[String]) -> Result<(BTreeMap<String, String>, Vec<String>), String> {
    let mut kv = BTreeMap::new();
    let mut flags = Vec::new();
    let mut i = 0usize;
    while i < args.len() {
        let a = &args[i];
        if a == "--allow-skip-hugetlb" {
            flags.push(a.clone());
            i += 1;
        } else if let Some(key) = a.strip_prefix("--") {
            i += 1;
            let val = args
                .get(i)
                .ok_or_else(|| format!("missing value for '--{key}'"))?;
            kv.insert(key.to_string(), val.clone());
            i += 1;
        } else {
            return Err(format!("unexpected positional argument '{a}'"));
        }
    }
    Ok((kv, flags))
}

fn cmd_verify(args: &[String]) -> Result<(), String> {
    let (kv, flags) = parse_flags(args)?;
    if !flags.is_empty() {
        return Err(format!("unexpected flag '{}'", flags[0]));
    }
    let corpora_dir = PathBuf::from(
        kv.get("corpora-dir")
            .ok_or_else(|| "verify requires --corpora-dir <DIR>".to_string())?,
    );
    let manifest_path = kv.get("manifest").map(PathBuf::from);

    println!("=== 1. Adversarial Suite (545 checks across all arms fresh + stream) ===");
    let results = adversarial_suite::run_all();
    let (mut pass, mut fail, mut panic_cnt, mut known_gap) = (0usize, 0usize, 0usize, 0usize);
    for r in &results {
        match r.outcome {
            adversarial_suite::Outcome::Pass => pass += 1,
            adversarial_suite::Outcome::Fail => {
                fail += 1;
                eprintln!("FAIL [{}] {}: {}", r.category, r.id, r.detail);
            }
            adversarial_suite::Outcome::Panic => {
                panic_cnt += 1;
                eprintln!("PANIC [{}] {}: {}", r.category, r.id, r.detail);
            }
            adversarial_suite::Outcome::KnownGap => {
                known_gap += 1;
                eprintln!("KNOWN_GAP [{}] {}: {}", r.category, r.id, r.detail);
            }
        }
    }
    println!(
        "ADV_SUMMARY total={} pass={} fail={} panic={} known_gap={}",
        results.len(),
        pass,
        fail,
        panic_cnt,
        known_gap
    );
    if results.len() != 545 || fail > 0 || panic_cnt > 0 || known_gap > 0 {
        return Err("adversarial suite failed".to_string());
    }

    if let Some(mpath) = manifest_path {
        println!("\n=== 2. Manifest Corpus SHA-256 Verification ===");
        let manifest = load_manifest(&mpath)?;
        let verify_arms = [
            Arm::M3aLinComposed,
            Arm::M1LinComposed,
            Arm::M0BranchlessComposed,
            Arm::M0Master,
        ];
        let mut pools = StreamPools::default();
        for entry in manifest.values() {
            let gz = load_and_verify_compressed(&corpora_dir, entry)?;
            let padded = finder::pad_input(&gz);
            let chunk_bytes = entry.chunk_kib * 1024;
            for arm in verify_arms {
                verify_decoded_raw_stream(arm, entry, &padded, gz.len(), 2, chunk_bytes, &mut pools)?;
                verify_decoded_raw_fresh(arm, entry, &padded, gz.len(), 2, chunk_bytes)?;
            }
            println!(
                "  CORPUS_OK {} gz_sha256={} raw_sha256={} chunk_kib={}",
                entry.key, entry.gz_sha256, entry.raw_sha256, entry.chunk_kib
            );
        }
        println!("MANIFEST_VERIFY_SUMMARY corpora={} status=PASS", manifest.len());
    }
    Ok(())
}

fn cmd_bench_stream(args: &[String]) -> Result<(), String> {
    let (kv, flags) = parse_flags(args)?;
    if !flags.is_empty() {
        return Err(format!("unexpected flag '{}'", flags[0]));
    }
    let corpora_dir = PathBuf::from(
        kv.get("corpora-dir")
            .ok_or_else(|| "bench-stream requires --corpora-dir".to_string())?,
    );
    let manifest = load_manifest(Path::new(
        kv.get("manifest")
            .ok_or_else(|| "bench-stream requires --manifest".to_string())?,
    ))?;
    let cc = parse_corpus_chunks(
        kv.get("corpus-chunks")
            .ok_or_else(|| "bench-stream requires --corpus-chunks".to_string())?,
    )?;
    let threads_list = parse_threads(
        kv.get("threads")
            .ok_or_else(|| "bench-stream requires --threads".to_string())?,
    )?;
    let rounds: usize = kv
        .get("rounds")
        .ok_or_else(|| "bench-stream requires --rounds".to_string())?
        .parse()
        .map_err(|_| "invalid --rounds".to_string())?;
    if rounds < 3 {
        return Err("--rounds must be >= 3 (round 0 warmup + >= 2 timed rounds)".to_string());
    }
    let csv_path = PathBuf::from(
        kv.get("csv")
            .ok_or_else(|| "bench-stream requires --csv".to_string())?,
    );
    let arms = parse_arms(kv.get("arms").map(String::as_str))?;

    // Validate all requested corpora exist in manifest and match digests BEFORE timing.
    let mut loaded: Vec<(ManifestEntry, usize, Vec<u8>)> = Vec::with_capacity(cc.len());
    let mut verify_pools = StreamPools::default();
    for (key, chunk_kib) in cc {
        let entry = manifest
            .get(&key)
            .ok_or_else(|| format!("corpus '{key}' missing from manifest"))?
            .clone();
        let gz = load_and_verify_compressed(&corpora_dir, &entry)?;
        let padded = finder::pad_input(&gz);
        verify_decoded_raw_stream(
            Arm::M3aLinComposed,
            &entry,
            &padded,
            gz.len(),
            threads_list[0],
            chunk_kib * 1024,
            &mut verify_pools,
        )?;
        loaded.push((entry, chunk_kib, padded));
    }

    if let Some(parent) = csv_path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create csv dir failed: {e}"))?;
    }
    let mut out = BufWriter::new(File::create(&csv_path).map_err(|e| format!("create csv failed: {e}"))?);
    writeln!(out, "{CSV_HEADER}").map_err(|e| format!("csv write failed: {e}"))?;

    let mut seed = 0x57A3_B007_1234_5678u64;
    for (entry, chunk_kib, padded) in &loaded {
        let data_len = entry.gz_bytes as usize;
        let chunk_bytes = chunk_kib * 1024;
        for &threads in &threads_list {
            let cap = threads + 2;
            let mut pools = StreamPools::default();
            for round in 0..rounds {
                let mut order = arms.clone();
                for i in (1..order.len()).rev() {
                    let j = (xorshift64(&mut seed) as usize) % (i + 1);
                    order.swap(i, j);
                }
                for arm in order {
                    let mut sink = CountingSink(0);
                    let ru0 = sys::rusage_self();
                    let t0 = Instant::now();
                    let res = run_stream_sink(
                        arm, padded, data_len, threads, chunk_bytes, cap, &mut pools, &mut sink,
                    );
                    let ms = t0.elapsed().as_secs_f64() * 1e3;
                    let ru1 = sys::rusage_self();
                    let d = ru1.delta_since(ru0);
                    let ahp = sys::anon_huge_pages_kb();
                    let (status, exact) = match res {
                        Ok(()) if sink.0 == entry.raw_bytes => (0, true),
                        Ok(()) => (1, false),
                        Err(e) => {
                            eprintln!("stream error {} t={threads} {}: {e}", entry.key, arm.name());
                            (1, false)
                        }
                    };
                    writeln!(
                        out,
                        "{round},stream,{},{chunk_kib},{threads},{},stream_bounded,call_ms,{ms:.4},0.0000,{},{:.4},{},{ahp},0,{status},{exact}",
                        entry.key,
                        arm.name(),
                        d.minflt,
                        d.sys_ms,
                        d.maxrss_kb
                    )
                    .map_err(|e| format!("csv write failed: {e}"))?;
                    if status != 0 || !exact {
                        out.flush().ok();
                        return Err(format!(
                            "stream decode failed or length mismatch: {} {} t={threads} round={round}",
                            entry.key, arm.name()
                        ));
                    }
                }
            }
        }
    }
    out.flush().map_err(|e| format!("csv flush failed: {e}"))?;
    Ok(())
}

fn cmd_bench_fresh(args: &[String]) -> Result<(), String> {
    let (kv, flags) = parse_flags(args)?;
    let allow_skip_hugetlb = flags.iter().any(|f| f == "--allow-skip-hugetlb");
    let corpora_dir = PathBuf::from(
        kv.get("corpora-dir")
            .ok_or_else(|| "bench-fresh requires --corpora-dir".to_string())?,
    );
    let manifest = load_manifest(Path::new(
        kv.get("manifest")
            .ok_or_else(|| "bench-fresh requires --manifest".to_string())?,
    ))?;
    let cc = parse_corpus_chunks(
        kv.get("corpus-chunks")
            .ok_or_else(|| "bench-fresh requires --corpus-chunks".to_string())?,
    )?;
    let threads_list = parse_threads(
        kv.get("threads")
            .ok_or_else(|| "bench-fresh requires --threads".to_string())?,
    )?;
    let rounds: usize = kv
        .get("rounds")
        .ok_or_else(|| "bench-fresh requires --rounds".to_string())?
        .parse()
        .map_err(|_| "invalid --rounds".to_string())?;
    if rounds < 3 {
        return Err("--rounds must be >= 3 (round 0 warmup + >= 2 timed rounds)".to_string());
    }
    let alloc_spec = kv
        .get("alloc-modes")
        .ok_or_else(|| "bench-fresh requires --alloc-modes".to_string())?;
    let mut requested_modes = Vec::new();
    for p in alloc_spec.split(',') {
        let s = p.trim();
        if !s.is_empty() {
            requested_modes.push(AllocMode::parse(s)?);
        }
    }
    if requested_modes.is_empty() {
        return Err("--alloc-modes cannot be empty".to_string());
    }
    let csv_path = PathBuf::from(
        kv.get("csv")
            .ok_or_else(|| "bench-fresh requires --csv".to_string())?,
    );
    let arms = parse_arms(kv.get("arms").map(String::as_str))?;

    // Verify all corpora compressed & decoded SHA-256 BEFORE timing.
    let mut loaded: Vec<(ManifestEntry, usize, Vec<u8>)> = Vec::with_capacity(cc.len());
    let mut max_raw_bytes = 0u64;
    for (key, chunk_kib) in cc {
        let entry = manifest
            .get(&key)
            .ok_or_else(|| format!("corpus '{key}' missing from manifest"))?
            .clone();
        let gz = load_and_verify_compressed(&corpora_dir, &entry)?;
        let padded = finder::pad_input(&gz);
        verify_decoded_raw_fresh(
            Arm::M3aLinComposed,
            &entry,
            &padded,
            gz.len(),
            threads_list[0],
            chunk_kib * 1024,
        )?;
        max_raw_bytes = max_raw_bytes.max(entry.raw_bytes);
        loaded.push((entry, chunk_kib, padded));
    }

    // Strict HugeTLB provisioning check (NEVER silently downgrade to 4K!).
    let (hp_free, hp_size) = sys::hugetlb_info();
    let needed_hp = if max_raw_bytes == 0 {
        0
    } else {
        (max_raw_bytes + hp_size - 1) / hp_size
    };
    let mut active_modes = Vec::new();
    for mode in requested_modes {
        if mode == AllocMode::MapHugetlb && hp_free < needed_hp {
            if allow_skip_hugetlb {
                eprintln!(
                    "SKIPPED_UNPROVISIONED alloc_mode=map_hugetlb HugePages_Free={hp_free} needed={needed_hp} Hugepagesize={hp_size}"
                );
                continue;
            }
            return Err(format!(
                "REFUSED: map_hugetlb requested without --allow-skip-hugetlb, but HugePages_Free={hp_free} < needed={needed_hp} (Hugepagesize={hp_size} B). Never silently downgrading to 4K."
            ));
        }
        active_modes.push(mode);
    }
    if active_modes.is_empty() {
        return Err("no runnable alloc_modes remaining after HugeTLB check".to_string());
    }

    if let Some(parent) = csv_path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("create csv dir failed: {e}"))?;
    }
    let mut out = BufWriter::new(File::create(&csv_path).map_err(|e| format!("create csv failed: {e}"))?);
    writeln!(out, "{CSV_HEADER}").map_err(|e| format!("csv write failed: {e}"))?;

    let mut seed = 0xF4E5_4A11_1234_5678u64;
    for (entry, chunk_kib, padded) in &loaded {
        let data_len = entry.gz_bytes as usize;
        let raw_len = entry.raw_bytes as usize;
        let chunk_bytes = chunk_kib * 1024;
        for &mode in &active_modes {
            for &threads in &threads_list {
                for round in 0..rounds {
                    let mut order = arms.clone();
                    for i in (1..order.len()).rev() {
                        let j = (xorshift64(&mut seed) as usize) % (i + 1);
                        order.swap(i, j);
                    }
                    for arm in order {
                        let ru0 = sys::rusage_self();
                        let t0 = Instant::now();
                        let alloc_res = FreshBacking::alloc(mode, raw_len);
                        let (mut backing, madvise_rc) = match alloc_res {
                            Ok(pair) => pair,
                            Err(e) => {
                                eprintln!(
                                    "alloc error {} mode={} t={threads} {}: {e}",
                                    entry.key,
                                    mode.name(),
                                    arm.name()
                                );
                                out.flush().ok();
                                return Err(format!("alloc failed for {}: {e}", mode.name()));
                            }
                        };
                        let dec_res = run_fresh_into(
                            arm,
                            padded,
                            data_len,
                            threads,
                            chunk_bytes,
                            backing.as_mut_slice(),
                        );
                        let call_ms = t0.elapsed().as_secs_f64() * 1e3;
                        let ru1 = sys::rusage_self();
                        let d_call = ru1.delta_since(ru0);
                        let ahp = sys::anon_huge_pages_kb();

                        let (status, exact) = match dec_res {
                            Ok(n) if n == entry.raw_bytes => (0, true),
                            Ok(_) => (1, false),
                            Err(e) => {
                                eprintln!("fresh error {} t={threads} {}: {e}", entry.key, arm.name());
                                (1, false)
                            }
                        };

                        // Drop output backing OUTSIDE call_ms timer and time it separately.
                        let td = Instant::now();
                        drop(backing);
                        let drop_ms = td.elapsed().as_secs_f64() * 1e3;
                        let ru2 = sys::rusage_self();
                        let d_tot = ru2.delta_since(ru0);
                        let tot_ms = call_ms + drop_ms;

                        writeln!(
                            out,
                            "{round},fresh,{},{chunk_kib},{threads},{},{},call_ms,{call_ms:.4},{drop_ms:.4},{},{:.4},{},{ahp},{madvise_rc},{status},{exact}",
                            entry.key,
                            arm.name(),
                            mode.name(),
                            d_call.minflt,
                            d_call.sys_ms,
                            d_call.maxrss_kb
                        )
                        .map_err(|e| format!("csv write failed: {e}"))?;
                        writeln!(
                            out,
                            "{round},fresh,{},{chunk_kib},{threads},{},{},drop_inc_ms,{tot_ms:.4},{drop_ms:.4},{},{:.4},{},{ahp},{madvise_rc},{status},{exact}",
                            entry.key,
                            arm.name(),
                            mode.name(),
                            d_tot.minflt,
                            d_tot.sys_ms,
                            d_tot.maxrss_kb
                        )
                        .map_err(|e| format!("csv write failed: {e}"))?;

                        if status != 0 || !exact || (mode == AllocMode::MadvHugepage && madvise_rc != 0) {
                            out.flush().ok();
                            return Err(format!(
                                "fresh decode failed: {} mode={} {} t={threads} round={round} status={status} exact={exact} madvise_rc={madvise_rc}",
                                entry.key, mode.name(), arm.name()
                            ));
                        }
                    }
                }
            }
        }
    }
    out.flush().map_err(|e| format!("csv flush failed: {e}"))?;
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: upigz_qual <verify|bench-stream|bench-fresh> [options]");
        std::process::exit(2);
    }
    let res = match args[1].as_str() {
        "verify" => cmd_verify(&args[2..]),
        "bench-stream" => cmd_bench_stream(&args[2..]),
        "bench-fresh" => cmd_bench_fresh(&args[2..]),
        other => Err(format!("unknown subcommand '{other}'")),
    };
    if let Err(msg) = res {
        eprintln!("ERROR: {msg}");
        std::process::exit(2);
    }
}
