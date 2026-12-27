#!/usr/bin/env python3
"""Create minimal throwaway traced worktrees for Check A/B/C validation.

Never modifies master, research branches, or /home/antigravity/wt/ref-*.
Adds ONLY:
  - Volatile stage-boundary marker stores (printing addresses to stderr when UPIGZ_MARKS=1)
  - Optional lightweight per-call/per-chunk event timestamps (when UPIGZ_EVENTS=1)
"""
from __future__ import annotations

import shutil
import subprocess
from pathlib import Path

WT = Path("/home/antigravity/wt")
COMMON_ENV = {
    "RUSTFLAGS": "-C target-cpu=x86-64-v3",
}


def run(cmd: list[str], cwd: Path | None = None, env_extra: dict[str, str] | None = None) -> None:
    import os
    env = os.environ.copy()
    if env_extra:
        env.update(env_extra)
    subprocess.run(cmd, cwd=cwd, env=env, check=True)


def reset_wt(dst: Path, sha: str) -> None:
    if dst.exists():
        subprocess.run(["git", "worktree", "remove", "--force", str(dst)], cwd="/home/antigravity/lmmx/upigz", check=False)
        if dst.exists():
            shutil.rmtree(dst)
    run(["git", "worktree", "add", "--detach", str(dst), sha], cwd=Path("/home/antigravity/lmmx/upigz"))


def patch_w3(wt: Path) -> None:
    main_rs = wt / "research/integration_candidate/src/main.rs"
    txt = main_rs.read_text()
    helper = """
#[no_mangle]
#[inline(never)]
static mut PERF_MARK_START: u64 = 0;
#[no_mangle]
#[inline(never)]
static mut PERF_MARK_END: u64 = 0;

#[inline(never)]
fn emit_mark_start() {
    if std::env::var_os("UPIGZ_MARKS").is_some() {
        let p = std::ptr::addr_of_mut!(PERF_MARK_START);
        eprintln!("stage 0 before\\nstage 1 decode\\nstage 2 after\\nmark {:#x} 1", p as usize);
        unsafe { std::ptr::write_volatile(p, 1); }
    }
}
#[inline(never)]
fn emit_mark_end() {
    if std::env::var_os("UPIGZ_MARKS").is_some() {
        let p = std::ptr::addr_of_mut!(PERF_MARK_END);
        eprintln!("mark {:#x} 2", p as usize);
        unsafe { std::ptr::write_volatile(p, 2); }
    }
}
"""
    # Note: W3 uses #![forbid(unsafe_code)]! Use safe AtomicU64 volatile-equivalent fence instead.
    safe_helper = """
static PERF_MARK_START: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static PERF_MARK_END: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[inline(never)]
fn emit_mark_start() {
    if std::env::var_os("UPIGZ_MARKS").is_some() {
        let p = (&PERF_MARK_START as *const std::sync::atomic::AtomicU64) as usize;
        eprintln!("stage 0 before\\nstage 1 decode\\nstage 2 after\\nmark {p:#x} 1");
    }
    PERF_MARK_START.store(1, std::sync::atomic::Ordering::SeqCst);
}
#[inline(never)]
fn emit_mark_end() {
    if std::env::var_os("UPIGZ_MARKS").is_some() {
        let p = (&PERF_MARK_END as *const std::sync::atomic::AtomicU64) as usize;
        eprintln!("mark {p:#x} 2");
    }
    PERF_MARK_END.store(2, std::sync::atomic::Ordering::SeqCst);
}
"""
    _ = helper
    anchor = "fn cmd_cg(args: &[String]) {"
    assert anchor in txt, "cmd_cg anchor missing in W3 main.rs"
    old_block = """    if mode == "fresh" {
        let (out, n) = run_fresh(arm, &padded, raw.len(), threads, chunk_bytes).expect("fresh");
        assert_eq!(out.len() as u64, n);
        println!("cg fresh {arm_name} bytes={n}");
    } else if mode == "stream" {
        let mut pools = StreamPools::default();
        let n = run_stream(
            arm,
            &padded,
            raw.len(),
            threads,
            chunk_bytes,
            threads + 2,
            &mut pools,
        )
        .expect("stream");
        println!("cg stream {arm_name} bytes={n}");
    } else {"""
    new_block = """    if mode == "fresh" {
        let t0 = Instant::now();
        emit_mark_start();
        let (out, n) = run_fresh(arm, &padded, raw.len(), threads, chunk_bytes).expect("fresh");
        emit_mark_end();
        let t1 = Instant::now();
        assert_eq!(out.len() as u64, n);
        drop(out);
        let t2 = Instant::now();
        if std::env::var_os("UPIGZ_EVENTS").is_some() {
            eprintln!("event mode=fresh arm={arm_name} t={threads} bytes={n} call_us={:.2} drop_us={:.2} total_us={:.2}",
                (t1 - t0).as_secs_f64() * 1e6, (t2 - t1).as_secs_f64() * 1e6, (t2 - t0).as_secs_f64() * 1e6);
        }
        println!("cg fresh {arm_name} bytes={n}");
    } else if mode == "stream" {
        let mut pools = StreamPools::default();
        let t0 = Instant::now();
        emit_mark_start();
        let n = run_stream(
            arm,
            &padded,
            raw.len(),
            threads,
            chunk_bytes,
            threads + 2,
            &mut pools,
        )
        .expect("stream");
        emit_mark_end();
        let t1 = Instant::now();
        if std::env::var_os("UPIGZ_EVENTS").is_some() {
            eprintln!("event mode=stream arm={arm_name} t={threads} bytes={n} call_us={:.2} drop_us=0.00 total_us={:.2}",
                (t1 - t0).as_secs_f64() * 1e6, (t1 - t0).as_secs_f64() * 1e6);
        }
        println!("cg stream {arm_name} bytes={n}");
    } else {"""
    assert old_block in txt, "cg block missing in W3 main.rs"
    txt = txt.replace(anchor, safe_helper + "\n" + anchor).replace(old_block, new_block)
    main_rs.write_text(txt)


def patch_w5(wt: Path) -> None:
    main_rs = wt / "research/w5_candidate/src/main.rs"
    txt = main_rs.read_text()
    safe_helper = """
static PERF_MARK_START: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static PERF_MARK_END: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[inline(never)]
fn emit_mark_start() {
    if std::env::var_os("UPIGZ_MARKS").is_some() {
        let p = (&PERF_MARK_START as *const std::sync::atomic::AtomicU64) as usize;
        eprintln!("stage 0 before\\nstage 1 decode\\nstage 2 after\\nmark {p:#x} 1");
    }
    PERF_MARK_START.store(1, std::sync::atomic::Ordering::SeqCst);
}
#[inline(never)]
fn emit_mark_end() {
    if std::env::var_os("UPIGZ_MARKS").is_some() {
        let p = (&PERF_MARK_END as *const std::sync::atomic::AtomicU64) as usize;
        eprintln!("mark {p:#x} 2");
    }
    PERF_MARK_END.store(2, std::sync::atomic::Ordering::SeqCst);
}
"""
    anchor = "fn cmd_cg(args: &[String]) {"
    old_block = """    if mode == "fresh" {
        let (out, n) = run_fresh(arm, &padded, raw.len(), threads, chunk_bytes).expect("fresh");
        assert_eq!(out.len() as u64, n);
        println!("cg fresh {arm_name} t={threads} bytes={n}");
    } else if mode == "stream" {
        let mut sink = CountingSink(0);
        let mut pools = CandidatePools::default();
        let n = run_stream(arm, &padded, raw.len(), threads, chunk_bytes, &mut sink, &mut pools)
            .expect("stream");
        println!("cg stream {arm_name} t={threads} bytes={n}");
    } else {"""
    new_block = """    if mode == "fresh" {
        let t0 = Instant::now();
        emit_mark_start();
        let (out, n) = run_fresh(arm, &padded, raw.len(), threads, chunk_bytes).expect("fresh");
        emit_mark_end();
        let t1 = Instant::now();
        assert_eq!(out.len() as u64, n);
        drop(out);
        let t2 = Instant::now();
        if std::env::var_os("UPIGZ_EVENTS").is_some() {
            eprintln!("event mode=fresh arm={arm_name} t={threads} bytes={n} call_us={:.2} drop_us={:.2} total_us={:.2}",
                (t1 - t0).as_secs_f64() * 1e6, (t2 - t1).as_secs_f64() * 1e6, (t2 - t0).as_secs_f64() * 1e6);
        }
        println!("cg fresh {arm_name} t={threads} bytes={n}");
    } else if mode == "stream" {
        let mut sink = CountingSink(0);
        let mut pools = CandidatePools::default();
        let t0 = Instant::now();
        emit_mark_start();
        let n = run_stream(arm, &padded, raw.len(), threads, chunk_bytes, &mut sink, &mut pools)
            .expect("stream");
        emit_mark_end();
        let t1 = Instant::now();
        if std::env::var_os("UPIGZ_EVENTS").is_some() {
            eprintln!("event mode=stream arm={arm_name} t={threads} bytes={n} call_us={:.2} drop_us=0.00 total_us={:.2}",
                (t1 - t0).as_secs_f64() * 1e6, (t1 - t0).as_secs_f64() * 1e6);
        }
        println!("cg stream {arm_name} t={threads} bytes={n}");
    } else {"""
    assert old_block in txt, "cg block missing in W5 main.rs"
    txt = txt.replace(anchor, safe_helper + "\n" + anchor).replace(old_block, new_block)
    main_rs.write_text(txt)


def patch_master(wt: Path) -> None:
    main_rs = wt / "src/main.rs"
    txt = main_rs.read_text()
    helper = """
static PERF_MARK_START: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static PERF_MARK_END: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[inline(never)]
fn emit_mark_start() {
    if std::env::var_os("UPIGZ_MARKS").is_some() {
        let p = (&PERF_MARK_START as *const std::sync::atomic::AtomicU64) as usize;
        eprintln!("stage 0 before\\nstage 1 decode\\nstage 2 after\\nmark {p:#x} 1");
    }
    PERF_MARK_START.store(1, std::sync::atomic::Ordering::SeqCst);
}
#[inline(never)]
fn emit_mark_end() {
    if std::env::var_os("UPIGZ_MARKS").is_some() {
        let p = (&PERF_MARK_END as *const std::sync::atomic::AtomicU64) as usize;
        eprintln!("mark {p:#x} 2");
    }
    PERF_MARK_END.store(2, std::sync::atomic::Ordering::SeqCst);
}
"""
    anchor = "fn zcat_mode(a: &[String]) {"
    old1 = """        let o = d
            .run::<u8>(&inp, body as u64 * 8, &mut buf, 0, u64::MAX)
            .unwrap();"""
    new1 = """        let t0 = Instant::now();
        emit_mark_start();
        let o = d
            .run::<u8>(&inp, body as u64 * 8, &mut buf, 0, u64::MAX)
            .unwrap();
        let mut h = crc32fast::Hasher::new();
        h.update(&buf[..o.o]);
        let got_crc = h.finalize();
        emit_mark_end();
        let t1 = Instant::now();
        assert!(o.finished, "the stream ended before its final block");
        assert_eq!(got_crc, want_crc, "CRC-32 mismatch");
        assert_eq!(o.o as u32, want_len, "ISIZE mismatch");
        if std::env::var_os("UPIGZ_EVENTS").is_some() {
            eprintln!("event mode=fresh arm=fast_u8 t=1 bytes={} call_us={:.2}", o.o, (t1 - t0).as_secs_f64() * 1e6);
        }
        std::io::stdout().lock().write_all(&buf[..o.o]).unwrap();
        return;
        #[allow(unreachable_code)]
        let _ = o;"""
    old_par = """    let st = par::stream(
        &inp,
        body,
        flen - 8,
        threads,
        chunk,
        cap,
        std::io::BufWriter::with_capacity(1 << 20, out),
    )
    .unwrap();"""
    new_par = """    let t0 = Instant::now();
    emit_mark_start();
    let st = par::stream(
        &inp,
        body,
        flen - 8,
        threads,
        chunk,
        cap,
        std::io::BufWriter::with_capacity(1 << 20, out),
    )
    .unwrap();
    emit_mark_end();
    let t1 = Instant::now();
    if std::env::var_os("UPIGZ_EVENTS").is_some() {
        eprintln!("event mode=stream arm=par_m0 t={threads} bytes={} call_us={:.2}", st.bytes, (t1 - t0).as_secs_f64() * 1e6);
    }"""
    assert old1 in txt and old_par in txt, "master zcat anchors missing"
    txt = txt.replace(anchor, helper + "\n" + anchor).replace(old1, new1, 1).replace(old_par, new_par, 1)
    main_rs.write_text(txt)


def patch_w5_cc8d(wt: Path) -> None:
    main_rs = wt / "research/w5_candidate/src/main.rs"
    txt = main_rs.read_text()
    safe_helper = """
static PERF_MARK_START: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static PERF_MARK_END: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[inline(never)]
fn emit_mark_start() {
    if std::env::var_os("UPIGZ_MARKS").is_some() {
        let p = (&PERF_MARK_START as *const std::sync::atomic::AtomicU64) as usize;
        eprintln!("stage 0 before\\nstage 1 decode\\nstage 2 after\\nmark {p:#x} 1");
    }
    PERF_MARK_START.store(1, std::sync::atomic::Ordering::SeqCst);
}
#[inline(never)]
fn emit_mark_end() {
    if std::env::var_os("UPIGZ_MARKS").is_some() {
        let p = (&PERF_MARK_END as *const std::sync::atomic::AtomicU64) as usize;
        eprintln!("mark {p:#x} 2");
    }
    PERF_MARK_END.store(2, std::sync::atomic::Ordering::SeqCst);
}
"""
    anchor = "fn cmd_cg(args: &[String]) {"
    old_block = """    if mode == "fresh" {
        if is_split {
            let (out, st) = run_fresh_split_stats(arm, &padded, raw.len(), threads, chunk_bytes)
                .expect("fresh split");
            assert_eq!(out.len() as u64, st.out_bytes);
            println!(
                "cg fresh {arm_name} t={threads} bytes={} split_hits={} barrier_syncs={} prefix_bytes={} suffix_a_bytes={} suffix_b_bytes={} extinct_hits_a={} extinct_hits_b={} fp_fallbacks={} c1_fallbacks={}",
                st.out_bytes, st.split_hits, st.barrier_syncs, st.prefix_bytes, st.suffix_a_bytes,
                st.suffix_b_bytes, st.extinct_hits_a, st.extinct_hits_b, st.fp_fallbacks, st.c1_fallbacks
            );
        } else if is_ht_fresh {
            let (out, st) = run_fresh_ht_stats(&padded, raw.len(), threads, chunk_bytes)
                .expect("fresh ht");
            assert_eq!(out.len() as u64, st.out_bytes);
            println!(
                "cg fresh {arm_name} t={threads} bytes={} chunks_found={} chunks_kept={} extinct_chunks={} fp_recoveries={}",
                st.out_bytes, st.chunks_found, st.chunks_kept, st.extinct_chunks, st.fp_recoveries
            );
        } else {
            let (out, n) = run_fresh(arm, &padded, raw.len(), threads, chunk_bytes).expect("fresh");
            assert_eq!(out.len() as u64, n);
            println!("cg fresh {arm_name} t={threads} bytes={n}");
        }
    } else if mode == "stream" {
        let mut sink = CountingSink(0);
        let mut pools = CandidatePools::default();
        if is_split {
            let st = run_stream_split_stats(arm, &padded, raw.len(), threads, chunk_bytes, &mut sink, &mut pools)
                .expect("stream split");
            println!(
                "cg stream {arm_name} t={threads} bytes={} split_hits={} barrier_syncs={} prefix_bytes={} suffix_a_bytes={} suffix_b_bytes={} extinct_hits_a={} extinct_hits_b={} fp_fallbacks={} c1_fallbacks={}",
                st.out_bytes, st.split_hits, st.barrier_syncs, st.prefix_bytes, st.suffix_a_bytes,
                st.suffix_b_bytes, st.extinct_hits_a, st.extinct_hits_b, st.fp_fallbacks, st.c1_fallbacks
            );
        } else if is_ht_stream {
            let st = run_stream_ht_stats(arm, &padded, raw.len(), threads, chunk_bytes, &mut sink, &mut pools)
                .expect("stream ht");
            println!(
                "cg stream {arm_name} t={threads} bytes={} chunks_found={} chunks_kept={} extinct_chunks={} fp_recoveries={}",
                st.out_bytes, st.chunks_found, st.chunks_kept, st.extinct_chunks, st.fp_recoveries
            );
        } else {
            let n = run_stream(arm, &padded, raw.len(), threads, chunk_bytes, &mut sink, &mut pools)
                .expect("stream");
            println!("cg stream {arm_name} t={threads} bytes={n}");
        }
    } else {"""
    new_block = """    if mode == "fresh" {
        let t0 = Instant::now();
        emit_mark_start();
        let (out, n, stats_str) = if is_split {
            let (out, st) = run_fresh_split_stats(arm, &padded, raw.len(), threads, chunk_bytes)
                .expect("fresh split");
            (out, st.out_bytes, format!(" split_hits={} barrier_syncs={} prefix_bytes={} suffix_a_bytes={} suffix_b_bytes={} extinct_hits_a={} extinct_hits_b={} fp_fallbacks={} c1_fallbacks={}",
                st.split_hits, st.barrier_syncs, st.prefix_bytes, st.suffix_a_bytes,
                st.suffix_b_bytes, st.extinct_hits_a, st.extinct_hits_b, st.fp_fallbacks, st.c1_fallbacks))
        } else if is_ht_fresh {
            let (out, st) = run_fresh_ht_stats(&padded, raw.len(), threads, chunk_bytes)
                .expect("fresh ht");
            (out, st.out_bytes, format!(" chunks_found={} chunks_kept={} extinct_chunks={} fp_recoveries={}",
                st.chunks_found, st.chunks_kept, st.extinct_chunks, st.fp_recoveries))
        } else {
            let (out, n) = run_fresh(arm, &padded, raw.len(), threads, chunk_bytes).expect("fresh");
            (out, n, String::new())
        };
        emit_mark_end();
        let t1 = Instant::now();
        assert_eq!(out.len() as u64, n);
        drop(out);
        let t2 = Instant::now();
        if std::env::var_os("UPIGZ_EVENTS").is_some() {
            eprintln!("event mode=fresh arm={arm_name} t={threads} bytes={n} call_us={:.2} drop_us={:.2} total_us={:.2}",
                (t1 - t0).as_secs_f64() * 1e6, (t2 - t1).as_secs_f64() * 1e6, (t2 - t0).as_secs_f64() * 1e6);
        }
        println!("cg fresh {arm_name} t={threads} bytes={n}{stats_str}");
    } else if mode == "stream" {
        let mut sink = CountingSink(0);
        let mut pools = CandidatePools::default();
        let t0 = Instant::now();
        emit_mark_start();
        let (n, stats_str) = if is_split {
            let st = run_stream_split_stats(arm, &padded, raw.len(), threads, chunk_bytes, &mut sink, &mut pools)
                .expect("stream split");
            (st.out_bytes, format!(" split_hits={} barrier_syncs={} prefix_bytes={} suffix_a_bytes={} suffix_b_bytes={} extinct_hits_a={} extinct_hits_b={} fp_fallbacks={} c1_fallbacks={}",
                st.split_hits, st.barrier_syncs, st.prefix_bytes, st.suffix_a_bytes,
                st.suffix_b_bytes, st.extinct_hits_a, st.extinct_hits_b, st.fp_fallbacks, st.c1_fallbacks))
        } else if is_ht_stream {
            let st = run_stream_ht_stats(arm, &padded, raw.len(), threads, chunk_bytes, &mut sink, &mut pools)
                .expect("stream ht");
            (st.out_bytes, format!(" chunks_found={} chunks_kept={} extinct_chunks={} fp_recoveries={}",
                st.chunks_found, st.chunks_kept, st.extinct_chunks, st.fp_recoveries))
        } else {
            let n = run_stream(arm, &padded, raw.len(), threads, chunk_bytes, &mut sink, &mut pools)
                .expect("stream");
            (n, String::new())
        };
        emit_mark_end();
        let t1 = Instant::now();
        if std::env::var_os("UPIGZ_EVENTS").is_some() {
            eprintln!("event mode=stream arm={arm_name} t={threads} bytes={n} call_us={:.2} drop_us=0.00 total_us={:.2}",
                (t1 - t0).as_secs_f64() * 1e6, (t1 - t0).as_secs_f64() * 1e6);
        }
        println!("cg stream {arm_name} t={threads} bytes={n}{stats_str}");
    } else {"""
    assert old_block in txt, "cg block missing in W5 cc8d2643 main.rs"
    txt = txt.replace(anchor, safe_helper + "\n" + anchor).replace(old_block, new_block)
    main_rs.write_text(txt)


def main() -> int:
    import sys
    only = None
    if "--only" in sys.argv:
        only = sys.argv[sys.argv.index("--only") + 1]
    specs = [
        ("traced-master", "7e092a6ea42377f0f127aa970f9f35c1b10dabfc", patch_master, "Cargo.toml"),
        ("traced-w3", "ca4c8a7ccd3d912e8ec756021af84e4e25f09c7d", patch_w3, "research/integration_candidate/Cargo.toml"),
        ("traced-w5", "96a08150cda708c32002a90ea0023eeb57172a30", patch_w5, "research/w5_candidate/Cargo.toml"),
        ("traced-w5-cc8d", "cc8d264347bedfdbda8453a08cd823c16d9fecdf", patch_w5_cc8d, "research/w5_candidate/Cargo.toml"),
    ]
    for name, sha, patch_fn, manifest in specs:
        if only and name != only:
            continue
        wt = WT / name
        print(f"[traced] preparing {wt} @ {sha[:8]}")
        reset_wt(wt, sha)
        patch_fn(wt)
        run(["cargo", "build", "--release", "--manifest-path", str(wt / manifest), "--target-dir", str(wt / "target")], env_extra=COMMON_ENV)
        print(f"[traced] built {name} OK")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
