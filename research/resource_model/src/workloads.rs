//! Deterministic discriminating workload pairs that isolate competing causal accounts
//! for upigz 0.1.0 single-worker and 4-worker performance (Wikidata-like vs Silesia-like).
//!
//! All workloads are compressed with `gzip -6 -n` (matching PR #55's exact compressor)
//! and cached under `target/workloads/` with deterministic PRNG seeds.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed)
    }
    #[inline]
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    #[inline]
    fn below(&mut self, n: usize) -> usize {
        (self.next() as usize) % n.max(1)
    }
    fn fill_random(&mut self, out: &mut Vec<u8>, n: usize) {
        let start = out.len();
        out.reserve(n);
        while out.len() - start < n {
            let v = self.next().to_le_bytes();
            let take = (n - (out.len() - start)).min(8);
            out.extend_from_slice(&v[..take]);
        }
    }
}

/// Synthetic Wikidata-like JSON entities: high compression ratio (~6-7x), repetitive
/// nested JSON keys, entity IDs, multilingual labels, and long cross-record matches.
fn gen_wikidata_like(seed: u64, target_bytes: usize) -> Vec<u8> {
    let mut r = Rng::new(seed);
    let langs = [
        "en", "de", "fr", "es", "it", "nl", "pl", "ru", "ja", "zh", "pt", "sv",
    ];
    let props = [
        "P31", "P279", "P17", "P131", "P569", "P570", "P106", "P21", "P27", "P735", "P625", "P18",
    ];
    let words = [
        "municipality",
        "commune",
        "village",
        "district",
        "province",
        "republic",
        "university",
        "researcher",
        "scientist",
        "historian",
        "writer",
        "politician",
        "species",
        "genus",
        "family",
        "kingdom",
        "protein",
        "chromosome",
        "pathway",
        "painting",
        "sculpture",
        "building",
        "railway",
        "station",
        "river",
        "mountain",
    ];
    let mut out = Vec::with_capacity(target_bytes + 4096);
    let mut qid: u64 = 1000;
    while out.len() < target_bytes {
        qid += 1 + (r.next() % 7);
        let s = format!("{{\"type\":\"item\",\"id\":\"Q{qid}\",\"labels\":{{");
        out.extend_from_slice(s.as_bytes());
        for (idx, lang) in langs.iter().enumerate() {
            if idx > 0 {
                out.push(b',');
            }
            let w1 = words[r.below(words.len())];
            let w2 = words[r.below(words.len())];
            let num = r.next() % 200;
            let entry =
                format!("\"{lang}\":{{\"language\":\"{lang}\",\"value\":\"{w1} {w2} {num}\"}}");
            out.extend_from_slice(entry.as_bytes());
        }
        out.extend_from_slice(b"},\"descriptions\":{\"en\":{\"language\":\"en\",\"value\":\"");
        let w1 = words[r.below(words.len())];
        let w2 = words[r.below(words.len())];
        out.extend_from_slice(format!("{w1} in the {w2} region").as_bytes());
        out.extend_from_slice(b"\"}},\"claims\":{");
        let n_claims = 4 + r.below(5);
        for ci in 0..n_claims {
            if ci > 0 {
                out.push(b',');
            }
            let prop = props[ci % props.len()];
            let target_q = 100 + (r.next() % 5000);
            let hash = r.next() & 0xffff_ffff;
            let claim = format!(
                "\"{prop}\":[{{\"mainsnak\":{{\"snaktype\":\"value\",\"property\":\"{prop}\",\"hash\":\"{hash:08x}a1b2c3d4\",\"datavalue\":{{\"value\":{{\"entity-type\":\"item\",\"numeric-id\":{target_q},\"id\":\"Q{target_q}\"}},\"type\":\"wikibase-entityid\"}},\"datatype\":\"wikibase-item\"}},\"type\":\"statement\",\"id\":\"Q{qid}${hash:08x}-4b21-901a\",\"rank\":\"normal\"}}]"
            );
            out.extend_from_slice(claim.as_bytes());
        }
        out.extend_from_slice(b"}},\n");
    }
    out.truncate(target_bytes);
    out
}

/// Prose/source-like medium-entropy text (~2.6-3.2x ratio, shorter matches, more literals).
fn gen_prose_like(seed: u64, target_bytes: usize) -> Vec<u8> {
    let mut r = Rng::new(seed);
    let vocab: Vec<String> = (0..2048)
        .map(|i| {
            let len = 3 + ((i * 7 + 3) % 9);
            let mut w = String::with_capacity(len);
            let mut v = (i as u64)
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            for _ in 0..len {
                v = v.wrapping_mul(6364136223846793005).wrapping_add(1);
                let ch = b'a' + ((v >> 33) as u8 % 26);
                w.push(ch as char);
            }
            w
        })
        .collect();
    let mut out = Vec::with_capacity(target_bytes + 256);
    let mut line_len = 0usize;
    while out.len() < target_bytes {
        // Zipf-like skewed draw: common short words + rarer long words -> short matches & literals
        let u = r.next() & 0xffff;
        let idx = if u < 16384 {
            r.below(64)
        } else if u < 45000 {
            64 + r.below(512)
        } else {
            576 + r.below(vocab.len() - 576)
        };
        let w = &vocab[idx];
        out.extend_from_slice(w.as_bytes());
        line_len += w.len() + 1;
        if line_len >= 72 {
            out.push(b'\n');
            line_len = 0;
        } else if (r.next() & 15) == 0 {
            out.extend_from_slice(b", ");
            line_len += 1;
        } else {
            out.push(b' ');
        }
    }
    out.truncate(target_bytes);
    out
}

/// Structured binary/executable-like segment (~2.0-2.4x ratio: x86-ish opcodes + random immediates).
fn gen_binary_like(seed: u64, target_bytes: usize) -> Vec<u8> {
    let mut r = Rng::new(seed);
    let templates: [&[u8]; 8] = [
        &[0x48, 0x89, 0xe5, 0x48, 0x83, 0xec],
        &[0x48, 0x8b, 0x45, 0xf8, 0x48, 0x01],
        &[0x0f, 0x84, 0x00, 0x00, 0x00, 0x00],
        &[0xe8, 0x00, 0x00, 0x00, 0x00, 0x48],
        &[0x41, 0x57, 0x41, 0x56, 0x41, 0x55],
        &[0x5d, 0xc3, 0x90, 0x90, 0x0f, 0x1f],
        &[0xc5, 0xfd, 0x6f, 0x04, 0x24, 0xc5],
        &[0x89, 0x44, 0x24, 0x10, 0x8b, 0x54],
    ];
    let mut out = Vec::with_capacity(target_bytes + 64);
    while out.len() < target_bytes {
        let t = templates[r.below(templates.len())];
        out.extend_from_slice(t);
        // 4-8 random immediate/displacement bytes break long matches
        let imm = 2 + r.below(7);
        for _ in 0..imm {
            out.push((r.next() & 0xff) as u8);
        }
    }
    out.truncate(target_bytes);
    out
}

/// High-entropy near-incompressible segment (~1.05-1.2x ratio, like Silesia `sao`/`x-ray`).
fn gen_high_entropy(seed: u64, target_bytes: usize) -> Vec<u8> {
    let mut r = Rng::new(seed);
    let mut out = Vec::with_capacity(target_bytes);
    // 7-bit random bytes + occasional 8-bit: compresses ~1.12x as dynamic blocks with short/no matches
    while out.len() < target_bytes {
        let x = r.next();
        for shift in 0..8 {
            if out.len() == target_bytes {
                break;
            }
            let b = ((x >> (shift * 8)) & 0xff) as u8;
            // keep ~220 distinct byte values -> mostly literals, dynamic Huffman blocks
            out.push(b % 210);
        }
    }
    out
}

/// Truly incompressible random segment (triggers gzip -6 stored blocks `BTYPE=0`).
fn gen_incompressible(seed: u64, target_bytes: usize) -> Vec<u8> {
    let mut r = Rng::new(seed);
    let mut out = Vec::with_capacity(target_bytes);
    r.fill_random(&mut out, target_bytes);
    out
}

/// Synthetic Silesia-like mixed heterogeneous tar-style corpus (~3.1x overall ratio):
/// combines XML/JSON-like (~6.5x), prose (~2.9x), binary (~2.1x), high-entropy (~1.2x),
/// with distinct segments so markers die across segment boundaries and per-chunk
/// expansion ratios vary widely (just like Silesia's 12 heterogeneous files).
fn gen_silesia_like(seed: u64, target_bytes: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(target_bytes);
    // Proportions calibrated to yield ~3.0-3.2x overall ratio with mixed regimes:
    // 25% XML/JSON-like, 30% prose, 25% binary, 20% high-entropy
    let slices = [
        (0, target_bytes * 15 / 100), // prose (dickens/webster)
        (1, target_bytes * 20 / 100), // binary (mozilla/ooffice)
        (2, target_bytes * 15 / 100), // xml/json (xml/nci)
        (3, target_bytes * 12 / 100), // high-entropy (sao/x-ray)
        (0, target_bytes * 15 / 100), // prose 2 (samba/reymont)
        (2, target_bytes * 10 / 100), // xml/json 2
        (1, target_bytes * 5 / 100),  // binary 2
        (3, target_bytes * 8 / 100),  // high-entropy 2
    ];
    for (idx, (kind, sz)) in slices.iter().enumerate() {
        let s = seed.wrapping_add((idx as u64 + 1) * 0x9e37_79b9_7f4a_7c15);
        match kind {
            0 => out.extend(gen_prose_like(s, *sz)),
            1 => out.extend(gen_binary_like(s, *sz)),
            2 => out.extend(gen_wikidata_like(s, *sz)),
            3 => out.extend(gen_high_entropy(s, *sz)),
            _ => unreachable!(),
        }
    }
    if out.len() < target_bytes {
        let rem = target_bytes - out.len();
        out.extend(gen_prose_like(seed + 999, rem));
    }
    out.truncate(target_bytes);
    out
}

/// Pair 3A: Marker-persistent stream (long-range copies from sliding window survive across chunks).
/// Uses a 24 KiB slowly-replicated window where 95% of bytes copy from distance 24 KiB so
/// markers chain all the way across multi-MiB chunks (high phiM and outgoing rank).
fn gen_marker_persist(seed: u64, target_bytes: usize) -> Vec<u8> {
    let mut r = Rng::new(seed);
    let mut out = Vec::with_capacity(target_bytes);
    let mut base = vec![0u8; 24_576];
    for b in &mut base {
        *b = b'a' + (r.next() % 26) as u8;
    }
    let mut block_idx = 0usize;
    while out.len() < target_bytes {
        let take = base.len().min(target_bytes - out.len());
        out.extend_from_slice(&base[..take]);
        // Inject a small 16-byte unique tag once per 24 KiB so gzip emits dynamic blocks
        // while keeping >99% of the 24 KiB ring alive as markers across chunks!
        if out.len() < target_bytes {
            let tag = format!("{:016x}", r.next());
            let tlen = tag.len().min(target_bytes - out.len());
            out.extend_from_slice(&tag.as_bytes()[..tlen]);
        }
        // Slowly perturb 1 byte per 1024 every cycle so compression ratio stays realistic (~5-7x)
        let idx = (block_idx * 37) % base.len();
        base[idx] = b'a' + (r.next() % 26) as u8;
        block_idx += 1;
    }
    out
}

/// Realistic Wikidata-like JSON entities calibrated to ~6.5x gzip -6 ratio (matching wd-256's 6.69x)
/// so 64 MiB decoded produces ~10 MiB compressed (~10 chunks -> buffer reuse at t=4, cap=6).
fn gen_wikidata_realistic(seed: u64, target_bytes: usize) -> Vec<u8> {
    let mut r = Rng::new(seed);
    let langs = ["en", "de", "fr", "es", "it", "nl", "pl", "ru"];
    let props = ["P31", "P279", "P17", "P131", "P569", "P570", "P106", "P21"];
    let mut out = Vec::with_capacity(target_bytes + 4096);
    let mut qid: u64 = 10000;
    while out.len() < target_bytes {
        qid += 1 + (r.next() % 13);
        out.extend_from_slice(
            format!("{{\"type\":\"item\",\"id\":\"Q{qid}\",\"labels\":{{").as_bytes(),
        );
        for (idx, lang) in langs.iter().enumerate() {
            if idx > 0 {
                out.push(b',');
            }
            let h = r.next();
            let entry = format!(
                "\"{lang}\":{{\"language\":\"{lang}\",\"value\":\"item_{:06x}_{:04x}\"}}",
                h & 0xff_ffff,
                (h >> 24) & 0xffff
            );
            out.extend_from_slice(entry.as_bytes());
        }
        out.extend_from_slice(b"},\"claims\":{");
        for (ci, prop) in props.iter().take(4).enumerate() {
            if ci > 0 {
                out.push(b',');
            }
            let tq = 100 + (r.next() % 99999);
            let h1 = r.next() & 0xffff_ffff;
            let h2 = r.next() & 0xffff_ffff;
            let claim = format!(
                "\"{prop}\":[{{\"mainsnak\":{{\"snaktype\":\"value\",\"property\":\"{prop}\",\"hash\":\"{h1:08x}{h2:08x}\",\"datavalue\":{{\"value\":{{\"entity-type\":\"item\",\"numeric-id\":{tq},\"id\":\"Q{tq}\"}},\"type\":\"wikibase-entityid\"}},\"datatype\":\"wikibase-item\"}},\"type\":\"statement\",\"id\":\"Q{qid}${h1:08x}-{:04x}\",\"rank\":\"normal\"}}]",
                h2 & 0xffff
            );
            out.extend_from_slice(claim.as_bytes());
        }
        out.extend_from_slice(b"}},\n");
    }
    out.truncate(target_bytes);
    out
}

/// Pair 3B: Marker-extinct stream (same rough ratio ~3.5x, but every 256 KiB resets
/// with 40 KiB of fresh high-entropy literals so incoming window markers die completely).
fn gen_marker_extinct(seed: u64, target_bytes: usize) -> Vec<u8> {
    let mut r = Rng::new(seed);
    let mut out = Vec::with_capacity(target_bytes);
    let mut seg = 0u64;
    while out.len() < target_bytes {
        // 40 KiB fresh unique literal barrier kills every prior 32 KiB window marker
        let barrier = 40_960.min(target_bytes - out.len());
        out.extend(gen_high_entropy(seed + seg * 31 + 1, barrier));
        // Followed by 216 KiB locally repetitive data (references only local segment!)
        let body = (262_144 - 40_960).min(target_bytes - out.len());
        if body > 0 {
            out.extend(gen_wikidata_like(seed + seg * 31 + 2, body));
        }
        seg += 1;
        let _ = r.next();
    }
    out
}

/// Pair 4A vs 4B: Balanced vs Imbalanced per-chunk expansion ratio.
/// Balanced: homogeneous prose+binary interleaved every 1 KiB (~3.2x uniform across every chunk).
/// Imbalanced: same ingredients grouped into giant 8 MiB homogeneous regions (alternating ~6.5x and ~1.15x).
fn gen_balanced_chunks(seed: u64, target_bytes: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(target_bytes);
    let wd = gen_wikidata_like(seed + 1, target_bytes * 65 / 100);
    let hi = gen_high_entropy(seed + 2, target_bytes - wd.len());
    let (mut iw, mut ih) = (0, 0);
    while iw < wd.len() || ih < hi.len() {
        let take_w = 1300.min(wd.len() - iw);
        out.extend_from_slice(&wd[iw..iw + take_w]);
        iw += take_w;
        let take_h = 700.min(hi.len() - ih);
        out.extend_from_slice(&hi[ih..ih + take_h]);
        ih += take_h;
    }
    out
}

fn gen_imbalanced_chunks(seed: u64, target_bytes: usize) -> Vec<u8> {
    let wd_len = target_bytes * 65 / 100;
    let hi_len = target_bytes - wd_len;
    let wd = gen_wikidata_like(seed + 1, wd_len);
    let hi = gen_high_entropy(seed + 2, hi_len);
    // Group into 4 big contiguous zones: WD, HI, WD, HI -> huge chunk output skew!
    let mut out = Vec::with_capacity(target_bytes);
    out.extend_from_slice(&wd[..wd_len / 2]);
    out.extend_from_slice(&hi[..hi_len / 2]);
    out.extend_from_slice(&wd[wd_len / 2..]);
    out.extend_from_slice(&hi[hi_len / 2..]);
    out
}

/// Pair 6: Stored-mixed (dynamic + stored incompressible sections triggering STORED_AFTER=64K finder).
fn gen_stored_mixed(seed: u64, target_bytes: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(target_bytes);
    let mut idx = 0u64;
    while out.len() < target_bytes {
        let dyn_sz = (2 << 20).min(target_bytes - out.len());
        out.extend(gen_wikidata_like(seed + idx * 17 + 1, dyn_sz));
        let sto_sz = (2 << 20).min(target_bytes - out.len());
        if sto_sz > 0 {
            out.extend(gen_incompressible(seed + idx * 17 + 2, sto_sz));
        }
        idx += 1;
    }
    out
}

pub struct WorkloadSpec {
    pub name: &'static str,
    pub pair: &'static str,
    pub description: &'static str,
    pub raw_bytes: usize,
    pub generator: fn() -> Vec<u8>,
}

pub fn all_workloads() -> Vec<WorkloadSpec> {
    vec![
        // Pair 1: Macro structural analogs (Wikidata-like vs Silesia-like, 64 MiB decoded each)
        WorkloadSpec {
            name: "wd_like_64m",
            pair: "P1_macro_analog",
            description: "Wikidata-like JSON entities (64 MiB decoded, ~6.5x ratio, long matches)",
            raw_bytes: 64 << 20,
            generator: || gen_wikidata_realistic(0x5744_0001, 64 << 20),
        },
        WorkloadSpec {
            name: "silesia_like_64m",
            pair: "P1_macro_analog",
            description:
                "Silesia-like mixed heterogeneous tar analog (64 MiB decoded, ~3.1x ratio)",
            raw_bytes: 64 << 20,
            generator: || gen_silesia_like(0x5349_0001, 64 << 20),
        },
        // Pair 2: Long-match / low-symbol-density vs short-match / high-symbol-density (32 MiB)
        WorkloadSpec {
            name: "long_match_32m",
            pair: "P2_symbol_density",
            description: "Long matches, low symbols/KB (32 MiB decoded)",
            raw_bytes: 32 << 20,
            generator: || gen_wikidata_like(0x4c4d_0002, 32 << 20),
        },
        WorkloadSpec {
            name: "short_match_32m",
            pair: "P2_symbol_density",
            description: "Short matches + high literal density prose/binary (32 MiB decoded)",
            raw_bytes: 32 << 20,
            generator: || {
                let mut v = gen_prose_like(0x534d_0002, 16 << 20);
                v.extend(gen_binary_like(0x534d_0003, 16 << 20));
                v
            },
        },
        // Pair 3: Marker persistence vs marker extinction (32 MiB)
        WorkloadSpec {
            name: "marker_persist_32m",
            pair: "P3_marker_life",
            description: "Persistent 32 KiB window markers across chunks (32 MiB decoded)",
            raw_bytes: 32 << 20,
            generator: || gen_marker_persist(0x4d50_0003, 32 << 20),
        },
        WorkloadSpec {
            name: "marker_extinct_32m",
            pair: "P3_marker_life",
            description: "Periodic 40 KiB literal barriers extinguishing markers (32 MiB decoded)",
            raw_bytes: 32 << 20,
            generator: || gen_marker_extinct(0x4d45_0003, 32 << 20),
        },
        // Pair 4: Balanced vs imbalanced per-chunk expansion ratio (32 MiB, same byte multiset!)
        WorkloadSpec {
            name: "balanced_32m",
            pair: "P4_chunk_skew",
            description: "Uniform per-chunk expansion ratio (~2.7x, 32 MiB decoded)",
            raw_bytes: 32 << 20,
            generator: || gen_balanced_chunks(0x4241_0004, 32 << 20),
        },
        WorkloadSpec {
            name: "imbalanced_32m",
            pair: "P4_chunk_skew",
            description:
                "Skewed per-chunk expansion ratio (same ingredients grouped, 32 MiB decoded)",
            raw_bytes: 32 << 20,
            generator: || gen_imbalanced_chunks(0x4241_0004, 32 << 20),
        },
        // Pair 5: Single-chunk (alone() path) vs multi-chunk (pipeline() path) at w=1
        WorkloadSpec {
            name: "single_chunk_4m",
            pair: "P5_alone_vs_pipe",
            description: "Fits in <=1 MiB compressed -> alone() path (4 MiB decoded)",
            raw_bytes: 4 << 20,
            generator: || gen_wikidata_like(0x5343_0005, 4 << 20),
        },
        WorkloadSpec {
            name: "multi_chunk_16m",
            pair: "P5_alone_vs_pipe",
            description: "Exceeds 1 MiB compressed -> pipeline() path even at w=1 (16 MiB decoded)",
            raw_bytes: 16 << 20,
            generator: || gen_wikidata_like(0x5343_0005, 16 << 20),
        },
        // Pair 6: Stored-block mixed vs dynamic-only (16 MiB)
        WorkloadSpec {
            name: "stored_mixed_16m",
            pair: "P6_stored_finder",
            description: "Alternating dynamic + incompressible stored blocks (16 MiB decoded)",
            raw_bytes: 16 << 20,
            generator: || gen_stored_mixed(0x5354_0006, 16 << 20),
        },
        WorkloadSpec {
            name: "dynamic_only_16m",
            pair: "P6_stored_finder",
            description: "Pure dynamic blocks at matched size (16 MiB decoded)",
            raw_bytes: 16 << 20,
            generator: || gen_prose_like(0x4459_0006, 16 << 20),
        },
    ]
}

fn gzip_compress(raw: &[u8]) -> Vec<u8> {
    let mut child = Command::new("gzip")
        .args(["-6", "-n", "-c"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn gzip -6 -n -c");
    let mut stdin = child.stdin.take().unwrap();
    let out = std::thread::scope(|s| {
        let writer = s.spawn(move || {
            stdin.write_all(raw).expect("write gzip stdin");
            drop(stdin);
        });
        let out = child.wait_with_output().expect("wait gzip");
        writer.join().expect("stdin writer thread");
        out
    });
    assert!(out.status.success(), "gzip failed: {:?}", out.status);
    out.stdout
}

pub fn ensure_workload(cache_dir: &Path, spec: &WorkloadSpec) -> PathBuf {
    fs::create_dir_all(cache_dir).expect("create workload cache dir");
    let gz_path = cache_dir.join(format!("{}.gz", spec.name));
    if gz_path.exists() {
        return gz_path;
    }
    let raw = (spec.generator)();
    assert_eq!(raw.len(), spec.raw_bytes);
    let gz = gzip_compress(&raw);
    let tmp = cache_dir.join(format!("{}.gz.tmp", spec.name));
    fs::write(&tmp, &gz).expect("write tmp gz");
    fs::rename(&tmp, &gz_path).expect("rename gz");
    gz_path
}

pub struct FreshWorkloadSpec {
    pub name: &'static str,
    pub pair: &'static str,
    pub description: &'static str,
    pub expected_raw_bytes: usize,
    pub gz_generator: fn() -> Vec<u8>,
}

/// Four held-out fresh-output stress workloads (never used to fit primitive hardware weights):
///   - `wd_like_128m`: 128 MiB single member (>3x L3, >32 MiB glibc max M_MMAP_THRESHOLD)
///   - `mm_lead2b_wd32m`: 2-member (2 B leading member + 32 MiB Wikidata-like member)
///   - `mm_8x_wd32m`: 8 concatenated 4 MiB Wikidata-like members (EOF ISIZE = 1/8 total!)
///   - `stored_32m`: 32 MiB pure incompressible stored blocks (isolates pure copy/fault/CRC)
pub fn fresh_stress_workloads() -> Vec<FreshWorkloadSpec> {
    vec![
        FreshWorkloadSpec {
            name: "wd_like_128m",
            pair: "F_stress_large",
            description: "128 MiB single-member Wikidata-like JSON (>3x L3, >32 MiB mmap threshold)",
            expected_raw_bytes: 128 << 20,
            gz_generator: || gzip_compress(&gen_wikidata_realistic(0x5744_1280, 128 << 20)),
        },
        FreshWorkloadSpec {
            name: "mm_lead2b_wd32m",
            pair: "F_stress_mm",
            description: "2-member: 2 B prefix member + 32 MiB Wikidata-like member (ISIZE ~= 32 MiB)",
            expected_raw_bytes: 2 + (32 << 20),
            gz_generator: || {
                let mut gz = gzip_compress(b"ok");
                gz.extend(gzip_compress(&gen_wikidata_realistic(0x5744_3201, 32 << 20)));
                gz
            },
        },
        FreshWorkloadSpec {
            name: "mm_8x_wd32m",
            pair: "F_stress_mm",
            description: "8 concatenated 4 MiB Wikidata-like members (EOF ISIZE = 1/8 of 32 MiB)",
            expected_raw_bytes: 32 << 20,
            gz_generator: || {
                let mut gz = Vec::new();
                for i in 0..8u64 {
                    gz.extend(gzip_compress(&gen_wikidata_realistic(
                        0x5744_8000 + i,
                        4 << 20,
                    )));
                }
                gz
            },
        },
        FreshWorkloadSpec {
            name: "stored_32m",
            pair: "F_stress_stored",
            description: "32 MiB incompressible stored blocks (isolates copy/fault/CRC ceiling)",
            expected_raw_bytes: 32 << 20,
            gz_generator: || gzip_compress(&gen_incompressible(0x5354_3200, 32 << 20)),
        },
    ]
}

pub fn ensure_fresh_workload(cache_dir: &Path, spec: &FreshWorkloadSpec) -> PathBuf {
    fs::create_dir_all(cache_dir).expect("create workload cache dir");
    let gz_path = cache_dir.join(format!("{}.gz", spec.name));
    if gz_path.exists() {
        return gz_path;
    }
    let gz = (spec.gz_generator)();
    let tmp = cache_dir.join(format!("{}.gz.tmp", spec.name));
    fs::write(&tmp, &gz).expect("write tmp gz");
    fs::rename(&tmp, &gz_path).expect("rename gz");
    gz_path
}

/// Highly repetitive structured JSON/log (~15-18x gzip -6 ratio): amplifies per-chunk `out`
/// expansion so each 256 KiB compressed chunk produces ~4 MiB of output!
fn gen_high_ratio_json(seed: u64, target_bytes: usize) -> Vec<u8> {
    let mut r = Rng::new(seed);
    let levels = ["INFO", "WARN", "DEBUG", "TRACE"];
    let services = ["ingest-api", "query-worker", "cache-proxy", "index-sync"];
    let mut out = Vec::with_capacity(target_bytes + 512);
    let mut seq = 1_000_000u64;
    while out.len() < target_bytes {
        seq += 1;
        let lv = levels[r.below(levels.len())];
        let svc = services[r.below(services.len())];
        let code = 200 + (r.next() % 5);
        let lat = r.next() % 40;
        let line = format!(
            "{{\"ts\":\"2026-12-30T12:00:00Z\",\"level\":\"{lv}\",\"service\":\"{svc}\",\"request_id\":\"req-{seq:08}\",\"status\":{code},\"latency_ms\":{lat},\"region\":\"eu-west-2\",\"ok\":true,\"payload\":{{\"schema\":\"v2\",\"version\":1,\"retries\":0}}}}\n"
        );
        out.extend_from_slice(line.as_bytes());
    }
    out.truncate(target_bytes);
    out
}

/// Six streaming-memory stress workloads isolating compression-ratio extremes, concatenated
/// multi-member files at >= LONG (6 MiB) scale, and i9-scale single-member corpora:
///   - `wd_like_256m`: 256 MiB Wikidata-like single member (~31 MiB compressed, ~125 chunks @ 256K)
///   - `silesia_like_128m`: 128 MiB Silesia-like heterogeneous single member (~60 MiB compressed, matches real Silesia compressed size)
///   - `high_ratio_128m`: 128 MiB ~16x repetitive JSON (~8 MiB compressed >= LONG -> ~4 MiB/chunk @ 256K)
///   - `low_ratio_32m`: 32 MiB ~1.15x high-entropy dynamic blocks (~28 MiB compressed, high literal density)
///   - `concat_16x_wd64m`: 16 concatenated 4 MiB Wikidata-like members (~7.8 MiB compressed >= LONG, triggers one_member fallback)
///   - `concat_4x_mixed64m`: 4 concatenated 16 MiB mixed-ratio members (~20 MiB compressed, multi-chunk multi-member)
pub fn stream_stress_workloads() -> Vec<FreshWorkloadSpec> {
    vec![
        FreshWorkloadSpec {
            name: "wd_like_256m",
            pair: "S_stress_wd_scale",
            description: "256 MiB single-member Wikidata-like JSON (~31 MiB compressed, i9 wd-256 analog)",
            expected_raw_bytes: 256 << 20,
            gz_generator: || gzip_compress(&gen_wikidata_realistic(0x5744_2560, 256 << 20)),
        },
        FreshWorkloadSpec {
            name: "silesia_like_128m",
            pair: "S_stress_sil_scale",
            description: "128 MiB single-member Silesia-like heterogeneous (~60 MiB compressed, i9 silesia analog)",
            expected_raw_bytes: 128 << 20,
            gz_generator: || gzip_compress(&gen_silesia_like(0x5349_1280, 128 << 20)),
        },
        FreshWorkloadSpec {
            name: "high_ratio_128m",
            pair: "S_stress_ratio",
            description: "128 MiB high-ratio (~15-18x) structured logs (~8 MiB compressed >= LONG -> large chunk out_len)",
            expected_raw_bytes: 128 << 20,
            gz_generator: || gzip_compress(&gen_high_ratio_json(0x4852_1280, 128 << 20)),
        },
        FreshWorkloadSpec {
            name: "low_ratio_32m",
            pair: "S_stress_ratio",
            description: "32 MiB low-ratio (~1.15x) high-entropy dynamic blocks (~28 MiB compressed, dense literals)",
            expected_raw_bytes: 32 << 20,
            gz_generator: || gzip_compress(&gen_high_entropy(0x4c52_3200, 32 << 20)),
        },
        FreshWorkloadSpec {
            name: "concat_16x_wd64m",
            pair: "S_stress_concat",
            description: "16 concatenated 4 MiB Wikidata-like members (~7.8 MiB compressed >= LONG, one_member fallback)",
            expected_raw_bytes: 64 << 20,
            gz_generator: || {
                let mut gz = Vec::new();
                for i in 0..16u64 {
                    gz.extend(gzip_compress(&gen_wikidata_realistic(
                        0x4343_1600 + i,
                        4 << 20,
                    )));
                }
                gz
            },
        },
        FreshWorkloadSpec {
            name: "concat_4x_mixed64m",
            pair: "S_stress_concat",
            description: "4 concatenated 16 MiB mixed-ratio members (wd, prose, silesia, high-entropy; multi-chunk multi-member)",
            expected_raw_bytes: 64 << 20,
            gz_generator: || {
                let mut gz = Vec::new();
                gz.extend(gzip_compress(&gen_wikidata_realistic(0x434d_0001, 16 << 20)));
                gz.extend(gzip_compress(&gen_prose_like(0x434d_0002, 16 << 20)));
                gz.extend(gzip_compress(&gen_silesia_like(0x434d_0003, 16 << 20)));
                gz.extend(gzip_compress(&gen_high_entropy(0x434d_0004, 16 << 20)));
                gz
            },
        },
    ]
}

