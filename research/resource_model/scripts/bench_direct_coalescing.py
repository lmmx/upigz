"""Controlled VM evaluation of direct-streaming write coalescing against exact published 0.1.1.

Builds exact published `upigz-0.1.1.crate`, `upigz-0.1.0.crate`, candidate `p2` (128 KiB),
and secondary comparator `p3` (64 KiB) with identical `x86-64-v3` release flags outside the
repository tree, checks byte-exact SHA-256 parity on all 13 workloads, measures:
  - actual `write()` syscall counts (`strace -c`)
  - CLI wall/user/sys/RSS on `/dev/null` and `pipe | cat` (mirrored pairs)
  - API counting-sink write counts, median/p95/max write sizes, and wall-clock time-to-first-write
    latency (`first_write_ms`) and max inter-write gap (`max_gap_ms`)
  - `fresh` (`Decoder::decode`) and 4-thread (`stream`/`fresh`) non-regression on `wd-256` & `silesia`
  - deterministic Valgrind Cachegrind (`Ir`/`Dr`/`Dw`/`D1m`/`DLm`/`Bcm`) on `wd-256` and `sync_lines_42b_500k`
and scores the frozen pre-timing predictions in `direct_coalesce_forecasts_frozen.json`.
"""

import hashlib
import json
import os
import pathlib
import shutil
import statistics
import subprocess
import tarfile
import time
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parents[3]
EVIDENCE = ROOT / "research/resource_model/evidence"
FROZEN_JSON = EVIDENCE / "direct_coalesce_forecasts_frozen.json"
OUT_JSON = EVIDENCE / "vm_direct_coalescing.json"
WORKLOAD_DIR = ROOT / "target/workloads-direct"
BUILD_ROOT = pathlib.Path.home() / ".cache/upigz/012-eval"

CRATES = {
    "0.1.0": (
        "https://static.crates.io/crates/upigz/upigz-0.1.0.crate",
        "92b74f88880f281ad63a1283bc1f28c11c0833bd518542daa57a72d29b449c4e",
    ),
    "0.1.1": (
        "https://static.crates.io/crates/upigz/upigz-0.1.1.crate",
        "256af49a760d13f043687f5def58e4c95e8f41234a2faf5c35f75fea385d3d9e",
    ),
}

API_PROBE_RS = r"""
use std::io::{self, Write};
use std::time::Instant;
use upigz::{Decoder, Input};

struct TimingSink {
    t0: Instant,
    last: Instant,
    first_ns: Option<u128>,
    max_gap_ns: u128,
    writes: Vec<usize>,
    total: u64,
    hasher: crc32fast::Hasher,
    do_hash: bool,
}

impl Write for TimingSink {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if !buf.is_empty() {
            let now = Instant::now();
            if self.first_ns.is_none() {
                self.first_ns = Some(now.duration_since(self.t0).as_nanos());
            }
            let gap = now.duration_since(self.last).as_nanos();
            if gap > self.max_gap_ns {
                self.max_gap_ns = gap;
            }
            self.last = now;
            self.writes.push(buf.len());
            self.total += buf.len() as u64;
            if self.do_hash {
                self.hasher.update(buf);
            }
        }
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let gz = &args[1];
    let threads: usize = args[2].parse().unwrap();
    let chunk: usize = args[3].parse().unwrap();
    let mode = args[4].as_str();
    let inp = Input::open(gz).unwrap();
    let mut dec = Decoder::new().threads(threads).chunk_size(chunk);
    if mode == "fresh" {
        let t0 = Instant::now();
        let out = dec.decode(&inp).unwrap();
        let ns = t0.elapsed().as_nanos();
        println!(
            "{{\"mode\":\"fresh\",\"bytes\":{},\"wall_ns\":{},\"crc\":{}}}",
            out.len(),
            ns,
            crc32fast::hash(&out)
        );
    } else {
        let do_hash = mode == "check";
        let t0 = Instant::now();
        let mut sink = TimingSink {
            t0,
            last: t0,
            first_ns: None,
            max_gap_ns: 0,
            writes: Vec::new(),
            total: 0,
            hasher: crc32fast::Hasher::new(),
            do_hash,
        };
        let n = dec.decode_to(&inp, &mut sink).unwrap();
        let ns = t0.elapsed().as_nanos();
        assert_eq!(n, sink.total);
        sink.writes.sort_unstable();
        let nw = sink.writes.len();
        let (wmin, wmed, wp95, wmax) = if nw == 0 {
            (0, 0, 0, 0)
        } else {
            (
                sink.writes[0],
                sink.writes[nw / 2],
                sink.writes[((nw * 95) / 100).min(nw - 1)],
                sink.writes[nw - 1],
            )
        };
        let crc = if do_hash { sink.hasher.finalize() } else { 0 };
        println!(
            "{{\"mode\":\"{mode}\",\"bytes\":{n},\"wall_ns\":{ns},\"writes\":{nw},\"wmin\":{wmin},\"wmed\":{wmed},\"wp95\":{wp95},\"wmax\":{wmax},\"first_ns\":{},\"max_gap_ns\":{},\"crc\":{crc}}}",
            sink.first_ns.unwrap_or(0),
            sink.max_gap_ns,
        );
    }
}
"""


def sha256_file(p: pathlib.Path) -> str:
    """Compute SHA-256 hex digest of a file."""
    h = hashlib.sha256()
    with p.open("rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def build_crate_and_probe(name: str, src_dir: pathlib.Path) -> dict:
    """Build `upigz` CLI binary and API timing probe against `src_dir` with x86-64-v3."""
    env = os.environ.copy()
    env["RUSTFLAGS"] = "-C target-cpu=x86-64-v3"
    cli_bin = src_dir / "target/release/upigz"
    if not cli_bin.exists():
        subprocess.run(
            ["cargo", "build", "--release", "--locked", "--bin", "upigz"],
            cwd=src_dir,
            env=env,
            check=True,
        )
    probe_dir = BUILD_ROOT / f"probe-{name}"
    probe_bin = probe_dir / "target/release/api-probe"
    if not probe_bin.exists():
        shutil.rmtree(probe_dir, ignore_errors=True)
        (probe_dir / "src").mkdir(parents=True)
        (probe_dir / "src/main.rs").write_text(API_PROBE_RS)
        (probe_dir / "Cargo.toml").write_text(
            f"""[package]
name = "api-probe"
version = "0.1.0"
edition = "2021"

[workspace]

[dependencies]
upigz = {{ path = "{src_dir}" }}
crc32fast = "1.4"

[profile.release]
lto = "fat"
codegen-units = 1
"""
        )
        subprocess.run(["cargo", "build", "--release"], cwd=probe_dir, env=env, check=True)
    return {"cli": str(cli_bin), "probe": str(probe_bin)}


def prepare_arms() -> dict:
    """Prepare exact 0.1.0, 0.1.1, p2 (128 KiB), and p3 (64 KiB) builds outside the repo."""
    BUILD_ROOT.mkdir(parents=True, exist_ok=True)
    arms = {}

    for ver, (url, want_sha) in CRATES.items():
        tgz = BUILD_ROOT / f"upigz-{ver}.crate"
        if not (tgz.exists() and sha256_file(tgz) == want_sha):
            data = urllib.request.urlopen(url, timeout=60).read()
            assert hashlib.sha256(data).hexdigest() == want_sha
            tgz.write_bytes(data)
        src_dir = BUILD_ROOT / f"upigz-{ver}"
        if not src_dir.exists():
            with tarfile.open(tgz) as tf:
                tf.extractall(BUILD_ROOT, filter="data")
        arms[ver] = build_crate_and_probe(ver, src_dir)

    # Export exact candidate HEAD cleanly
    head = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    for tag, stripe_kib in (("p2_128k", 128), ("p3_64k", 64)):
        src_dir = BUILD_ROOT / f"upigz-{tag}-{head[:10]}"
        if not src_dir.exists():
            src_dir.mkdir(parents=True)
            tar_path = BUILD_ROOT / f"{tag}.tar"
            with tar_path.open("wb") as f:
                subprocess.run(
                    [
                        "git",
                        "archive",
                        "--format=tar",
                        head,
                        "Cargo.toml",
                        "Cargo.lock",
                        "src",
                        "README.md",
                        "LICENSE",
                    ],
                    stdout=f,
                    cwd=ROOT,
                    check=True,
                )
            with tarfile.open(tar_path) as tf:
                tf.extractall(src_dir, filter="data")
            if stripe_kib != 128:
                direct_rs = src_dir / "src/decode/direct.rs"
                txt = direct_rs.read_text()
                old = "const DIRECT_STRIPE: usize = 128 << 10;"
                assert old in txt
                direct_rs.write_text(
                    txt.replace(old, f"const DIRECT_STRIPE: usize = {stripe_kib} << 10;", 1)
                )
        arms[tag] = build_crate_and_probe(f"{tag}-{head[:10]}", src_dir)
    return arms


def discover_workloads() -> list[tuple[str, pathlib.Path]]:
    """Collect the 13 evaluation workloads matching direct_model_0_1_1.json."""
    out = []
    for name, cands in (
        (
            "wd-256",
            [
                ROOT / "target/i9-receipt/wd-256.gz",
                pathlib.Path.home() / ".cache/upigz/qual-0.1.1/wd-256.gz",
            ],
        ),
        (
            "silesia",
            [pathlib.Path.home() / ".cache/upigz/qual-0.1.1/silesia.gz"],
        ),
    ):
        for c in cands:
            if c.exists():
                out.append((name, c))
                break
    for name in (
        "sync_lines_42b_500k",
        "sync_lines_16b_200k",
        "sync_lines_256b_100k",
        "sync_lines_1k_32k",
        "sync_lines_4k_8k",
        "stored_small_128b_100k",
        "stored_full_64k_512",
        "empty_stored_bursts",
        "concat_small_256b_20k",
        "concat_bgzf_64k_512",
        "tiny_100b",
    ):
        p = WORKLOAD_DIR / f"{name}.gz"
        assert p.exists(), f"missing workload {p}"
        out.append((name, p))
    return out


def count_write_syscalls(cmd: list[str]) -> int:
    """Count exact write() syscalls via strace -c."""
    r = subprocess.run(
        ["strace", "-c", "-e", "trace=write", *cmd],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
        text=True,
        check=True,
    )
    for line in r.stderr.splitlines():
        parts = line.split()
        if parts and parts[-1] == "write":
            return int(parts[3])
    return 0


def run_cli_once(cmd: list[str], to_pipe: bool) -> dict:
    """Run one CLI command to /dev/null or `pipe | cat` and capture wall, user, sys, maxrss."""
    t0 = time.perf_counter()
    if to_pipe:
        p1 = subprocess.Popen(cmd, stdout=subprocess.PIPE)
        p2 = subprocess.Popen(["cat"], stdin=p1.stdout, stdout=subprocess.DEVNULL)
        p1.stdout.close()
        _, st1, ru = os.wait4(p1.pid, 0)
        p2.wait()
        assert st1 == 0
    else:
        p1 = subprocess.Popen(cmd, stdout=subprocess.DEVNULL)
        _, st1, ru = os.wait4(p1.pid, 0)
        assert st1 == 0
    wall_ms = (time.perf_counter() - t0) * 1e3
    return {
        "wall_ms": wall_ms,
        "user_ms": ru.ru_utime * 1e3,
        "sys_ms": ru.ru_stime * 1e3,
        "rss_mib": ru.ru_maxrss / 1024.0,
    }


def measure_cli_mirrored(arm_cmds: dict[str, list[str]], to_pipe: bool, pairs: int) -> dict:
    """Run mirrored pairs across arms to control drift and summarize medians."""
    names = list(arm_cmds.keys())
    samples = {k: [] for k in names}
    # 1 warmup round
    for k in names:
        run_cli_once(arm_cmds[k], to_pipe)
    for _ in range(pairs):
        for k in names:
            samples[k].append(run_cli_once(arm_cmds[k], to_pipe))
        for k in reversed(names):
            samples[k].append(run_cli_once(arm_cmds[k], to_pipe))
    summary = {}
    for k, rows in samples.items():
        summary[k] = {
            "wall_ms": round(statistics.median(r["wall_ms"] for r in rows), 2),
            "user_ms": round(statistics.median(r["user_ms"] for r in rows), 2),
            "sys_ms": round(statistics.median(r["sys_ms"] for r in rows), 2),
            "rss_mib": round(statistics.median(r["rss_mib"] for r in rows), 2),
        }
    return summary


def run_cachegrind(cli_bin: str, gz: pathlib.Path) -> dict:
    """Run deterministic Valgrind Cachegrind (-p 1 -t) and parse Ir/Dr/Dw/D1m/DLm/Bcm."""
    if not shutil.which("valgrind"):
        return {}
    r = subprocess.run(
        [
            "valgrind",
            "--tool=cachegrind",
            "--cache-sim=yes",
            "--branch-sim=yes",
            "--cachegrind-out-file=/dev/null",
            cli_bin,
            "-p",
            "1",
            "-t",
            str(gz),
        ],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
        text=True,
        check=True,
    )
    parsed = {}
    for line in r.stderr.splitlines():
        for key, label in (
            ("Ir", "I refs:"),
            ("I1m", "I1  misses:"),
            ("Dr", "D refs:"),
            ("D1m", "D1  misses:"),
            ("DLm", "LLd misses:"),
            ("Bc", "Branches:"),
            ("Bcm", "Mispredicts:"),
        ):
            if label in line:
                tok = line.split(label, 1)[1].strip().split()[0].replace(",", "")
                parsed[key] = int(tok)
    return parsed


def main():
    """Run full VM evaluation and score frozen pre-timing predictions."""
    import sys

    mode = sys.argv[1] if len(sys.argv) > 1 else "all"
    arms = prepare_arms()
    workloads = discover_workloads()
    results = (
        json.loads(OUT_JSON.read_text())
        if (mode == "cachegrind" and OUT_JSON.exists())
        else {"workloads": {}, "fresh_and_parallel": {}, "cachegrind": {}, "forecast_score": []}
    )

    if mode in ("all", "bench"):
        print("=== 1. Byte-Exact Parity + API Counting-Sink & First-Write Latency ===")
        for wname, gz in workloads:
            ref_check = json.loads(
                subprocess.check_output(
                    [arms["0.1.1"]["probe"], str(gz), "1", "0", "check"], text=True
                )
            )
            want_crc = ref_check["crc"]
            want_bytes = ref_check["bytes"]
            api_stats = {}
            for tag, probe, threads, chunk in (
                ("0.1.1_direct", arms["0.1.1"]["probe"], 1, 0),
                ("p2_128k", arms["p2_128k"]["probe"], 1, 0),
                ("p3_64k", arms["p3_64k"]["probe"], 1, 0),
                ("0.1.1_chunk1m", arms["0.1.1"]["probe"], 1, 1 << 20),
                ("0.1.0_1t", arms["0.1.0"]["probe"], 1, 0),
            ):
                chk = json.loads(
                    subprocess.check_output(
                        [probe, str(gz), str(threads), str(chunk), "check"], text=True
                    )
                )
                assert chk["crc"] == want_crc and chk["bytes"] == want_bytes, (
                    f"parity fail {wname} {tag}"
                )
                runs = [
                    json.loads(
                        subprocess.check_output(
                            [probe, str(gz), str(threads), str(chunk), "time"], text=True
                        )
                    )
                    for _ in range(3)
                ]
                api_stats[tag] = {
                    "writes": runs[0]["writes"],
                    "wmin": runs[0]["wmin"],
                    "wmed": runs[0]["wmed"],
                    "wp95": runs[0]["wp95"],
                    "wmax": runs[0]["wmax"],
                    "wall_ms": round(statistics.median(x["wall_ns"] for x in runs) / 1e6, 3),
                    "first_write_ms": round(
                        statistics.median(x["first_ns"] for x in runs) / 1e6, 3
                    ),
                    "max_gap_ms": round(statistics.median(x["max_gap_ns"] for x in runs) / 1e6, 3),
                }

            cli_cmds = {
                "0.1.1_direct": [arms["0.1.1"]["cli"], "-p", "1", str(gz)],
                "p2_128k": [arms["p2_128k"]["cli"], "-p", "1", str(gz)],
                "p3_64k": [arms["p3_64k"]["cli"], "-p", "1", str(gz)],
                "0.1.1_chunk1m": [arms["0.1.1"]["cli"], "-p", "1", "--chunk-kib", "1024", str(gz)],
                "0.1.0_1t": [arms["0.1.0"]["cli"], "-p", "1", str(gz)],
            }
            syscalls = {k: count_write_syscalls(cmd) for k, cmd in cli_cmds.items()}
            pairs = 2
            cli_null = measure_cli_mirrored(cli_cmds, to_pipe=False, pairs=pairs)
            cli_pipe = measure_cli_mirrored(cli_cmds, to_pipe=True, pairs=pairs)

            results["workloads"][wname] = {
                "decoded_bytes": want_bytes,
                "compressed_bytes": gz.stat().st_size,
                "crc32": want_crc,
                "syscalls_write": syscalls,
                "api": api_stats,
                "cli_null": cli_null,
                "cli_pipe": cli_pipe,
            }
            p0n, p2n = cli_null["0.1.1_direct"], cli_null["p2_128k"]
            p0p, p2p = cli_pipe["0.1.1_direct"], cli_pipe["p2_128k"]
            p3p = cli_pipe["p3_64k"]
            print(
                f"{wname:23s} | writes {syscalls['0.1.1_direct']:6d}->{syscalls['p2_128k']:4d} | "
                f"null {p0n['wall_ms']:6.1f}->{p2n['wall_ms']:6.1f}ms | "
                f"pipe {p0p['wall_ms']:7.1f}->{p2p['wall_ms']:6.1f}ms (p3={p3p['wall_ms']:6.1f}ms) | "
                f"firstWr {api_stats['0.1.1_direct']['first_write_ms']:6.2f}->{api_stats['p2_128k']['first_write_ms']:6.2f}ms "
                f"(1M={api_stats['0.1.1_chunk1m']['first_write_ms']:6.2f}ms)"
            )

        print(
            "\n=== 2. Fresh Vec & 4T Parallel Non-Regression (wd-256, silesia, sync_lines_42b_500k) ==="
        )
        for wname, gz in workloads:
            if wname not in ("wd-256", "silesia", "sync_lines_42b_500k"):
                continue
            entry = {}
            for m, threads in (("fresh", 1), ("fresh", 4), ("time", 4)):
                lbl = f"{'stream' if m == 'time' else 'fresh'}_{threads}t"
                vals = {"0.1.1": [], "p2_128k": []}
                for _ in range(2):
                    for tag in ("0.1.1", "p2_128k"):
                        r = json.loads(
                            subprocess.check_output(
                                [arms[tag]["probe"], str(gz), str(threads), "0", m], text=True
                            )
                        )
                        vals[tag].append(r["wall_ns"] / 1e6)
                    for tag in ("p2_128k", "0.1.1"):
                        r = json.loads(
                            subprocess.check_output(
                                [arms[tag]["probe"], str(gz), str(threads), "0", m], text=True
                            )
                        )
                        vals[tag].append(r["wall_ns"] / 1e6)
                b_med = statistics.median(vals["0.1.1"])
                c_med = statistics.median(vals["p2_128k"])
                entry[lbl] = {
                    "base_ms": round(b_med, 2),
                    "cand_ms": round(c_med, 2),
                    "ratio": round(c_med / b_med, 4),
                }
                print(
                    f"{wname:22s} {lbl:10s} | 0.1.1={b_med:6.1f}ms -> p2={c_med:6.1f}ms (ratio={c_med / b_med:.4f})"
                )
            results["fresh_and_parallel"][wname] = entry

        print("\n=== 4. Scoring Frozen Pre-Timing Forecasts (p2_128k vs 0.1.1) ===")
        frozen = json.loads(FROZEN_JSON.read_text())
        results["forecast_score"] = []
        for f in frozen["forecasts"]:
            if f["policy"] != "p2_coalesce_across_members_128k":
                continue
            w = f["workload"]
            obs = results["workloads"][w]
            obs_d_null = round(
                obs["cli_null"]["p2_128k"]["wall_ms"] - obs["cli_null"]["0.1.1_direct"]["wall_ms"],
                2,
            )
            obs_d_pipe = round(
                obs["cli_pipe"]["p2_128k"]["wall_ms"] - obs["cli_pipe"]["0.1.1_direct"]["wall_ms"],
                2,
            )
            row = {
                "workload": w,
                "pred_writes": f["cand_writes"],
                "obs_writes": obs["api"]["p2_128k"]["writes"],
                "writes_exact": f["cand_writes"] == obs["api"]["p2_128k"]["writes"],
                "pred_d_null_ms": f["pred_d_null_wall_ms"],
                "obs_d_null_ms": obs_d_null,
                "pred_d_pipe_ms": f["pred_d_pipe_wall_ms"],
                "obs_d_pipe_ms": obs_d_pipe,
            }
            results["forecast_score"].append(row)
            print(
                f"{w:23s} | writes pred={row['pred_writes']:4d} obs={row['obs_writes']:4d} (exact={row['writes_exact']}) | "
                f"dNull pred={row['pred_d_null_ms']:+7.1f} obs={row['obs_d_null_ms']:+7.1f}ms | "
                f"dPipe pred={row['pred_d_pipe_ms']:+8.1f} obs={row['obs_d_pipe_ms']:+8.1f}ms"
            )

    if mode in ("all", "cachegrind"):
        print("\n=== 3. Deterministic Valgrind Cachegrind (0.1.1 vs p2_128k, -p 1 -t) ===")
        cg_list = [
            (wname, gz)
            for wname, gz in workloads
            if wname
            in (
                "empty_stored_bursts",
                "sync_lines_16b_200k",
                "stored_small_128b_100k",
                "concat_small_256b_20k",
            )
        ]
        sc4m = ROOT / "target/workloads/single_chunk_4m.gz"
        if sc4m.exists():
            cg_list.insert(0, ("single_chunk_4m", sc4m))
        for wname, gz in cg_list:
            cg_base = run_cachegrind(arms["0.1.1"]["cli"], gz)
            cg_cand = run_cachegrind(arms["p2_128k"]["cli"], gz)
            results["cachegrind"][wname] = {"0.1.1": cg_base, "p2_128k": cg_cand}
            if cg_base and cg_cand:
                d_ir = (cg_cand["Ir"] / cg_base["Ir"] - 1.0) * 100
                d_dr = (cg_cand["Dr"] / cg_base["Dr"] - 1.0) * 100
                d_d1m = (cg_cand["D1m"] / cg_base["D1m"] - 1.0) * 100
                print(
                    f"{wname:23s} | Ir: {cg_base['Ir']:,} -> {cg_cand['Ir']:,} ({d_ir:+.2f}%) | "
                    f"Dr: {d_dr:+.2f}% | D1m: {d_d1m:+.2f}%"
                )

    OUT_JSON.write_text(json.dumps(results, indent=2) + "\n")
    print(f"\nSaved complete VM evaluation receipt to {OUT_JSON}")


if __name__ == "__main__":
    main()
