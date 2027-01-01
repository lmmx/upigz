#!/usr/bin/env python3
"""Build and run an isolated phase-cost probe from exact source commit without modifying src/.

Measures at t = 1, 2, 3, 4 on wd-256 and silesia (stream and fresh):
  - finder_wall_ms (Searches::find_chunks barrier)
  - total_wall_ms, total_cpu_ms
  - pass1_start_ms (sum across threads), pass1_start_count
  - pass1_goon_ms (sum across threads), pass1_goon_count
  - commit_ms (finalize_cmds + carry.try_pass / resolve_phi_valid)
  - replay_worker_ms (sum across threads), replay_worker_count
  - replay_head_ms (calling-thread striped replay_to_sink), replay_head_count
  - work_inflation_vs_direct (total_cpu_ms / direct_1t_cpu_ms)
  - first_commit_ms (head-of-line wait before first chunk ready for replay)
  - last_pass1_ms (when final Pass-1 job ends)
"""

import json
import os
import shutil
import subprocess
import sys
import tempfile

PROBE_MOD = r"""
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

#[derive(Default)]
pub struct PhaseCounters {
    pub origin_ns: AtomicU64,
    pub finder_wall_ns: AtomicU64,
    pub chunks_found: AtomicU64,
    pub chunks_kept: AtomicU64,
    pub fp_recoveries: AtomicU64,
    pub p1_start_ns: AtomicU64,
    pub p1_start_n: AtomicU64,
    pub p1_goon_ns: AtomicU64,
    pub p1_goon_n: AtomicU64,
    pub commit_ns: AtomicU64,
    pub commit_n: AtomicU64,
    pub replay_w_ns: AtomicU64,
    pub replay_w_n: AtomicU64,
    pub replay_h_ns: AtomicU64,
    pub replay_h_n: AtomicU64,
    pub first_commit_ns: AtomicU64,
    pub last_p1_ns: AtomicU64,
}

static ORIGIN: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
pub static COUNTERS: PhaseCounters = PhaseCounters {
    origin_ns: AtomicU64::new(0),
    finder_wall_ns: AtomicU64::new(0),
    chunks_found: AtomicU64::new(0),
    chunks_kept: AtomicU64::new(0),
    fp_recoveries: AtomicU64::new(0),
    p1_start_ns: AtomicU64::new(0),
    p1_start_n: AtomicU64::new(0),
    p1_goon_ns: AtomicU64::new(0),
    p1_goon_n: AtomicU64::new(0),
    commit_ns: AtomicU64::new(0),
    commit_n: AtomicU64::new(0),
    replay_w_ns: AtomicU64::new(0),
    replay_w_n: AtomicU64::new(0),
    replay_h_ns: AtomicU64::new(0),
    replay_h_n: AtomicU64::new(0),
    first_commit_ns: AtomicU64::new(0),
    last_p1_ns: AtomicU64::new(0),
};

pub fn reset() {
    let _ = ORIGIN.get_or_init(Instant::now);
    let now = ORIGIN.get().unwrap().elapsed().as_nanos() as u64;
    COUNTERS.origin_ns.store(now, Ordering::Relaxed);
    COUNTERS.finder_wall_ns.store(0, Ordering::Relaxed);
    COUNTERS.chunks_found.store(0, Ordering::Relaxed);
    COUNTERS.chunks_kept.store(0, Ordering::Relaxed);
    COUNTERS.fp_recoveries.store(0, Ordering::Relaxed);
    COUNTERS.p1_start_ns.store(0, Ordering::Relaxed);
    COUNTERS.p1_start_n.store(0, Ordering::Relaxed);
    COUNTERS.p1_goon_ns.store(0, Ordering::Relaxed);
    COUNTERS.p1_goon_n.store(0, Ordering::Relaxed);
    COUNTERS.commit_ns.store(0, Ordering::Relaxed);
    COUNTERS.commit_n.store(0, Ordering::Relaxed);
    COUNTERS.replay_w_ns.store(0, Ordering::Relaxed);
    COUNTERS.replay_w_n.store(0, Ordering::Relaxed);
    COUNTERS.replay_h_ns.store(0, Ordering::Relaxed);
    COUNTERS.replay_h_n.store(0, Ordering::Relaxed);
    COUNTERS.first_commit_ns.store(0, Ordering::Relaxed);
    COUNTERS.last_p1_ns.store(0, Ordering::Relaxed);
}

#[inline]
pub fn rel_ns() -> u64 {
    let o = ORIGIN.get_or_init(Instant::now);
    (o.elapsed().as_nanos() as u64).saturating_sub(COUNTERS.origin_ns.load(Ordering::Relaxed))
}
"""

MAIN_RS = r"""
use std::env;
use std::io;
use std::time::Instant;
use upigz::{Decoder, Input};

extern "C" {
    fn getrusage(who: i32, usage: *mut [i64; 18]) -> i32;
}

fn cpu_us() -> u64 {
    let mut ru = [0i64; 18];
    let rc = unsafe { getrusage(0, &mut ru) };
    assert_eq!(rc, 0);
    (ru[0] as u64) * 1_000_000 + (ru[1] as u64) + (ru[2] as u64) * 1_000_000 + (ru[3] as u64)
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let path = &args[1];
    let threads: usize = args[2].parse().unwrap();
    let contract = &args[3];
    let input = Input::open(path).unwrap();
    let mut dec = Decoder::new().threads(threads);

    // Warmup
    let _ = match contract.as_str() {
        "stream" => dec.decode_to(&input, io::sink()).unwrap(),
        "fresh" => dec.decode(&input).unwrap().len() as u64,
        _ => panic!(),
    };

    let mut rows = Vec::new();
    for _ in 0..5 {
        upigz::phase_reset();
        let c0 = cpu_us();
        let t0 = Instant::now();
        let n = match contract.as_str() {
            "stream" => dec.decode_to(&input, io::sink()).unwrap(),
            "fresh" => dec.decode(&input).unwrap().len() as u64,
            _ => panic!(),
        };
        let wall_ms = t0.elapsed().as_secs_f64() * 1e3;
        let cpu_ms = (cpu_us() - c0) as f64 / 1e3;
        let json = upigz::phase_json(n, wall_ms, cpu_ms);
        rows.push(json);
    }
    println!("[{}]", rows.join(","));
}
"""


def patch_src(probe_dir: str):
    lib_rs = os.path.join(probe_dir, "src", "lib.rs")
    txt = open(lib_rs).read()
    txt = txt + "\npub mod phase_probe;\npub fn phase_reset() { phase_probe::reset(); }\n" + \
          "pub fn phase_json(n: u64, wall_ms: f64, cpu_ms: f64) -> String {\n" + \
          "  use std::sync::atomic::Ordering;\n" + \
          "  let c = &phase_probe::COUNTERS;\n" + \
          "  format!(\"{{\\\"bytes\\\":{},\\\"wall_ms\\\":{:.3},\\\"cpu_ms\\\":{:.3},\\\"finder_wall_ms\\\":{:.3},\\\"chunks_found\\\":{},\\\"chunks_kept\\\":{},\\\"fp_recoveries\\\":{},\\\"p1_start_ms\\\":{:.3},\\\"p1_start_n\\\":{},\\\"p1_goon_ms\\\":{:.3},\\\"p1_goon_n\\\":{},\\\"commit_ms\\\":{:.3},\\\"commit_n\\\":{},\\\"replay_w_ms\\\":{:.3},\\\"replay_w_n\\\":{},\\\"replay_h_ms\\\":{:.3},\\\"replay_h_n\\\":{},\\\"first_commit_ms\\\":{:.3},\\\"last_p1_ms\\\":{:.3}}}\",\n" + \
          "    n, wall_ms, cpu_ms, c.finder_wall_ns.load(Ordering::Relaxed) as f64 / 1e6,\n" + \
          "    c.chunks_found.load(Ordering::Relaxed), c.chunks_kept.load(Ordering::Relaxed), c.fp_recoveries.load(Ordering::Relaxed),\n" + \
          "    c.p1_start_ns.load(Ordering::Relaxed) as f64 / 1e6, c.p1_start_n.load(Ordering::Relaxed),\n" + \
          "    c.p1_goon_ns.load(Ordering::Relaxed) as f64 / 1e6, c.p1_goon_n.load(Ordering::Relaxed),\n" + \
          "    c.commit_ns.load(Ordering::Relaxed) as f64 / 1e6, c.commit_n.load(Ordering::Relaxed),\n" + \
          "    c.replay_w_ns.load(Ordering::Relaxed) as f64 / 1e6, c.replay_w_n.load(Ordering::Relaxed),\n" + \
          "    c.replay_h_ns.load(Ordering::Relaxed) as f64 / 1e6, c.replay_h_n.load(Ordering::Relaxed),\n" + \
          "    c.first_commit_ns.load(Ordering::Relaxed) as f64 / 1e6, c.last_p1_ns.load(Ordering::Relaxed) as f64 / 1e6)\n" + \
          "}\n"
    open(lib_rs, "w").write(txt)
    open(os.path.join(probe_dir, "src", "phase_probe.rs"), "w").write(PROBE_MOD)

    # Instrument mod.rs (finder wall time + stats)
    mod_rs = os.path.join(probe_dir, "src", "decode", "mod.rs")
    m = open(mod_rs).read()
    m = m.replace(
        "            let starts = searches\n                .find_chunks(threads, one_member && stats.stretches == 1)?\n                .ok_or(SEVERAL_MEMBERS)?;",
        "            let _ft0 = std::time::Instant::now();\n            let starts = searches\n                .find_chunks(threads, one_member && stats.stretches == 1)?\n                .ok_or(SEVERAL_MEMBERS)?;\n            crate::phase_probe::COUNTERS.finder_wall_ns.fetch_add(_ft0.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);\n            crate::phase_probe::COUNTERS.chunks_found.fetch_add((starts.len() - 1) as u64, std::sync::atomic::Ordering::Relaxed);"
    )
    m = m.replace(
        "    stats.members += 1;",
        "    crate::phase_probe::COUNTERS.chunks_kept.fetch_add(stats.chunks_kept as u64, std::sync::atomic::Ordering::Relaxed);\n        crate::phase_probe::COUNTERS.fp_recoveries.fetch_add(stats.fp_recoveries as u64, std::sync::atomic::Ordering::Relaxed);\n        stats.members += 1;"
    )
    # Wait, stats.members += 1 is inside the while pos < len loop; replace exact indent
    open(mod_rs, "w").write(m)

    # Instrument stream.rs (p1_start, p1_goon, commit, replay_w, replay_h)
    stream_rs = os.path.join(probe_dir, "src", "decode", "stream.rs")
    s = open(stream_rs).read()
    s = s.replace(
        "        self.dec.start(padded, from, stop, tok, &mut self.ring, phi)",
        "        let _t0 = std::time::Instant::now();\n        let _r = self.dec.start(padded, from, stop, tok, &mut self.ring, phi);\n        crate::phase_probe::COUNTERS.p1_start_ns.fetch_add(_t0.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);\n        crate::phase_probe::COUNTERS.p1_start_n.fetch_add(1, std::sync::atomic::Ordering::Relaxed);\n        crate::phase_probe::COUNTERS.last_p1_ns.fetch_max(crate::phase_probe::rel_ns(), std::sync::atomic::Ordering::Relaxed);\n        _r"
    )
    s = s.replace(
        "        self.ring.reload_from_phi(phi, tok.out_len);\n        self.dec.go_on(padded, stop, tok, &mut self.ring, phi)",
        "        let _t0 = std::time::Instant::now();\n        self.ring.reload_from_phi(phi, tok.out_len);\n        let _r = self.dec.go_on(padded, stop, tok, &mut self.ring, phi);\n        crate::phase_probe::COUNTERS.p1_goon_ns.fetch_add(_t0.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);\n        crate::phase_probe::COUNTERS.p1_goon_n.fetch_add(1, std::sync::atomic::Ordering::Relaxed);\n        crate::phase_probe::COUNTERS.last_p1_ns.fetch_max(crate::phase_probe::rel_ns(), std::sync::atomic::Ordering::Relaxed);\n        _r"
    )
    s = s.replace(
        "    fn commit(&mut self, mut chunk: CommittedChunk, tok_cap: usize, chunk_bytes: usize) {\n        if let Err(e) = chunk.tok.finalize_cmds() {",
        "    fn commit(&mut self, mut chunk: CommittedChunk, tok_cap: usize, chunk_bytes: usize) {\n        let _ct0 = std::time::Instant::now();\n        let _ = crate::phase_probe::COUNTERS.first_commit_ns.compare_exchange(0, crate::phase_probe::rel_ns(), std::sync::atomic::Ordering::Relaxed, std::sync::atomic::Ordering::Relaxed);\n        if let Err(e) = chunk.tok.finalize_cmds() {"
    )
    s = s.replace(
        "                self.kept += 1;\n            }",
        "                self.kept += 1;\n                crate::phase_probe::COUNTERS.commit_ns.fetch_add(_ct0.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);\n                crate::phase_probe::COUNTERS.commit_n.fetch_add(1, std::sync::atomic::Ordering::Relaxed);\n            }"
    )
    s = s.replace(
        "                        Ok(()) => replay(&r.tok, &r.window, r.hist, &mut out[..len]),",
        "                        Ok(()) => {\n                            let _rt0 = std::time::Instant::now();\n                            let _rr = replay(&r.tok, &r.window, r.hist, &mut out[..len]);\n                            crate::phase_probe::COUNTERS.replay_w_ns.fetch_add(_rt0.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);\n                            crate::phase_probe::COUNTERS.replay_w_n.fetch_add(1, std::sync::atomic::Ordering::Relaxed);\n                            _rr\n                        },"
    )
    s = s.replace(
        "                    let crc = replay_to_sink(&r.tok, &r.window, r.hist, &mut head_buf, sink);",
        "                    let _ht0 = std::time::Instant::now();\n                    let crc = replay_to_sink(&r.tok, &r.window, r.hist, &mut head_buf, sink);\n                    crate::phase_probe::COUNTERS.replay_h_ns.fetch_add(_ht0.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);\n                    crate::phase_probe::COUNTERS.replay_h_n.fetch_add(1, std::sync::atomic::Ordering::Relaxed);"
    )
    open(stream_rs, "w").write(s)

    # Instrument fresh.rs (commit, replay_w)
    fresh_rs = os.path.join(probe_dir, "src", "decode", "fresh.rs")
    f = open(fresh_rs).read()
    f = f.replace(
        "    fn commit(&mut self, mut chunk: CommittedChunk) {\n        if let Err(e) = chunk.tok.finalize_cmds() {",
        "    fn commit(&mut self, mut chunk: CommittedChunk) {\n        let _ct0 = std::time::Instant::now();\n        let _ = crate::phase_probe::COUNTERS.first_commit_ns.compare_exchange(0, crate::phase_probe::rel_ns(), std::sync::atomic::Ordering::Relaxed, std::sync::atomic::Ordering::Relaxed);\n        if let Err(e) = chunk.tok.finalize_cmds() {"
    )
    f = f.replace(
        "        self.seq += 1;\n        self.kept += 1;\n    }",
        "        self.seq += 1;\n        self.kept += 1;\n        crate::phase_probe::COUNTERS.commit_ns.fetch_add(_ct0.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);\n        crate::phase_probe::COUNTERS.commit_n.fetch_add(1, std::sync::atomic::Ordering::Relaxed);\n    }"
    )
    f = f.replace(
        "                                let crc = replay(&r.tok, &r.window, r.hist, dst);",
        "                                let _rt0 = std::time::Instant::now();\n                                let crc = replay(&r.tok, &r.window, r.hist, dst);\n                                crate::phase_probe::COUNTERS.replay_w_ns.fetch_add(_rt0.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);\n                                crate::phase_probe::COUNTERS.replay_w_n.fetch_add(1, std::sync::atomic::Ordering::Relaxed);"
    )
    open(fresh_rs, "w").write(f)

    # Remove unsafe forbid only in probe copy's Cargo.toml so main probe binary can call getrusage? No, driver is separate!
    # We keep lib Cargo.toml unchanged; driver calls getrusage.


def main():
    scratch = sys.argv[1]
    out_json = sys.argv[2]
    repo_root = os.getcwd()
    probe_dir = os.path.join(scratch, "probe_src")
    if os.path.exists(probe_dir):
        shutil.rmtree(probe_dir)
    os.makedirs(probe_dir)
    for item in ("Cargo.toml", "Cargo.lock", "src"):
        src_p = os.path.join(repo_root, item)
        dst_p = os.path.join(probe_dir, item)
        if os.path.isdir(src_p):
            shutil.copytree(src_p, dst_p)
        else:
            shutil.copy2(src_p, dst_p)
    patch_src(probe_dir)

    env = os.environ.copy()
    env["RUSTFLAGS"] = "-C target-cpu=x86-64-v3"
    tg = os.path.join(scratch, "build-probe")
    subprocess.run(
        ["cargo", "build", "--release", "--offline", "--locked", "--lib",
         "--manifest-path", os.path.join(probe_dir, "Cargo.toml"),
         "--target-dir", tg],
        env=env, check=True,
    )
    main_p = os.path.join(probe_dir, "probe_main.rs")
    open(main_p, "w").write(MAIN_RS)
    probe_bin = os.path.join(scratch, "bin", "phase_probe")
    subprocess.run(
        ["rustc", "--edition=2021", "-O", "-C", "target-cpu=x86-64-v3",
         "-C", "lto=fat", "-C", "codegen-units=1",
         "-L", f"dependency={tg}/release/deps",
         "--extern", f"upigz={tg}/release/libupigz.rlib",
         main_p, "-o", probe_bin],
        check=True,
    )

    results = {}
    for corpus in ("wd-256", "silesia"):
        cpath = os.path.join(scratch, "corpus", f"{corpus}.gz")
        for ct in ("stream", "fresh"):
            for t in (1, 2, 3, 4):
                cpus = "0" if t == 1 else "0-3"
                p = subprocess.run(
                    ["taskset", "-c", cpus, probe_bin, cpath, str(t), ct],
                    capture_output=True, text=True, check=True,
                )
                rows = json.loads(p.stdout)
                def med(key):
                    vals = sorted(r[key] for r in rows)
                    return vals[len(vals) // 2]
                summary = {k: round(med(k), 3) if isinstance(rows[0][k], float) else med(k) for k in rows[0]}
                k = f"{corpus}:{ct}:t{t}"
                results[k] = summary
                print(
                    f"  {k}: wall={summary['wall_ms']}ms cpu={summary['cpu_ms']}ms "
                    f"finder={summary['finder_wall_ms']}ms "
                    f"p1={summary['p1_start_ms']}+{summary['p1_goon_ms']}ms "
                    f"commit={summary['commit_ms']}ms "
                    f"replay={summary['replay_w_ms']}w+{summary['replay_h_ms']}h "
                    f"1st_commit={summary['first_commit_ms']}ms last_p1={summary['last_p1_ms']}ms "
                    f"kept={summary['chunks_kept']} fp={summary['fp_recoveries']}",
                    flush=True,
                )
    with open(out_json, "w") as f:
        json.dump(results, f, indent=2)
    print(f"Wrote {out_json}")


if __name__ == "__main__":
    main()
