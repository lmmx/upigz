#!/usr/bin/env python3
"""Live stage-occupancy & wait-attribution probe for published upigz 0.1.5.

Compiles a disposable copy of exact 0.1.5 with low-overhead per-thread Instant accumulators
in `src/decode/stream.rs` (zero heap allocations on hot paths; merged only on thread exit)
and runs:
  1. Stage occupancy across threads {1, 4, 9, 10, 16, 20} on wd-256 and silesia (plus wd-race if present).
  2. Controlled N vs N+1 oversubscription checks via `taskset` on the 4-vCPU VM:
       - taskset -c 0-1 (2 CPUs): T=1 (2 runnable) vs T=2 (3 runnable)
       - taskset -c 0-2 (3 CPUs): T=2 (3 runnable) vs T=3 (4 runnable)
       - taskset -c 0-3 (4 CPUs): T=3 (4 runnable) vs T=4 (5 runnable)
     Because 0.1.5 `stream.rs` spawns `threads` workers + 1 caller = `threads + 1` runnable threads.
  3. Uninstrumented `strace -f -c` syscall profile at {1, 4, 10, 16, 20}T on wd-256 and silesia.
"""

import argparse
import json
import os
import re
import shutil
import statistics
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
HERE = Path(__file__).resolve().parent
CACHE = Path(os.environ.get("XDG_CACHE_HOME", str(Path.home() / ".cache"))) / "upigz" / "scaling-0.1.5"
WORK = Path(os.environ.get("TMPDIR", "/tmp")) / "upigz-scaling-probes"
EV = HERE / "evidence"


def patch_stream_rs(text: str) -> str:
    # Add trace accumulator structs right after `use std::sync::{Condvar, Mutex};`
    header_inject = """use std::time::Instant;
#[derive(Default)]
struct TraceWorker {
    start_ns: u64,
    go_on_ns: u64,
    replay_ns: u64,
    drain_ns: u64,
    lock_wait_ns: u64,
    cv_tok_ns: u64,
    cv_out_ns: u64,
    cv_tail_ns: u64,
    cv_other_ns: u64,
    n_start: u64,
    n_go_on: u64,
    n_replay: u64,
    n_cv_wake: u64,
}
#[derive(Default)]
struct TraceReport {
    pipeline_ns: u64,
    caller_write_ns: u64,
    caller_head_ns: u64,
    caller_lock_wait_ns: u64,
    caller_cv_wait_ns: u64,
    caller_head_stolen: u64,
    caller_writes: u64,
    tok_cap: usize,
    out_cap: usize,
    n_chunks: usize,
    workers_spawned: usize,
    workers: Vec<TraceWorker>,
}
fn trace_enabled() -> bool {
    std::env::var_os("UPIGZ_TRACE").is_some()
}
"""
    old = "use std::sync::{Condvar, Mutex};"
    assert old in text
    text = text.replace(old, old + "\n" + header_inject, 1)

    # Inject worker trace collector in `pipeline`
    old = "    let cv = Condvar::new();"
    new = """    let cv = Condvar::new();
    let trace_workers: Mutex<Vec<TraceWorker>> = Mutex::new(Vec::new());
    let pipe_t0 = Instant::now();
    let mut caller_write_ns = 0u64;
    let mut caller_head_ns = 0u64;
    let mut caller_lock_wait_ns = 0u64;
    let mut caller_cv_wait_ns = 0u64;
    let mut caller_head_stolen = 0u64;
    let mut caller_writes = 0u64;
    let mut spawned_count = 0usize;"""
    assert old in text
    text = text.replace(old, new, 1)

    # Replace `take` closure to track lock wait, drain time, and cv wait reason
    old = """    let take = |local_p1: &mut Option<Pass1Scratch>| {
        let mut st = shared.lock().unwrap();
        loop {
            let seq_before = st.seq;
            let further = if st.fatal.is_none() {
                st.drain(s, tok_cap, chunk)
            } else {
                None
            };"""
    new = """    let take = |local_p1: &mut Option<Pass1Scratch>, tw: &mut TraceWorker| {
        let lt0 = Instant::now();
        let mut st = shared.lock().unwrap();
        tw.lock_wait_ns += lt0.elapsed().as_nanos() as u64;
        loop {
            let dt0 = Instant::now();
            let seq_before = st.seq;
            let further = if st.fatal.is_none() {
                st.drain(s, tok_cap, chunk)
            } else {
                None
            };
            tw.drain_ns += dt0.elapsed().as_nanos() as u64;"""
    assert old in text
    text = text.replace(old, new, 1)

    old = "            st = cv.wait(st).unwrap();\n        }\n    };"
    new = """            let reason = if st.dispatched || st.next >= n {
                0u8 // tail_drain
            } else if st.outs_in_flight >= out_cap && !st.replays.is_empty() {
                1u8 // out_cap
            } else if st.toks_in_flight >= tok_cap || st.commits.len() >= tok_cap {
                2u8 // tok_cap
            } else {
                3u8 // other
            };
            let wt0 = Instant::now();
            st = cv.wait(st).unwrap();
            let wd = wt0.elapsed().as_nanos() as u64;
            tw.n_cv_wake += 1;
            match reason {
                0 => tw.cv_tail_ns += wd,
                1 => tw.cv_out_ns += wd,
                2 => tw.cv_tok_ns += wd,
                _ => tw.cv_other_ns += wd,
            }
        }
    };"""
    assert old in text
    text = text.replace(old, new, 1)

    # Instrument worker loop
    old = """        let mut local_p1: Option<Pass1Scratch> = None;
        loop {
            match take(&mut local_p1) {
                Work::Done => {
                    alarm.disarm();
                    break;
                }
                Work::GoOn(mut c, stop) => {"""
    new = """        let mut local_p1: Option<Pass1Scratch> = None;
        let mut tw = TraceWorker::default();
        loop {
            match take(&mut local_p1, &mut tw) {
                Work::Done => {
                    trace_workers.lock().unwrap().push(tw);
                    alarm.disarm();
                    break;
                }
                Work::GoOn(mut c, stop) => {
                    let wt0 = Instant::now();
                    tw.n_go_on += 1;"""
    assert old in text
    text = text.replace(old, new, 1)

    old = """                    let mut st = shared.lock().unwrap();
                    st.continuing = false;"""
    new = """                    tw.go_on_ns += wt0.elapsed().as_nanos() as u64;
                    let lt0 = Instant::now();
                    let mut st = shared.lock().unwrap();
                    tw.lock_wait_ns += lt0.elapsed().as_nanos() as u64;
                    st.continuing = false;"""
    assert old in text
    text = text.replace(old, new, 1)

    old = """                Work::Replay(r, mut out) => {
                    let len = r.tok.out_len;"""
    new = """                Work::Replay(r, mut out) => {
                    let wt0 = Instant::now();
                    tw.n_replay += 1;
                    let len = r.tok.out_len;"""
    assert old in text
    text = text.replace(old, new, 1)

    old = """                    let mut st = shared.lock().unwrap();
                    return_tok(&mut st.toks, r.tok, tok_cap, chunk);"""
    new = """                    tw.replay_ns += wt0.elapsed().as_nanos() as u64;
                    let lt0 = Instant::now();
                    let mut st = shared.lock().unwrap();
                    tw.lock_wait_ns += lt0.elapsed().as_nanos() as u64;
                    return_tok(&mut st.toks, r.tok, tok_cap, chunk);"""
    assert old in text
    text = text.replace(old, new, 1)

    old = """                Work::Start(start, stop, mut tok, phi_opt) => {
                    #[cfg(test)]"""
    new = """                Work::Start(start, stop, mut tok, phi_opt) => {
                    let wt0 = Instant::now();
                    tw.n_start += 1;
                    #[cfg(test)]"""
    assert old in text
    text = text.replace(old, new, 1)

    old = """                    let mut st = shared.lock().unwrap();
                    // (it is no longer there if an earlier chunk ran past it, or ended the member)"""
    new = """                    tw.start_ns += wt0.elapsed().as_nanos() as u64;
                    let lt0 = Instant::now();
                    let mut st = shared.lock().unwrap();
                    tw.lock_wait_ns += lt0.elapsed().as_nanos() as u64;
                    // (it is no longer there if an earlier chunk ran past it, or ended the member)"""
    assert old in text
    text = text.replace(old, new, 1)

    # Record spawned_count and caller loop timings
    old = """        if started == 0 {
            shared.lock().unwrap().fatal.get_or_insert(NO_THREAD);
        }"""
    new = """        spawned_count = started;
        if started == 0 {
            shared.lock().unwrap().fatal.get_or_insert(NO_THREAD);
        }"""
    assert old in text
    text = text.replace(old, new, 1)

    old = """            let task = {
                let mut st = shared.lock().unwrap();"""
    new = """            let task = {
                let clt0 = Instant::now();
                let mut st = shared.lock().unwrap();
                caller_lock_wait_ns += clt0.elapsed().as_nanos() as u64;"""
    assert old in text
    text = text.replace(old, new, 1)

    old = "                    st = cv.wait(st).unwrap();\n                }\n            };"
    new = """                    let cwt0 = Instant::now();
                    st = cv.wait(st).unwrap();
                    caller_cv_wait_ns += cwt0.elapsed().as_nanos() as u64;
                }
            };"""
    assert old in text
    text = text.replace(old, new, 1)

    old = """                CallerTask::Write(job) => {
                    let wrote = sink.write_all(&job.out[..job.len]);
                    let mut st = shared.lock().unwrap();"""
    new = """                CallerTask::Write(job) => {
                    let cwt0 = Instant::now();
                    let wrote = sink.write_all(&job.out[..job.len]);
                    caller_write_ns += cwt0.elapsed().as_nanos() as u64;
                    caller_writes += 1;
                    let clt0 = Instant::now();
                    let mut st = shared.lock().unwrap();
                    caller_lock_wait_ns += clt0.elapsed().as_nanos() as u64;"""
    assert old in text
    text = text.replace(old, new, 1)

    old = """                CallerTask::HeadReplay(r) => {
                    let len = r.tok.out_len;
                    let crc = replay_to_sink(&r.tok, &r.window, r.hist, &mut head_buf, sink);
                    let mut st = shared.lock().unwrap();"""
    new = """                CallerTask::HeadReplay(r) => {
                    let cwt0 = Instant::now();
                    let len = r.tok.out_len;
                    let crc = replay_to_sink(&r.tok, &r.window, r.hist, &mut head_buf, sink);
                    caller_head_ns += cwt0.elapsed().as_nanos() as u64;
                    caller_head_stolen += 1;
                    let clt0 = Instant::now();
                    let mut st = shared.lock().unwrap();
                    caller_lock_wait_ns += clt0.elapsed().as_nanos() as u64;"""
    assert old in text
    text = text.replace(old, new, 1)

    old = "    stats.chunks_kept += st.kept;\n    stats.fp_recoveries += st.recoveries;\n    Ok(())"
    new = """    let pipe_ns = pipe_t0.elapsed().as_nanos() as u64;
    if trace_enabled() {
        let workers = trace_workers.into_inner().unwrap();
        let rep = TraceReport {
            pipeline_ns: pipe_ns,
            caller_write_ns,
            caller_head_ns,
            caller_lock_wait_ns,
            caller_cv_wait_ns,
            caller_head_stolen,
            caller_writes,
            tok_cap,
            out_cap,
            n_chunks: n,
            workers_spawned: spawned_count,
            workers,
        };
        let sum_w = |f: fn(&TraceWorker) -> u64| -> u64 { rep.workers.iter().map(f).sum() };
        eprintln!(
            "{{\\"type\\":\\"pipeline\\",\\"pipe_ns\\":{},\\"n_chunks\\":{},\\"workers\\":{},\\"tok_cap\\":{},\\"out_cap\\":{},\\"start_ns\\":{},\\"go_on_ns\\":{},\\"replay_ns\\":{},\\"drain_ns\\":{},\\"w_lock_wait_ns\\":{},\\"cv_tok_ns\\":{},\\"cv_out_ns\\":{},\\"cv_tail_ns\\":{},\\"cv_other_ns\\":{},\\"n_start\\":{},\\"n_go_on\\":{},\\"n_replay\\":{},\\"n_cv_wake\\":{},\\"c_write_ns\\":{},\\"c_head_ns\\":{},\\"c_lock_wait_ns\\":{},\\"c_cv_wait_ns\\":{},\\"c_head_stolen\\":{},\\"c_writes\\":{}}}",
            rep.pipeline_ns,
            rep.n_chunks,
            rep.workers_spawned,
            rep.tok_cap,
            rep.out_cap,
            sum_w(|w| w.start_ns),
            sum_w(|w| w.go_on_ns),
            sum_w(|w| w.replay_ns),
            sum_w(|w| w.drain_ns),
            sum_w(|w| w.lock_wait_ns),
            sum_w(|w| w.cv_tok_ns),
            sum_w(|w| w.cv_out_ns),
            sum_w(|w| w.cv_tail_ns),
            sum_w(|w| w.cv_other_ns),
            sum_w(|w| w.n_start),
            sum_w(|w| w.n_go_on),
            sum_w(|w| w.n_replay),
            sum_w(|w| w.n_cv_wake),
            rep.caller_write_ns,
            rep.caller_head_ns,
            rep.caller_lock_wait_ns,
            rep.caller_cv_wait_ns,
            rep.caller_head_stolen,
            rep.caller_writes,
        );
    }
    stats.chunks_kept += st.kept;
    stats.fp_recoveries += st.recoveries;
    Ok(())"""
    assert old in text
    text = text.replace(old, new, 1)
    return text


def patch_mod_rs(text: str) -> str:
    old = """            let starts = searches
                .find_chunks(threads, one_member && stats.stretches == 1)?
                .ok_or(SEVERAL_MEMBERS)?;"""
    new = """            let ft0 = std::time::Instant::now();
            let om = one_member && stats.stretches == 1;
            let starts = searches
                .find_chunks(threads, om)?
                .ok_or(SEVERAL_MEMBERS)?;
            let find_ns = ft0.elapsed().as_nanos() as u64;
            if std::env::var_os("UPIGZ_TRACE").is_some() {
                eprintln!("{{\\"type\\":\\"finder\\",\\"find_ns\\":{},\\"chunks\\":{},\\"one_member\\":{},\\"chunk_bytes\\":{}}}", find_ns, starts.len() - 1, om, chunk);
            }"""
    assert old in text
    return text.replace(old, new, 1)


def build_trace_bins():
    # 1. Instrumented binary
    d = WORK / "trace_crate"
    if d.exists():
        shutil.rmtree(d)
    d.mkdir(parents=True)
    for item in ("Cargo.toml", "Cargo.lock", "src"):
        src = ROOT / item
        dst = d / item
        if src.is_dir():
            shutil.copytree(src, dst)
        else:
            shutil.copy2(src, dst)
    (d / "src" / "decode" / "stream.rs").write_text(patch_stream_rs((d / "src" / "decode" / "stream.rs").read_text()))
    (d / "src" / "decode" / "mod.rs").write_text(patch_mod_rs((d / "src" / "decode" / "mod.rs").read_text()))

    bin_dir = d / "src" / "bin"
    bin_dir.mkdir(exist_ok=True)
    driver = """use std::io::{self, Write};
use std::time::Instant;
use upigz::{Decoder, Input};
fn main() {
    let args: Vec<_> = std::env::args().collect();
    let input = Input::open(&args[1]).unwrap();
    let threads: usize = args[2].parse().unwrap();
    let mut dec = Decoder::new().threads(threads);
    let mut sink = io::sink();
    let t0 = Instant::now();
    let n = dec.decode_to(&input, &mut sink).unwrap();
    let wall_ns = t0.elapsed().as_nanos() as u64;
    drop(dec);
    let _ = writeln!(io::stderr(), "{{\\"type\\":\\"total\\",\\"bytes\\":{},\\"wall_ns\\":{},\\"threads\\":{}}}", n, wall_ns, threads);
}
"""
    (bin_dir / "trace_driver.rs").write_text(driver)
    env = os.environ.copy()
    env["RUSTFLAGS"] = "-C target-cpu=x86-64-v3"
    subprocess.run(
        ["cargo", "build", "--release", "--locked", "--bin", "trace_driver", "--target-dir", str(WORK / "target-trace")],
        cwd=d,
        env=env,
        check=True,
    )

    # 2. Clean uninstrumented 0.1.5 CLI for strace / taskset timing
    clean_bin = WORK / "target-clean" / "release" / "upigz"
    if not clean_bin.exists():
        cd = WORK / "clean_crate"
        if cd.exists():
            shutil.rmtree(cd)
        cd.mkdir(parents=True)
        for item in ("Cargo.toml", "Cargo.lock", "src"):
            src = ROOT / item
            dst = cd / item
            if src.is_dir():
                shutil.copytree(src, dst)
            else:
                shutil.copy2(src, dst)
        subprocess.run(
            ["cargo", "build", "--release", "--locked", "--bin", "upigz", "--target-dir", str(WORK / "target-clean")],
            cwd=cd,
            env=env,
            check=True,
        )
    return WORK / "target-trace" / "release" / "trace_driver", clean_bin


def parse_trace(stderr: str):
    objs = [json.loads(l) for l in stderr.splitlines() if l.strip().startswith("{")]
    out = {}
    for o in objs:
        out[o["type"]] = o
    return out


def run_stage_traces(trace_bin):
    results = []
    corpora = [("wd-256", CACHE / "wd-256.gz"), ("silesia", CACHE / "silesia.gz")]
    for name, path in corpora:
        for t in (4, 9, 10, 16, 20):
            runs = []
            env = os.environ.copy()
            env["UPIGZ_TRACE"] = "1"
            for _ in range(3):
                p = subprocess.run([str(trace_bin), str(path), str(t)], capture_output=True, text=True, env=env, check=True)
                runs.append(parse_trace(p.stderr))
            # Pick median total wall run
            runs.sort(key=lambda r: r["total"]["wall_ns"])
            med = runs[len(runs) // 2]
            pl = med["pipeline"]
            fn = med["finder"]
            tot = med["total"]
            pipe_ms = pl["pipe_ns"] / 1e6
            w_cnt = pl["workers"]
            denom = pipe_ms * w_cnt
            row = {
                "corpus": name,
                "threads": t,
                "chunk_bytes": fn["chunk_bytes"],
                "one_member": fn["one_member"],
                "n_chunks": pl["n_chunks"],
                "workers_spawned": pl["workers"],
                "tok_cap": pl["tok_cap"],
                "out_cap": pl["out_cap"],
                "total_wall_ms": round(tot["wall_ns"] / 1e6, 3),
                "finder_ms": round(fn["find_ns"] / 1e6, 3),
                "finder_pct": round(100.0 * fn["find_ns"] / tot["wall_ns"], 2),
                "pipeline_ms": round(pipe_ms, 3),
                "worker_start_ms": round(pl["start_ns"] / 1e6, 3),
                "worker_go_on_ms": round(pl["go_on_ns"] / 1e6, 3),
                "worker_replay_ms": round(pl["replay_ns"] / 1e6, 3),
                "worker_drain_lock_ms": round(pl["drain_ns"] / 1e6, 3),
                "worker_lock_wait_ms": round(pl["w_lock_wait_ns"] / 1e6, 3),
                "cv_tok_wait_ms": round(pl["cv_tok_ns"] / 1e6, 3),
                "cv_out_wait_ms": round(pl["cv_out_ns"] / 1e6, 3),
                "cv_tail_wait_ms": round(pl["cv_tail_ns"] / 1e6, 3),
                "cv_other_wait_ms": round(pl["cv_other_ns"] / 1e6, 3),
                "n_cv_wake": pl["n_cv_wake"],
                "caller_write_ms": round(pl["c_write_ns"] / 1e6, 3),
                "caller_head_ms": round(pl["c_head_ns"] / 1e6, 3),
                "caller_lock_wait_ms": round(pl["c_lock_wait_ns"] / 1e6, 3),
                "caller_cv_wait_ms": round(pl["c_cv_wait_ns"] / 1e6, 3),
                "caller_head_stolen": pl["c_head_stolen"],
                "caller_writes": pl["c_writes"],
                "worker_useful_pct": round(100.0 * (pl["start_ns"] + pl["go_on_ns"] + pl["replay_ns"]) / (pl["pipe_ns"] * w_cnt), 2) if denom else 0,
                "worker_cv_tail_pct": round(100.0 * pl["cv_tail_ns"] / (pl["pipe_ns"] * w_cnt), 2) if denom else 0,
                "worker_cv_out_pct": round(100.0 * pl["cv_out_ns"] / (pl["pipe_ns"] * w_cnt), 2) if denom else 0,
                "worker_cv_tok_pct": round(100.0 * pl["cv_tok_ns"] / (pl["pipe_ns"] * w_cnt), 2) if denom else 0,
                "worker_lock_pct": round(100.0 * (pl["drain_ns"] + pl["w_lock_wait_ns"]) / (pl["pipe_ns"] * w_cnt), 2) if denom else 0,
            }
            results.append(row)
            print(
                f"{name:7s} T={t:2d} ({row['chunk_bytes']//1024:4d}K) wall={row['total_wall_ms']:6.2f}ms "
                f"find={row['finder_ms']:5.2f}ms ({row['finder_pct']:4.1f}%) pipe={row['pipeline_ms']:6.2f}ms | "
                f"w_busy={row['worker_useful_pct']:5.1f}% tail={row['worker_cv_tail_pct']:4.1f}% "
                f"out={row['worker_cv_out_pct']:4.1f}% tok={row['worker_cv_tok_pct']:4.1f}% lock={row['worker_lock_pct']:4.1f}% | "
                f"stolen={row['caller_head_stolen']:2d} wakes={row['n_cv_wake']:4d}",
                flush=True,
            )
    return results


def run_taskset_cliff(clean_bin):
    # Measure clean wall time + CPU time on 0.1.5 CLI writing to /dev/null under exact CPU pinning
    # to test N vs N+1 runnable threads (because stream.rs spawns T workers + 1 caller = T+1).
    cases = [
        ("0-1", 2, 1),
        ("0-1", 2, 2),
        ("0-2", 3, 2),
        ("0-2", 3, 3),
        ("0-3", 4, 3),
        ("0-3", 4, 4),
    ]
    out = []
    for mask, n_cpus, t in cases:
        for name in ("wd-256", "silesia"):
            path = CACHE / f"{name}.gz"
            walls = []
            cpus = []
            for _ in range(7):
                p = subprocess.run(
                    [
                        "python3",
                        "-c",
                        (
                            "import subprocess, time, resource, sys\n"
                            "t0=time.perf_counter_ns()\n"
                            "r=subprocess.run(sys.argv[1:], stdout=subprocess.DEVNULL, check=True)\n"
                            "dt=time.perf_counter_ns()-t0\n"
                            "u=resource.getrusage(resource.RUSAGE_CHILDREN)\n"
                            "cpu=int((u.ru_utime+u.ru_stime)*1e9)\n"
                            "print(dt, cpu)\n"
                        ),
                        "taskset",
                        "-c",
                        mask,
                        str(clean_bin),
                        "-p",
                        str(t),
                        "-d",
                        "-c",
                        str(path),
                    ],
                    capture_output=True,
                    text=True,
                    check=True,
                )
                w, c = map(int, p.stdout.strip().split())
                walls.append(w)
                cpus.append(c)
            mw = statistics.median(walls) / 1e6
            mc = statistics.median(cpus) / 1e6
            row = {
                "corpus": name,
                "mask": mask,
                "pinned_cpus": n_cpus,
                "threads_arg": t,
                "runnable_threads": t + 1,
                "oversub": (t + 1) > n_cpus,
                "wall_ms": round(mw, 3),
                "cpu_ms": round(mc, 3),
                "eff_cpus": round(mc / mw, 3),
            }
            out.append(row)
            print(
                f"PIN {mask} ({n_cpus} CPU) {name:7s} T={t} (run={t+1}{'*' if row['oversub'] else ' '}) "
                f"wall={mw:6.2f}ms cpu={mc:6.1f}ms eff={row['eff_cpus']:.2f}",
                flush=True,
            )
    return out


def run_strace(clean_bin):
    out = []
    for name in ("wd-256", "silesia"):
        path = CACHE / f"{name}.gz"
        for t in (1, 4, 10, 16, 20):
            p = subprocess.run(
                ["strace", "-f", "-c", "-e", "trace=futex,clone3,mmap,munmap,mremap", str(clean_bin), "-p", str(t), "-d", "-c", str(path)],
                stdout=subprocess.DEVNULL,
                stderr=subprocess.PIPE,
                text=True,
            )
            counts = {}
            for line in p.stderr.splitlines():
                parts = line.split()
                if len(parts) >= 5 and parts[-1] in ("futex", "clone3", "mmap", "munmap", "mremap", "total"):
                    calls = int(parts[3])
                    errors = int(parts[4]) if len(parts) >= 6 and parts[4].isdigit() else 0
                    counts[parts[-1]] = {"calls": calls, "errors": errors}
            row = {"corpus": name, "threads": t, "syscalls": counts}
            out.append(row)
            print(f"STRACE {name:7s} T={t:2d}: {counts}", flush=True)
    return out


def main():
    p = argparse.ArgumentParser()
    p.add_argument("mode", choices=["all", "trace", "cliff", "strace"])
    args = p.parse_args()
    trace_bin, clean_bin = build_trace_bins()
    EV.mkdir(parents=True, exist_ok=True)
    out = {"schema": "upigz-stage-trace/v1"}
    if args.mode in ("all", "trace"):
        print("\n=== Stage Occupancy & Wait Attribution (0.1.5) ===", flush=True)
        out["stage_traces"] = run_stage_traces(trace_bin)
    if args.mode in ("all", "cliff"):
        print("\n=== Controlled N vs N+1 Oversubscription Cliff (taskset) ===", flush=True)
        out["taskset_cliff"] = run_taskset_cliff(clean_bin)
    if args.mode in ("all", "strace"):
        print("\n=== Syscall Profile (strace -f -c) ===", flush=True)
        out["strace"] = run_strace(clean_bin)
    dest = EV / "stage_traces_0_1_5.json"
    dest.write_text(json.dumps(out, indent=2) + "\n")
    print(f"Wrote {dest}", flush=True)


if __name__ == "__main__":
    main()
