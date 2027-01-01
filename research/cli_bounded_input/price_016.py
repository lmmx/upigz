#!/usr/bin/env python3
"""Price work and I/O separately on upigz 0.1.6 (4-vCPU VM, taskset -c 0-3).

Measures:
1. 0.1.6 CLI vs stream API vs fresh API on silesia, wd-256, m64k, m1m at 1, 2, 4, 10T.
2. Standalone micro-benchmarks (compiled with rustc -O -C target-cpu=x86-64-v3):
   - serial Input::open (read_to_end into whole-file Vec<u8>)
   - finder probe I/O (one_member=false: 64.5 KiB/1 MiB; one_member=true: 256.5 KiB/256 KiB)
   - bounded per-worker pread64 (1.125 MiB reused buffers across 2T, 4T, 10T)
   - SeqReader 512 KiB sliding window on m64k.gz and silesia.gz (1T)
   - StageSink 128 KiB copy overhead on silesia.gz (212 MiB output)
"""

import json
import math
import statistics
import subprocess
import time
from pathlib import Path

S = Path("/tmp/upigz-cli-016")
BIN = S / "bin"
CORPUS = S / "corpus"
LAUNCH = str(BIN / "launch")

MICRO_RS = r"""
use std::fs::File;
use std::io::{self, Read};
use std::os::unix::fs::FileExt;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

const PAD: usize = 16;
const KIB: usize = 1024;
const MIB: usize = 1024 * 1024;

fn read_exact_at(file: &File, off: u64, dst: &mut [u8]) -> io::Result<usize> {
    let mut pos = 0;
    while pos < dst.len() {
        match file.read_at(&mut dst[pos..], off + pos as u64) {
            Ok(0) => break,
            Ok(n) => pos += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(pos)
}

fn black_box_sum(b: &[u8]) -> u64 {
    let mut s = 0u64;
    let mut i = 0;
    while i < b.len() {
        s = s.wrapping_add(b[i] as u64);
        i += 4096;
    }
    std::hint::black_box(s)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mode = args[1].as_str();
    let path = &args[2];
    let threads: usize = args.get(3).map_or(1, |s| s.parse().unwrap());
    let t0 = Instant::now();
    let mut bytes_read = 0u64;
    let mut checksum = 0u64;

    match mode {
        "serial_open" => {
            let mut file = File::open(path).unwrap();
            let size = file.metadata().unwrap().len() as usize;
            let mut v = Vec::new();
            v.try_reserve_exact(size + PAD).unwrap();
            file.read_to_end(&mut v).unwrap();
            v.extend_from_slice(&[0; PAD]);
            bytes_read = v.len() as u64 - PAD as u64;
            checksum = black_box_sum(&v);
        }
        "finder_probe_4t" | "finder_probe_10t" => {
            let file = File::open(path).unwrap();
            let size = file.metadata().unwrap().len() as usize;
            let (chunk, probe) = if mode == "finder_probe_10t" {
                (256 * KIB, 256 * KIB + 560)
            } else {
                (MIB, 64 * KIB + 560)
            };
            let n = size.div_ceil(chunk);
            let next = AtomicUsize::new(1);
            let total = std::sync::atomic::AtomicU64::new(0);
            let sum = std::sync::atomic::AtomicU64::new(0);
            std::thread::scope(|sc| {
                for _ in 0..threads.min(n.saturating_sub(1)).max(1) {
                    sc.spawn(|| {
                        let mut buf = vec![0u8; probe + PAD];
                        let mut loc_bytes = 0u64;
                        let mut loc_sum = 0u64;
                        loop {
                            let k = next.fetch_add(1, Ordering::Relaxed);
                            if k >= n { break; }
                            let off = (k * chunk) as u64;
                            let want = probe.min(size.saturating_sub(k * chunk));
                            let got = read_exact_at(&file, off, &mut buf[..want]).unwrap();
                            loc_bytes += got as u64;
                            loc_sum = loc_sum.wrapping_add(black_box_sum(&buf[..got]));
                        }
                        total.fetch_add(loc_bytes, Ordering::Relaxed);
                        sum.fetch_add(loc_sum, Ordering::Relaxed);
                    });
                }
            });
            bytes_read = total.into_inner();
            checksum = sum.into_inner();
        }
        "bounded_pread" => {
            let file = File::open(path).unwrap();
            let size = file.metadata().unwrap().len() as usize;
            let chunk = if threads >= 10 { 256 * KIB } else { MIB };
            let slack = (chunk / 4).clamp(64 * KIB, 192 * KIB);
            let n = size.div_ceil(chunk);
            let next = AtomicUsize::new(0);
            let total = std::sync::atomic::AtomicU64::new(0);
            let sum = std::sync::atomic::AtomicU64::new(0);
            std::thread::scope(|sc| {
                for _ in 0..threads.min(n).max(1) {
                    sc.spawn(|| {
                        let mut buf = vec![0u8; chunk + slack + PAD];
                        let mut loc_bytes = 0u64;
                        let mut loc_sum = 0u64;
                        loop {
                            let k = next.fetch_add(1, Ordering::Relaxed);
                            if k >= n { break; }
                            let off = (k * chunk) as u64;
                            let want = (chunk + slack).min(size.saturating_sub(k * chunk));
                            let got = read_exact_at(&file, off, &mut buf[..want]).unwrap();
                            loc_bytes += got as u64;
                            loc_sum = loc_sum.wrapping_add(black_box_sum(&buf[..got]));
                        }
                        total.fetch_add(loc_bytes, Ordering::Relaxed);
                        sum.fetch_add(loc_sum, Ordering::Relaxed);
                    });
                }
            });
            bytes_read = total.into_inner();
            checksum = sum.into_inner();
        }
        "seq_reader" => {
            let file = File::open(path).unwrap();
            let size = file.metadata().unwrap().len();
            let win = 512 * KIB;
            let step = 64 * KIB;
            let mut buf = vec![0u8; win + PAD];
            let mut base = 0u64;
            let mut valid = 0usize;
            let mut pos = 0u64;
            while pos < size {
                let need = step.min((size - pos) as usize);
                if !(pos >= base && (pos - base) as usize + need <= valid) {
                    let keep = if pos >= base && pos < base + valid as u64 {
                        let off = (pos - base) as usize;
                        let rem = valid - off;
                        buf.copy_within(off..valid, 0);
                        rem
                    } else {
                        0
                    };
                    base = pos;
                    let want = (win - keep).min((size - (base + keep as u64)) as usize);
                    let got = read_exact_at(&file, base + keep as u64, &mut buf[keep..keep + want]).unwrap();
                    bytes_read += got as u64;
                    valid = keep + got;
                }
                let off = (pos - base) as usize;
                checksum = checksum.wrapping_add(buf[off] as u64);
                pos += step as u64;
            }
        }
        "stage_copy_212m" => {
            let mut stage = Vec::with_capacity(4 * MIB);
            let src = vec![42u8; 128 * KIB];
            let mut written = 0usize;
            let total = 211_957_760usize;
            while written < total {
                let take = (total - written).min(128 * KIB);
                stage.extend_from_slice(&src[..take]);
                if stage.len() >= 1024 * KIB || written + take == total {
                    checksum = checksum.wrapping_add(black_box_sum(&stage));
                    stage.clear();
                }
                written += take;
            }
            bytes_read = total as u64;
        }
        _ => panic!("unknown mode {mode}"),
    }
    let dt = t0.elapsed().as_nanos();
    println!("{dt} {bytes_read} {checksum}");
}
"""


def run_launch(cmd):
    p = subprocess.run(
        ["taskset", "-c", "0-3", LAUNCH, "/dev/null", "/dev/null", *cmd],
        capture_output=True,
        text=True,
        check=True,
    )
    rc, wall_ns, cpu_us, rss_kib, minflt = map(int, p.stdout.split())
    assert rc == 0, f"failed {cmd}: rc={rc} stderr={p.stderr}"
    return {
        "wall_ms": wall_ns / 1e6,
        "cpu_ms": cpu_us / 1e3,
        "rss_mib": rss_kib / 1024.0,
        "minflt": minflt,
    }


def med_runs(fn, n=9, warmup=2):
    for _ in range(warmup):
        fn()
    rows = [fn() for _ in range(n)]
    return {k: round(statistics.median(r[k] for r in rows), 3) for k in rows[0]}


def main():
    micro_src = S / "micro_price.rs"
    micro_bin = BIN / "micro_price"
    micro_src.write_text(MICRO_RS)
    subprocess.run(
        ["rustc", "--edition=2021", "-O", "-C", "target-cpu=x86-64-v3", str(micro_src), "-o", str(micro_bin)],
        check=True,
    )

    out = {"created_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()), "contracts": {}, "micro_io": {}}

    # 1. Measure 0.1.6 CLI vs stream API vs fresh API
    cli = str(BIN / "upigz-base-D")
    api = str(BIN / "api-base-D")
    for corp, fname in [("silesia", "silesia.gz"), ("wd-256", "wd-256.json.gz"), ("m64k", "m64k.gz"), ("m1m", "m1m.gz")]:
        gz = str(CORPUS / fname)
        out["contracts"][corp] = {}
        threads_list = (1, 2, 4, 10) if corp in ("silesia", "wd-256") else (1, 4)
        for t in threads_list:
            c = med_runs(lambda: run_launch([cli, "-p", str(t), gz]), n=7, warmup=1)
            st = med_runs(lambda: run_launch([api, gz, str(t), "stream", "run"]), n=7, warmup=1)
            fr = med_runs(lambda: run_launch([api, gz, str(t), "fresh", "run"]), n=7, warmup=1)
            gap = round(c["wall_ms"] - st["wall_ms"], 3)
            out["contracts"][corp][f"t{t}"] = {
                "cli": c,
                "stream": st,
                "fresh": fr,
                "cli_minus_stream_ms": gap,
                "cli_minus_stream_rss_mib": round(c["rss_mib"] - st["rss_mib"], 3),
                "cli_minus_stream_minflt": round(c["minflt"] - st["minflt"], 1),
            }
            print(f"{corp:8s} t{t:2d}: cli={c['wall_ms']:6.2f}ms ({c['rss_mib']:5.1f}MiB,{c['minflt']:6.0f}flt) | stream={st['wall_ms']:6.2f}ms ({st['rss_mib']:5.1f}MiB) | gap={gap:+6.2f}ms", flush=True)

    # 2. Measure micro I/O & work components separately
    def run_micro(mode, fname, t=1):
        gz = str(CORPUS / fname)
        p = subprocess.run(
            ["taskset", "-c", "0-3", LAUNCH, "/dev/null", "/dev/null", str(micro_bin), mode, gz, str(t)],
            capture_output=True,
            text=True,
            check=True,
        )
        rc, wall_ns, cpu_us, rss_kib, minflt = map(int, p.stdout.split())
        assert rc == 0
        # Also read bytes_read directly
        p2 = subprocess.run(["taskset", "-c", "0-3", str(micro_bin), mode, gz, str(t)], capture_output=True, text=True, check=True)
        _, bread, _ = map(int, p2.stdout.split())
        return {
            "wall_ms": wall_ns / 1e6,
            "cpu_ms": cpu_us / 1e3,
            "rss_mib": rss_kib / 1024.0,
            "minflt": minflt,
            "bytes_read": bread,
        }

    for corp, fname in [("silesia", "silesia.gz"), ("wd-256", "wd-256.json.gz"), ("m64k", "m64k.gz")]:
        out["micro_io"][corp] = {}
        cases = [
            ("serial_open", 1),
            ("finder_probe_4t", 4),
            ("finder_probe_10t", 10),
            ("bounded_pread_2t", 2),
            ("bounded_pread_4t", 4),
            ("bounded_pread_10t", 10),
            ("seq_reader", 1),
        ]
        for label, t in cases:
            mode = "bounded_pread" if label.startswith("bounded_pread") else label
            res = med_runs(lambda: run_micro(mode, fname, t), n=9, warmup=2)
            out["micro_io"][corp][label] = res
            print(f"micro {corp:8s} {label:18s}: wall={res['wall_ms']:6.2f}ms cpu={res['cpu_ms']:6.2f}ms rss={res['rss_mib']:5.1f}MiB flt={res['minflt']:6.0f} read={res['bytes_read']:,.0f}", flush=True)

    stage_res = med_runs(lambda: run_micro("stage_copy_212m", "silesia.gz", 1), n=9, warmup=2)
    out["micro_io"]["stage_copy_212m"] = stage_res
    print(f"micro stage_copy_212m        : wall={stage_res['wall_ms']:6.2f}ms cpu={stage_res['cpu_ms']:6.2f}ms rss={stage_res['rss_mib']:5.1f}MiB", flush=True)

    out_path = Path("research/cli_bounded_input/evidence/pricing_016.json")
    out_path.write_text(json.dumps(out, indent=2) + "\n")
    print(f"WROTE {out_path}")


if __name__ == "__main__":
    main()
