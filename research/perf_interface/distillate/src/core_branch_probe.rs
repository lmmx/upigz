//! Transferred single-thread core & branch micro-probe kernels from
//! `lmmx/polars-genson@2ce636d135f2f4e8dfb42c176644155af364873b` (`probe_v2_2.rs`).
//! ZERO rayon dependency; ZERO Genson Haswell VM price constants embedded.

use crate::probe::probe_ghz;
use std::hint::black_box;
use std::path::Path;
use std::time::Instant;

fn median(mut xs: Vec<f64>) -> f64 {
    xs.sort_by(|a, b| a.total_cmp(b));
    let n = xs.len();
    if n == 0 {
        0.0
    } else if n % 2 == 1 {
        xs[n / 2]
    } else {
        0.5 * (xs[n / 2 - 1] + xs[n / 2])
    }
}

/// 4 independent register dependency chains (Haswell 4-wide ALU ceiling).
#[inline(never)]
#[no_mangle]
pub extern "C" fn probe_ipc_alu4(iters: u64) -> u64 {
    let mut a: u64 = 1;
    let mut b: u64 = 3;
    let mut c: u64 = 5;
    let mut d: u64 = 7;
    let mut n = iters;
    #[cfg(target_arch = "x86_64")]
    unsafe {
        std::arch::asm!(
            "2:",
            "add {a}, 1",
            "add {b}, 3",
            "add {c}, 5",
            "add {d}, 7",
            "xor {a}, {b}",
            "add {c}, {d}",
            "add {b}, 11",
            "add {d}, 13",
            "dec {n}",
            "jnz 2b",
            a = inout(reg) a,
            b = inout(reg) b,
            c = inout(reg) c,
            d = inout(reg) d,
            n = inout(reg) n,
            options(nomem, nostack),
        );
    }
    let _ = n;
    a ^ b ^ c ^ d
}

/// Serial register dependency chain (1x imul + 1x add = 4 cyc/iter latency chain on Haswell).
#[inline(never)]
#[no_mangle]
pub extern "C" fn probe_ipc_dep_chain(iters: u64) -> u64 {
    let mut x: u64 = 0x1234_5678_9abc_def1;
    let mut n = iters;
    #[cfg(target_arch = "x86_64")]
    unsafe {
        std::arch::asm!(
            "2:",
            "imul {x}, {x}, 33",
            "add {x}, 7",
            "dec {n}",
            "jnz 2b",
            x = inout(reg) x,
            n = inout(reg) n,
            options(nomem, nostack),
        );
    }
    let _ = n;
    x
}

/// L1-resident sequential load + ALU reduction (16 KiB buffer, 4 u64 loads/iter).
#[inline(never)]
#[no_mangle]
pub extern "C" fn probe_ipc_l1_load_alu(ptr: *const u64, mask: u64, iters: u64) -> u64 {
    let mut acc: u64 = 0;
    let mut idx: u64 = 0;
    let mut n = iters;
    #[cfg(target_arch = "x86_64")]
    unsafe {
        std::arch::asm!(
            "2:",
            "mov {t0}, [{p} + {idx}*8]",
            "mov {t1}, [{p} + {idx}*8 + 8]",
            "add {acc}, {t0}",
            "xor {acc}, {t1}",
            "add {idx}, 2",
            "and {idx}, {mask}",
            "dec {n}",
            "jnz 2b",
            p = in(reg) ptr,
            mask = in(reg) mask,
            idx = inout(reg) idx,
            acc = inout(reg) acc,
            n = inout(reg) n,
            t0 = out(reg) _,
            t1 = out(reg) _,
            options(nostack, readonly),
        );
    }
    let _ = (idx, n);
    acc
}

/// Guaranteed real conditional branch loop (NO cmov!) driven by `preds[i & mask]`.
/// `preds` sits in L1d (16 KiB = 16384 bytes) so memory latency is constant L1 hit (~4-5 cyc).
/// Identical machine code for every predictability pattern!
#[inline(never)]
#[no_mangle]
pub extern "C" fn probe_cond_loop(ptr: *const u8, mask: u64, iters: u64) -> u64 {
    let mut acc: u64 = 1;
    let mut idx: u64 = 0;
    let mut n = iters;
    #[cfg(target_arch = "x86_64")]
    unsafe {
        std::arch::asm!(
            "2:",
            "movzx {b:e}, byte ptr [{p} + {idx}]",
            "test {b:e}, {b:e}",
            "jz 3f",
            "add {acc}, 3",
            "xor {acc}, {idx}",
            "jmp 4f",
            "3:",
            "add {acc}, 7",
            "add {acc}, {idx}",
            "4:",
            "inc {idx}",
            "and {idx}, {mask}",
            "dec {n}",
            "jnz 2b",
            p = in(reg) ptr,
            mask = in(reg) mask,
            idx = inout(reg) idx,
            acc = inout(reg) acc,
            n = inout(reg) n,
            b = out(reg) _,
            options(nostack, readonly),
        );
    }
    let _ = (idx, n);
    acc
}

/// Guaranteed real 8-way indirect jump-table dispatch (NO branchless table!) driven by `targets[i & mask] & 7`.
/// Mirrors `Decoder::put` / token-dispatch switch tables.
#[inline(never)]
#[no_mangle]
pub extern "C" fn probe_ind_loop(ptr: *const u8, mask: u64, iters: u64) -> u64 {
    let mut acc: u64 = 1;
    let mut idx: u64 = 0;
    let mut n = iters;
    #[cfg(target_arch = "x86_64")]
    unsafe {
        std::arch::asm!(
            "lea {tbl}, [rip + 90f]",
            "2:",
            "movzx {b:e}, byte ptr [{p} + {idx}]",
            "and {b:e}, 7",
            "movsxd {off}, dword ptr [{tbl} + {b}*4]",
            "add {off}, {tbl}",
            "jmp {off}",
            ".p2align 4",
            "90:",
            ".long 20f - 90b",
            ".long 21f - 90b",
            ".long 22f - 90b",
            ".long 23f - 90b",
            ".long 24f - 90b",
            ".long 25f - 90b",
            ".long 26f - 90b",
            ".long 27f - 90b",
            "20:",
            "add {acc}, 1",
            "jmp 30f",
            "21:",
            "add {acc}, 3",
            "jmp 30f",
            "22:",
            "add {acc}, 5",
            "jmp 30f",
            "23:",
            "add {acc}, 7",
            "jmp 30f",
            "24:",
            "xor {acc}, 11",
            "jmp 30f",
            "25:",
            "add {acc}, 13",
            "jmp 30f",
            "26:",
            "xor {acc}, 17",
            "jmp 30f",
            "27:",
            "add {acc}, 19",
            "30:",
            "inc {idx}",
            "and {idx}, {mask}",
            "dec {n}",
            "jnz 2b",
            p = in(reg) ptr,
            mask = in(reg) mask,
            idx = inout(reg) idx,
            acc = inout(reg) acc,
            n = inout(reg) n,
            b = out(reg) _,
            tbl = out(reg) _,
            off = out(reg) _,
            options(nostack, readonly),
        );
    }
    let _ = (idx, n);
    acc
}

/// Variable-length short inner loop mimicking JSON string/number/key scanning (`Lexer::string`).
/// Outer loop iterates over lengths in `lens[i & mask]` (mean length ~6.0).
#[inline(never)]
#[no_mangle]
pub extern "C" fn probe_short_loop_scan(lens: *const u8, mask: u64, outer_iters: u64) -> u64 {
    let mut acc: u64 = 1;
    let mut idx: u64 = 0;
    let mut n = outer_iters;
    #[cfg(target_arch = "x86_64")]
    unsafe {
        std::arch::asm!(
            "2:",
            "movzx {k:e}, byte ptr [{p} + {idx}]",
            "test {k:e}, {k:e}",
            "jz 4f",
            "3:",
            "add {acc}, {k}",
            "dec {k:e}",
            "jnz 3b",
            "4:",
            "inc {idx}",
            "and {idx}, {mask}",
            "dec {n}",
            "jnz 2b",
            p = in(reg) lens,
            mask = in(reg) mask,
            idx = inout(reg) idx,
            acc = inout(reg) acc,
            n = inout(reg) n,
            k = out(reg) _,
            options(nostack, readonly),
        );
    }
    let _ = (idx, n);
    acc
}

fn build_cond_pattern(name: &str, len: usize) -> Vec<u8> {
    let mut v = vec![0u8; len];
    let mut s: u64 = 0x517c_c1b7_2722_0a95;
    let mut next_u64 = || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        s
    };
    match name {
        "always_taken" => v.fill(1),
        "prng50" => {
            for x in &mut v {
                *x = (next_u64() & 1) as u8;
            }
        }
        "prng12" => {
            for x in &mut v {
                *x = if (next_u64() & 7) == 0 { 1 } else { 0 };
            }
        }
        "prng25" => {
            for x in &mut v {
                *x = if (next_u64() & 3) == 0 { 1 } else { 0 };
            }
        }
        "periodic8" => {
            let pat = [1, 0, 1, 1, 0, 0, 1, 0];
            for (i, x) in v.iter_mut().enumerate() {
                *x = pat[i % pat.len()];
            }
        }
        "periodic16" => {
            let pat = [1, 0, 1, 1, 0, 1, 0, 0, 1, 1, 1, 0, 0, 1, 0, 0];
            for (i, x) in v.iter_mut().enumerate() {
                *x = pat[i % pat.len()];
            }
        }
        "periodic32" => {
            let pat = [
                1, 0, 1, 1, 0, 1, 0, 0, 1, 1, 1, 0, 0, 1, 0, 0,
                0, 1, 1, 0, 1, 0, 1, 1, 0, 0, 1, 1, 0, 1, 1, 0,
            ];
            for (i, x) in v.iter_mut().enumerate() {
                *x = pat[i % pat.len()];
            }
        }
        "correlated12" => {
            // Every 12th branch copies a PRNG bit from 12 iterations earlier (TAGE learns lag-12 correlation;
            // Callgrind's short-history 2-bit counter aliases).
            let mut base = vec![0u8; 12];
            for b in &mut base {
                *b = (next_u64() & 1) as u8;
            }
            for i in 0..len {
                if (i % 24) < 12 {
                    v[i] = (next_u64() & 1) as u8;
                } else {
                    v[i] = v[i - 12];
                }
            }
        }
        _ => panic!("unknown cond pattern {name}"),
    }
    v
}

fn build_ind_pattern(name: &str, len: usize) -> Vec<u8> {
    let mut v = vec![0u8; len];
    let mut s: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut next_u64 = || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        s
    };
    match name {
        "ind_const" => v.fill(0),
        "ind_prng8" => {
            for x in &mut v {
                *x = (next_u64() & 7) as u8;
            }
        }
        "ind_fsm8" => {
            // Deterministic 8-state token transition cycle (like JSON { K S K N K O K E })
            let pat = [0, 3, 1, 6, 2, 5, 4, 7];
            for (i, x) in v.iter_mut().enumerate() {
                *x = pat[i % pat.len()];
            }
        }
        "ind_fsm16" => {
            // 16-step non-trivial JSON-like state-machine sequence (repeats targets with context-dependent successor!)
            let pat = [0, 1, 2, 1, 3, 1, 4, 5, 0, 1, 6, 1, 7, 1, 2, 5];
            for (i, x) in v.iter_mut().enumerate() {
                *x = pat[i % pat.len()];
            }
        }
        _ => panic!("unknown ind pattern {name}"),
    }
    v
}

fn build_short_loop_lens(name: &str, len: usize) -> Vec<u8> {
    let mut v = vec![0u8; len];
    let mut s: u64 = 0xdead_beef_cafe_babe;
    let mut next_u64 = || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        s
    };
    match name {
        "loop_fixed6" => v.fill(6),
        "loop_periodic8" => {
            let pat = [4, 7, 3, 9, 5, 11, 2, 7]; // mean 6.0
            for (i, x) in v.iter_mut().enumerate() {
                *x = pat[i % pat.len()];
            }
        }
        "loop_prng_2_10" => {
            for x in &mut v {
                *x = 2 + (next_u64() % 9) as u8; // uniform [2..10], mean 6.0
            }
        }
        _ => panic!("unknown loop pattern {name}"),
    }
    v
}

pub fn run_core_branch_probe(out_json: Option<&Path>, only: Option<&str>, iters_override: Option<u64>) {
    let fast_trace = only.is_some() && iters_override.is_some();
    let ghz = if fast_trace { 0.0 } else { probe_ghz() };
    if fast_trace {
        let msg = format!("\nDSTL_PIE_REF probe_cond_loop:{:#x}\n", probe_cond_loop as *const () as usize);
        let _ = std::io::Write::write_all(&mut std::io::stderr(), msg.as_bytes());
    }
    let buf_len: usize = 16384; // 16 KiB -> fits completely in 32 KiB L1d
    let mask = (buf_len - 1) as u64;
    let l1_u64: Vec<u64> = (0..2048).map(|i| i as u64 * 7 + 1).collect(); // 16 KiB
    let l1_mask: u64 = 2048 - 2;

    let default_iters: u64 = 10_000_000;
    let iters = iters_override.unwrap_or(default_iters);
    let reps = if fast_trace { 1 } else { 7 };

    let all_kernels = [
        "ipc_alu4",
        "ipc_dep_chain",
        "ipc_l1_load_alu",
        "br_always_taken",
        "br_prng50",
        "br_prng25",
        "br_prng12",
        "br_periodic8",
        "br_periodic16",
        "br_periodic32",
        "br_correlated12",
        "ind_const",
        "ind_prng8",
        "ind_fsm8",
        "ind_fsm16",
        "loop_fixed6",
        "loop_periodic8",
        "loop_prng_2_10",
    ];

    let mut rows = Vec::new();
    let mut cyc_map = std::collections::BTreeMap::<String, f64>::new();

    for &k in &all_kernels {
        if let Some(target) = only {
            if k != target {
                continue;
            }
        }
        let mut samples_ns = Vec::new();
        let mut actual_iters = iters;
        match k {
            "ipc_alu4" => {
                for _ in 0..reps {
                    let t0 = Instant::now();
                    black_box(probe_ipc_alu4(iters));
                    samples_ns.push(t0.elapsed().as_nanos() as f64);
                }
            }
            "ipc_dep_chain" => {
                for _ in 0..reps {
                    let t0 = Instant::now();
                    black_box(probe_ipc_dep_chain(iters));
                    samples_ns.push(t0.elapsed().as_nanos() as f64);
                }
            }
            "ipc_l1_load_alu" => {
                for _ in 0..reps {
                    let t0 = Instant::now();
                    black_box(probe_ipc_l1_load_alu(l1_u64.as_ptr(), l1_mask, iters));
                    samples_ns.push(t0.elapsed().as_nanos() as f64);
                }
            }
            name if name.starts_with("br_") => {
                let pat = build_cond_pattern(&name[3..], buf_len);
                for _ in 0..reps {
                    let t0 = Instant::now();
                    black_box(probe_cond_loop(pat.as_ptr(), mask, iters));
                    samples_ns.push(t0.elapsed().as_nanos() as f64);
                }
            }
            name if name.starts_with("ind_") => {
                let pat = build_ind_pattern(name, buf_len);
                for _ in 0..reps {
                    let t0 = Instant::now();
                    black_box(probe_ind_loop(pat.as_ptr(), mask, iters));
                    samples_ns.push(t0.elapsed().as_nanos() as f64);
                }
            }
            name if name.starts_with("loop_") => {
                actual_iters = (iters / 4).max(10_000);
                let pat = build_short_loop_lens(name, buf_len);
                for _ in 0..reps {
                    let t0 = Instant::now();
                    black_box(probe_short_loop_scan(pat.as_ptr(), mask, actual_iters));
                    samples_ns.push(t0.elapsed().as_nanos() as f64);
                }
            }
            _ => unreachable!(),
        }
        let med_ns = median(samples_ns);
        let ns_per_iter = med_ns / actual_iters as f64;
        let cyc_per_iter = ns_per_iter * ghz;
        cyc_map.insert(k.to_string(), cyc_per_iter);
        eprintln!("[core-branch] {k:18}: {ns_per_iter:7.3} ns/iter  ({cyc_per_iter:6.2} cyc/iter @ {ghz:.4} GHz)");
        rows.push(format!(
            "{{\"kernel\":\"{k}\",\"iters\":{actual_iters},\"wall_ns\":{med_ns:.1},\"ns_per_iter\":{ns_per_iter:.4},\"cyc_per_iter\":{cyc_per_iter:.3}}}"
        ));
    }
    let json = format!(
        "{{\"schema\":\"upigz-core-branch-probe-v1\",\"ghz\":{ghz:.4},\"iters\":{iters},\"reps\":{reps},\"kernels\":[{}]}}\n",
        rows.join(",")
    );
    if let Some(p) = out_json {
        std::fs::write(p, &json).expect("write core_branch_probe json");
    } else {
        print!("{json}");
    }
}
