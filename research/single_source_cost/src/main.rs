#![forbid(unsafe_code)]

//! CLI harness for differential verification, Lean cross-check vector export, isolated
//! Cachegrind measurement (`run-arm`), and full-lifetime paired A/B local timing (`bench`).

use std::hint::black_box;
use std::time::Instant;
use upigz_single_source_cost::baseline_w6::replay_baseline_w6_l2_pad;
use upigz_single_source_cost::corpus::{standard_workloads, Workload};
use upigz_single_source_cost::rejected::{
    replay_rejected_dyn, replay_rejected_runtime_toggle, replay_rejected_unzoned,
};
use upigz_single_source_cost::tokens::{pack_lit_only, pack_match_cmd, TokenStream, WINDOW};
use upigz_single_source_cost::vocab::{
    replay_cost_only_abstract, replay_counted_fast, replay_counted_ref, replay_fast_single_source,
    replay_ref_bytes, static_token_distillate, ReplayCost,
};

const ALL_ARMS: &[&str] = &[
    "baseline_w6",
    "fast_single_source",
    "counted_fast",
    "cost_only_abstract",
    "ref_bytes",
    "rejected_dyn",
    "rejected_unzoned",
    "rejected_rt_none",
    "rejected_rt_some",
];

fn run_arm_once(arm: &str, w: &Workload, out: &mut [u8]) -> (u32, ReplayCost) {
    match arm {
        "baseline_w6" => (
            replay_baseline_w6_l2_pad(&w.tok, &w.window, w.hist_len, out).unwrap(),
            ReplayCost::default(),
        ),
        "fast_single_source" => (
            replay_fast_single_source(&w.tok, &w.window, w.hist_len, out).unwrap(),
            ReplayCost::default(),
        ),
        "counted_fast" => {
            let (r, c) = replay_counted_fast(&w.tok, &w.window, w.hist_len, out);
            (r.unwrap(), c)
        }
        "cost_only_abstract" => {
            let (r, c) = replay_cost_only_abstract(&w.tok, w.hist_len);
            (r.unwrap() as u32, c)
        }
        "ref_bytes" => (
            replay_ref_bytes(&w.tok, &w.window, w.hist_len, out).unwrap(),
            ReplayCost::default(),
        ),
        "rejected_dyn" => (
            replay_rejected_dyn(&w.tok, &w.window, w.hist_len, out).unwrap(),
            ReplayCost::default(),
        ),
        "rejected_unzoned" => (
            replay_rejected_unzoned(&w.tok, &w.window, w.hist_len, out).unwrap(),
            ReplayCost::default(),
        ),
        "rejected_rt_none" => (
            replay_rejected_runtime_toggle(&w.tok, &w.window, w.hist_len, out, None).unwrap(),
            ReplayCost::default(),
        ),
        "rejected_rt_some" => {
            let mut c = ReplayCost::default();
            let crc = replay_rejected_runtime_toggle(&w.tok, &w.window, w.hist_len, out, Some(&mut c))
                .unwrap();
            (crc, c)
        }
        _ => panic!("unknown arm: {arm}"),
    }
}

fn cmd_verify(size_bytes: usize) {
    let workloads = standard_workloads(size_bytes);
    println!("workload\tbytes\tcmds\tlits\tmatch_copies\tlong_copies\toverlap_copies\tsentinels\tstatus");
    for w in &workloads {
        let n = w.expected_bytes.len();
        let dist = static_token_distillate(&w.tok.cmds);
        for &arm in ALL_ARMS {
            let mut out = vec![0u8; n];
            let (tag, cost) = run_arm_once(arm, w, &mut out);
            if arm == "cost_only_abstract" {
                assert_eq!(tag as usize, n, "abstract length mismatch on {}", w.name);
                assert_eq!(cost, dist, "abstract cost mismatch on {}", w.name);
            } else {
                assert_eq!(tag, w.expected_crc, "CRC mismatch on {arm}/{}", w.name);
                assert_eq!(out, w.expected_bytes, "bytes mismatch on {arm}/{}", w.name);
                if arm == "counted_fast" || arm == "rejected_rt_some" {
                    assert_eq!(cost, dist, "cost mismatch on {arm}/{}", w.name);
                }
            }
        }
        println!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\tPASS",
            w.name,
            n,
            dist.token_cmds,
            dist.lit_bytes,
            dist.match_copies,
            dist.long_match_copies,
            dist.overlap_match_copies,
            dist.sentinel_cmds
        );
    }
}

fn median(mut xs: Vec<f64>) -> f64 {
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let m = xs.len();
    if m % 2 == 1 {
        xs[m / 2]
    } else {
        0.5 * (xs[m / 2 - 1] + xs[m / 2])
    }
}

/// Full-lifetime local paired A/B benchmark:
/// - `reused` (streaming warm output buffer, amortized kernel time)
/// - `fresh` (alloc `vec![0u8; n]` + first-touch/replay + drop inside the timed region)
fn cmd_bench(size_bytes: usize, reps: usize, mode: &str) {
    let workloads = standard_workloads(size_bytes);
    println!("mode\tworkload\tarm\tbytes\treps\tmedian_us\tp10_us\tp90_us\tgbps\tratio_vs_baseline");
    for w in &workloads {
        let n = w.expected_bytes.len();
        let mut samples: Vec<Vec<f64>> = vec![Vec::with_capacity(reps); ALL_ARMS.len()];
        let mut reused_buf = vec![0u8; n];

        // Warmup
        for &arm in ALL_ARMS {
            let (t, _) = run_arm_once(arm, w, &mut reused_buf);
            black_box(t);
        }

        // Interleaved rounds to cancel VM frequency/scheduler drift
        for r in 0..reps {
            for step in 0..ALL_ARMS.len() {
                let ai = (step + r) % ALL_ARMS.len();
                let arm = ALL_ARMS[ai];
                let t0 = Instant::now();
                if mode == "fresh" {
                    let mut buf = if arm == "cost_only_abstract" {
                        Vec::new()
                    } else {
                        vec![0u8; n]
                    };
                    let (tag, cost) = run_arm_once(arm, w, &mut buf);
                    black_box(tag);
                    black_box(cost);
                    black_box(&buf);
                    drop(buf);
                } else {
                    let (tag, cost) = run_arm_once(arm, w, &mut reused_buf);
                    black_box(tag);
                    black_box(cost);
                }
                let dt_us = t0.elapsed().as_secs_f64() * 1e6;
                samples[ai].push(dt_us);
            }
        }

        let base_med = median(samples[0].clone());
        for (ai, &arm) in ALL_ARMS.iter().enumerate() {
            let mut s = samples[ai].clone();
            s.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let med = median(s.clone());
            let p10 = s[s.len() / 10];
            let p90 = s[(s.len() * 9) / 10];
            let gbps = (n as f64) / (med * 1e3); // bytes / (us * 1000) = GB/s
            let ratio = med / base_med;
            println!(
                "{mode}\t{}\t{arm}\t{n}\t{reps}\t{med:.2}\t{p10:.2}\t{p90:.2}\t{gbps:.4}\t{ratio:.4}",
                w.name
            );
        }
    }
}

/// Isolated single-arm runner for Cachegrind (`valgrind --tool=cachegrind`).
fn cmd_run_arm(workload_name: &str, arm: &str, size_bytes: usize, iters: usize) {
    let workloads = standard_workloads(size_bytes);
    let w = workloads
        .iter()
        .find(|w| w.name == workload_name)
        .unwrap_or_else(|| panic!("unknown workload: {workload_name}"));
    let n = w.expected_bytes.len();
    let mut out = if arm == "cost_only_abstract" {
        Vec::new()
    } else {
        vec![0u8; n]
    };
    let mut acc = 0u64;
    for _ in 0..iters {
        let (tag, cost) = run_arm_once(arm, w, &mut out);
        acc = acc.wrapping_add(tag as u64).wrapping_add(cost.output_bytes);
        black_box(&mut out);
    }
    println!("arm={arm} workload={workload_name} iters={iters} bytes={n} acc={acc}");
}

/// Export concrete differential test vectors (valid + edge + failing) as a self-checking
/// Lean script verifying Rust `ReplayCost` + output bytes agree identically with Lean's
/// `runReplayZonedPackedExact` and `runReplay (St := AbstractReplayState)`!
fn cmd_export_lean_crosscheck() {
    struct VecCase {
        name: &'static str,
        win: Vec<u8>,
        lits: Vec<u8>,
        cmds: Vec<u32>,
        expected_len: usize,
        out_safe: usize,
        lits_safe: usize,
    }

    let cases = vec![
        VecCase {
            name: "v1_literals_only_sentinel",
            win: vec![],
            lits: b"hello world!".to_vec(),
            cmds: vec![pack_lit_only(12).unwrap()],
            expected_len: 12,
            out_safe: 0,
            lits_safe: 0,
        },
        VecCase {
            name: "v2_rle_dist1_overlap",
            win: vec![],
            lits: vec![b'A', b'B'],
            cmds: vec![pack_match_cmd(2, 10, 1).unwrap()],
            expected_len: 12,
            out_safe: 0,
            lits_safe: 0,
        },
        VecCase {
            name: "v3_doubling_overlap_dist3",
            win: vec![],
            lits: vec![1, 2, 3],
            cmds: vec![pack_match_cmd(3, 17, 3).unwrap()],
            expected_len: 20,
            out_safe: 0,
            lits_safe: 0,
        },
        VecCase {
            name: "v4_window_straddle_wraparound",
            win: vec![10, 20, 30, 40, 50],
            lits: vec![99],
            // o=1, dist=4 -> 3 bytes from win [30,40,50], 1 from out [99], then wraps!
            cmds: vec![pack_match_cmd(1, 13, 4).unwrap()],
            expected_len: 14,
            out_safe: 0,
            lits_safe: 0,
        },
        VecCase {
            name: "v5_long_match_ge32_and_nonoverlap",
            win: (0u8..64).collect(),
            lits: vec![7, 8, 9],
            cmds: vec![pack_match_cmd(3, 40, 50).unwrap()],
            expected_len: 43,
            out_safe: 0,
            lits_safe: 0,
        },
        VecCase {
            name: "v6_fail_invalid_dist_prefix_cost",
            win: vec![],
            lits: vec![65, 66, 67],
            cmds: vec![
                pack_match_cmd(2, 5, 10).unwrap(),
                pack_lit_only(1).unwrap(),
            ],
            expected_len: 8,
            out_safe: 0,
            lits_safe: 0,
        },
        VecCase {
            name: "v7_fail_trailing_literals",
            win: vec![],
            lits: vec![65, 66, 67],
            cmds: vec![pack_lit_only(1).unwrap()],
            expected_len: 1,
            out_safe: 0,
            lits_safe: 0,
        },
        VecCase {
            name: "v8_fail_short_lits_after_valid_cmd",
            win: vec![],
            lits: vec![10, 20, 30],
            cmds: vec![
                pack_lit_only(2).unwrap(),
                pack_match_cmd(5, 3, 1).unwrap(), // needs 5 lits, only 1 left -> fail preserving 2-lit prefix!
            ],
            expected_len: 10,
            out_safe: 0,
            lits_safe: 0,
        },
    ];

    println!("import Upigz.SingleSourceCost");
    println!("open Upigz.SingleSourceCost Upigz.TokenReplay");
    println!();
    println!("-- Auto-generated Rust <-> Lean differential cross-check vectors.");
    println!("-- Verifies both output bytes and exact 8-field ReplayCost (including failure prefix).");

    for c in &cases {
        let mut win_arr = [0u8; WINDOW];
        let hlen = c.win.len();
        win_arr[WINDOW - hlen..WINDOW].copy_from_slice(&c.win);

        let mut tok = TokenStream {
            lits: c.lits.clone(),
            lits_len: c.lits.len(),
            cmds: c.cmds.clone(),
            prefix_len: c.expected_len,
            pending_lit_run: 0,
            finalized: true,
        };
        tok.lits.extend_from_slice(&[0u8; 8]);

        let mut out_cf = vec![0u8; c.expected_len];
        let mut out_cr = vec![0u8; c.expected_len];
        let (res_cf, cost_cf) = replay_counted_fast(&tok, &win_arr, hlen, &mut out_cf);
        let (res_cr, cost_cr) = replay_counted_ref(&tok, &win_arr, hlen, &mut out_cr);
        let (res_abs, cost_abs) = replay_cost_only_abstract(&tok, hlen);
        assert_eq!(res_cf.is_ok(), res_cr.is_ok(), "ok mismatch on {}", c.name);
        assert_eq!(res_cf.is_ok(), res_abs.is_ok(), "abs mismatch on {}", c.name);
        assert_eq!(cost_cf, cost_cr, "cost cf!=cr on {}", c.name);
        assert_eq!(cost_cf, cost_abs, "cost cf!=abs on {}", c.name);

        let win_list = format!(
            "[{}]",
            c.win.iter().map(|b| b.to_string()).collect::<Vec<_>>().join(", ")
        );
        let lits_list = format!(
            "[{}]",
            c.lits.iter().map(|b| b.to_string()).collect::<Vec<_>>().join(", ")
        );
        let words_list = format!(
            "[{}]",
            c.cmds
                .iter()
                .map(|w| format!("(UInt32.ofNat {})", w))
                .collect::<Vec<_>>()
                .join(", ")
        );
        let cost_lean = format!(
            "{{ litBytes := {}, matchCopies := {}, matchBytes := {}, longMatchCopies := {}, overlapMatchCopies := {}, tokenCmds := {}, sentinelCmds := {}, outputBytes := {} : ReplayCost }}",
            cost_cf.lit_bytes,
            cost_cf.match_copies,
            cost_cf.match_bytes,
            cost_cf.long_match_copies,
            cost_cf.overlap_match_copies,
            cost_cf.token_cmds,
            cost_cf.sentinel_cmds,
            cost_cf.output_bytes
        );

        let expected_res = if res_cf.is_ok() {
            let mut full = c.win.clone();
            full.extend_from_slice(&out_cf);
            let out_list = format!(
                "[{}]",
                full.iter().map(|b| b.to_string()).collect::<Vec<_>>().join(", ")
            );
            format!("CostRes.ok ({out_list} : List UInt8) {cost_lean}")
        } else {
            format!("CostRes.fail {cost_lean}")
        };

        println!(
            "example : runReplayZonedPackedExact {} {} {} ({} : List UInt8) ({} : List UInt8) (List.replicate 8 0) {} = {} := by decide",
            c.out_safe, c.lits_safe, c.expected_len, win_list, lits_list, words_list, expected_res
        );
    }

    // Direct Zone-2 / L2 two-tier / readExact8 / zone2Loop break-out vectors comparing
    // Rust `match_copy_u8_l2` directly against Lean `l2MatchCopy`, `stepZone2Hot`, and `zone2Loop`.
    println!();
    println!("-- Zone-2 / L2 two-tier copy & zone2Loop break-out cross-checks (Rust l2_copy.rs vs Lean)");
    let l2_cases: &[(&str, usize, usize)] = &[
        ("l2_tier1_long_ge32", 45, 50),  // dist >= 32, len > 32 non-overlap
        ("l2_tier1_overlap", 44, 34),    // dist >= 32, dist < len doubling overlap
        ("l2_tier2_le8", 6, 12),         // 8 <= dist < 32, len <= 8
        ("l2_tier2_le16", 13, 15),       // 8 <= dist < 32, 8 < len <= 16 (head+tail 8B)
        ("l2_tier2_le32", 25, 29),       // 8 <= dist < 32, 16 < len <= 32 (head+tail 16B)
        ("l2_tier2_overlap", 27, 11),    // 8 <= dist < 32, dist < len doubling overlap
        ("l2_tier3_rle_dist1", 37, 1),   // dist == 1 RLE
        ("l2_tier4_short_overlap", 23, 5), // 1 < dist < 8 doubling overlap
    ];
    let seed: Vec<u8> = (0u8..64).map(|i| i.wrapping_mul(37).wrapping_add(11)).collect();
    for &(name, len, dist) in l2_cases {
        let mut buf = vec![0u8; seed.len() + 322];
        buf[..seed.len()].copy_from_slice(&seed);
        let ok = upigz_single_source_cost::l2_copy::match_copy_u8_l2(&mut buf, seed.len(), dist, len);
        assert!(ok, "match_copy_u8_l2 failed on {name}");
        let copied = &buf[seed.len()..seed.len() + len];
        let seed_str = format!(
            "[{}]",
            seed.iter().map(|b| b.to_string()).collect::<Vec<_>>().join(", ")
        );
        let copied_str = format!(
            "[{}]",
            copied.iter().map(|b| b.to_string()).collect::<Vec<_>>().join(", ")
        );
        let tactic = if dist >= len || dist == 1 {
            "decide"
        } else {
            "rw [l2MatchCopy_eq_lzCopy _ _ _ (by decide) (by decide)]; decide"
        };
        println!(
            "-- {name}: dist={dist}, len={len}\nexample : l2MatchCopy ({seed_str} : List UInt8) {len} {dist} = ({copied_str} : List UInt8) := by {tactic}"
        );
    }
    // Exercise `zone2Loop` with `PAD_LITS` fast8 (`k = 3 <= 8`), `l2MatchCopy`, AND `k = 10 > 8`
    // break-out to Zone 3 (`out.length + k > outSafe`)!
    let z2_seed: Vec<u8> = (0u8..20).map(|i| i.wrapping_mul(37).wrapping_add(11)).collect();
    let z2_lits: Vec<u8> = (100u8..113).collect();
    let z2_cmd1 = pack_match_cmd(3, 13, 15).unwrap(); // fast8 + L2 tier2 (out: 20 -> 36)
    let z2_cmd2 = pack_match_cmd(10, 6, 12).unwrap(); // k=10 > 8, 36 + 10 = 46 > outSafe=40 -> break to Zone 3!
    let mut z2_buf = vec![0u8; 20 + 322];
    z2_buf[..20].copy_from_slice(&z2_seed);
    z2_buf[20..23].copy_from_slice(&z2_lits[0..3]);
    assert!(upigz_single_source_cost::l2_copy::match_copy_u8_l2(&mut z2_buf, 23, 15, 13));
    let z2_after1 = z2_buf[..36]
        .iter()
        .map(|b| b.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let z2_seed_str = z2_seed
        .iter()
        .map(|b| b.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let z2_lits_str = z2_lits
        .iter()
        .map(|b| b.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    println!(
        "example : zone2Loop 40 13 ([{z2_lits_str}] : List UInt8) (List.replicate 8 0) [unpackCmd (UInt32.ofNat {z2_cmd1}), unpackCmd (UInt32.ofNat {z2_cmd2})] ⟨0, [{z2_seed_str}]⟩ = CostRes.ok ([unpackCmd (UInt32.ofNat {z2_cmd2})], ⟨3, [{z2_after1}]⟩) (ReplayCost.tickMatchCmd 3 13 15) := by decide"
    );
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("verify") => {
            let sz = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(512 * 1024);
            cmd_verify(sz);
        }
        Some("bench") => {
            let mode = args.get(2).map(String::as_str).unwrap_or("reused");
            let sz = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(2 * 1024 * 1024);
            let reps = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(25);
            cmd_bench(sz, reps, mode);
        }
        Some("run-arm") => {
            let wl = args.get(2).map(String::as_str).unwrap_or("wikidata_like");
            let arm = args.get(3).map(String::as_str).unwrap_or("fast_single_source");
            let sz = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(1024 * 1024);
            let iters = args.get(5).and_then(|s| s.parse().ok()).unwrap_or(10);
            cmd_run_arm(wl, arm, sz, iters);
        }
        Some("export-lean-crosscheck") => {
            cmd_export_lean_crosscheck();
        }
        _ => {
            eprintln!("Usage: upigz_single_source_cost <verify [bytes] | bench <reused|fresh> [bytes] [reps] | run-arm <workload> <arm> [bytes] [iters] | export-lean-crosscheck>");
            std::process::exit(1);
        }
    }
}
