#!/usr/bin/env python3
"""Step 2: Multi-wave dynamic scaling stress test (dev_dyn_big_60m.json.gz, ~9-10 chunks at cb=1M)."""

import gzip
import hashlib
import io
import json
import os
import random
import statistics
import subprocess
import time
from pathlib import Path

REPO = Path("/home/antigravity/lmmx/upigz")
BIN = REPO / "research/w6_candidate/target/release/upigz_w6_candidate"
CAL_DIR = Path("/home/antigravity/upigz-perf-corpora")
DEV_DIR = Path("/home/antigravity/upigz-sftok-dev")
OUT_JSON = REPO / "research/w6_candidate/sftok_extinct/phase2_multiwave_dev.json"
RAW_CG_DIR = Path(
    "/home/antigravity/.gemini/jetski/brain/v1/default/jetski_remote_agents_3p_devbox/"
    "4e32a2e2-d4c8-4f44-8203-6daeaac106ea/scratch/sftok_ext_multiwave_cg"
)

BIG_PATH = DEV_DIR / "dev_dyn_big_60m.json.gz"
TARGET_RAW_BYTES = 60 * 1024 * 1024

ARMS = [
    "w5_highthread",
    "w6_stream_ht",
    "w6_stream_ht_probe384k_last",
    "w6_stream_ht_probe384k_sel",
    "w6_stream_ht_probe384k_all",
    "w6_stream_ht_s1i_last",
    "w6_stream_ht_s1i_all",
]

WALL_CORPORA = [
    ("dev_dyn_big_60m", BIG_PATH),
    ("cg_wd-16", CAL_DIR / "cg_wd-16.json.gz"),
    ("cg_binary-8", CAL_DIR / "cg_binary-8.tar.gz"),
]

WALL_ARMS = [
    "w6_stream_ht",
    "w6_stream_ht_probe384k_last",
    "w6_stream_ht_probe384k_sel",
    "w6_stream_ht_probe384k_all",
    "w6_stream_ht_s1i_last",
    "w6_stream_ht_s1i_all",
]

LL_CONFIGS = {
    "LL20M": "20971520,20,64",
    "LL256K": "262144,8,64",
}

EVENTS_ORDER = [
    "Ir", "I1mr", "ILmr",
    "Dr", "D1mr", "DLmr",
    "Dw", "D1mw", "DLmw",
    "Bc", "Bcm", "Bi", "Bim",
]


def build_big_jsonl() -> tuple[Path, int, str]:
    DEV_DIR.mkdir(parents=True, exist_ok=True)
    rng = random.Random(0xD008_0008)
    regions = ["eu-west-1", "eu-central-1", "us-east-1", "us-west-2", "ap-southeast-1", "ap-northeast-1"]
    services = ["ingest", "router", "worker", "indexer", "archive", "billing", "search"]
    statuses = ["ok", "ok", "ok", "retry", "cached", "queued"]
    buf = io.BytesIO()
    h = hashlib.sha256()
    raw_len = 0
    i = 0
    with gzip.GzipFile(filename="", mode="wb", fileobj=buf, compresslevel=6, mtime=0) as gz:
        batch = bytearray()
        while raw_len < TARGET_RAW_BYTES:
            rec = {
                "seq": i,
                "ts_ms": 1767200000000 + i * 23,
                "svc": services[i % len(services)],
                "region": regions[rng.randrange(len(regions))],
                "status": statuses[rng.randrange(len(statuses))],
                "lat_us": 60 + (i * 31 + rng.randrange(900)) % 7500,
                "bytes": 256 + rng.randrange(32768),
                "trace": f"mw-{i:08x}-{rng.randrange(0xFFFFFF):06x}",
                "note": f"multiwave-payload-shard-{rng.randrange(64):02d}-{i % 13}",
            }
            line = (json.dumps(rec, separators=(",", ":")) + "\n").encode("ascii")
            batch.extend(line)
            raw_len += len(line)
            i += 1
            if len(batch) >= 256 * 1024:
                gz.write(batch)
                h.update(batch)
                batch.clear()
        if batch:
            gz.write(batch)
            h.update(batch)
    BIG_PATH.write_bytes(buf.getvalue())
    subprocess.run(["gzip", "-t", str(BIG_PATH)], check=True)
    print(f"Built {BIG_PATH}: gz={BIG_PATH.stat().st_size} raw={raw_len} ratio={BIG_PATH.stat().st_size/raw_len:.3f}")
    return BIG_PATH, raw_len, h.hexdigest()


def parse_cg(cg_path: Path) -> dict:
    events = None
    summary = None
    with open(cg_path, "r", encoding="utf-8") as f:
        for line in f:
            if line.startswith("events: "):
                events = line.strip().split()[1:]
            elif line.startswith("summary: "):
                summary = [int(x) for x in line.strip().split()[1:]]
    if events is None or summary is None:
        raise RuntimeError(f"failed to parse {cg_path}")
    d = dict(zip(events, summary))
    for req in ("Ir", "Dr", "Dw", "DLmr", "DLmw", "Bcm"):
        if req not in d:
            raise RuntimeError(f"missing {req} in {cg_path}")
    return d


def run_cg(cmd: list[str], ll_spec: str, cg_out: Path) -> dict:
    full = [
        "valgrind",
        "--tool=cachegrind",
        "--fair-sched=yes",
        "--cache-sim=yes",
        "--branch-sim=yes",
        f"--LL={ll_spec}",
        f"--cachegrind-out-file={cg_out}",
        "-q",
    ] + cmd
    subprocess.run(full, capture_output=True, text=True, check=True)
    return parse_cg(cg_out)


def diff_cg(a: dict, b: dict) -> dict:
    return {k: a.get(k, 0) - b.get(k, 0) for k in EVENTS_ORDER}


def norm_cg(d: dict, raw_b: int) -> dict:
    kib = raw_b / 1024.0
    out = {f"{k}_per_B": d.get(k, 0) / raw_b for k in ("Ir", "Dr", "Dw", "D1mr", "D1mw", "DLmr", "DLmw")}
    out["Bcm_per_KiB"] = (d.get("Bcm", 0) + d.get("Bim", 0)) / kib
    out["LLd_per_B"] = (d.get("DLmr", 0) + d.get("DLmw", 0)) / raw_b
    return out


def parse_kv(line: str) -> dict:
    out = {}
    for tok in line.split():
        if "=" in tok:
            k, v = tok.split("=", 1)
            try:
                out[k] = int(v)
            except ValueError:
                try:
                    out[k] = float(v)
                except ValueError:
                    out[k] = v
    return out


def time_cmd_ms(cmd: list[str]) -> tuple[float, int, int]:
    t0 = time.perf_counter_ns()
    p = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    _, status, ru = os.wait4(p.pid, 0)
    t1 = time.perf_counter_ns()
    if status != 0:
        raise RuntimeError(f"cmd failed ({status}): {cmd}: {p.stderr.read().decode('utf-8','replace')}")
    p.stderr.close()
    return (t1 - t0) / 1e6, ru.ru_nvcsw + ru.ru_nivcsw, ru.ru_minflt


def wait_for_idle(max_wait_s: int = 90) -> float:
    t0 = time.time()
    while True:
        load1 = os.getloadavg()[0]
        if load1 < 0.6 or (time.time() - t0) >= max_wait_s:
            return load1
        time.sleep(3)


def main():
    RAW_CG_DIR.mkdir(parents=True, exist_ok=True)
    big_path, raw_b, want_sha = build_big_jsonl()
    results = {
        "big_gz_bytes": big_path.stat().st_size,
        "big_raw_bytes": raw_b,
        "big_sha256": want_sha,
        "parity": {"checks": 0, "failures": 0},
        "cg": {},
        "stats": {},
        "wall": {},
    }

    # 1. Parity on dev_dyn_big_60m at t in {4, 10}
    print("\n=== 1. Multi-wave SHA-256 Parity ===")
    checks = 0
    fails = 0
    for arm in ARMS[1:]:
        for t in (4, 10):
            out = subprocess.run(
                [str(BIN), "sha", "stream", arm, str(big_path), "1048576", str(t)],
                capture_output=True, text=True, check=True,
            ).stdout.strip()
            _, got_sha, got_n = out.split()
            checks += 1
            if got_sha != want_sha or int(got_n) != raw_b:
                print(f"FAIL {arm} t={t}")
                fails += 1
    results["parity"] = {"checks": checks, "failures": fails}
    print(f"PARITY checks={checks} failures={fails}")
    assert fails == 0

    # 2. Cachegrind (LL20M + LL256K) + --stats on dev_dyn_big_60m at t=4 and t=10
    print("\n=== 2. Cachegrind dev_dyn_big_60m (LL20M + LL256K) ===")
    for t in (4, 10):
        tkey = f"t{t}"
        results["stats"][tkey] = {}
        for arm in ARMS:
            sp = subprocess.run(
                [str(BIN), "cg", "stream", arm, str(big_path), "1048576", str(t), "--stats"],
                capture_output=True, text=True, check=True,
            )
            results["stats"][tkey][arm] = parse_kv(sp.stdout.strip())
        results["cg"][tkey] = {}
        for ll_name, ll_spec in LL_CONFIGS.items():
            none_c = run_cg(
                [str(BIN), "cg", "none", "w6_stream_ht", str(big_path), "1048576", str(t)],
                ll_spec, RAW_CG_DIR / f"{tkey}_{ll_name}_none.cg",
            )
            results["cg"][tkey][ll_name] = {}
            for arm in ARMS:
                c = run_cg(
                    [str(BIN), "cg", "stream", arm, str(big_path), "1048576", str(t)],
                    ll_spec, RAW_CG_DIR / f"{tkey}_{ll_name}_{arm}.cg",
                )
                net = diff_cg(c, none_c)
                results["cg"][tkey][ll_name][arm] = {"abs": net, "norm": norm_cg(net, raw_b)}
        b20 = results["cg"][tkey]["LL20M"]["w6_stream_ht"]["norm"]["Ir_per_B"]
        b256 = results["cg"][tkey]["LL256K"]["w6_stream_ht"]["norm"]["DLmw_per_B"]
        w5_20 = results["cg"][tkey]["LL20M"]["w5_highthread"]["norm"]["Ir_per_B"]
        print(f"  t={t:2d} w6={b20:.2f}Ir/B (w5={w5_20:.2f}) DLmw256={b256:.5f}:")
        for arm in ARMS[2:]:
            ir = results["cg"][tkey]["LL20M"][arm]["norm"]["Ir_per_B"]
            dl = results["cg"][tkey]["LL256K"][arm]["norm"]["DLmw_per_B"]
            d1mw = results["cg"][tkey]["LL20M"][arm]["norm"]["D1mw_per_B"]
            st = results["stats"][tkey][arm]
            print(
                f"    {arm.replace('w6_stream_ht_',''):15s} Ir={ir:5.2f}({(ir/b20-1)*100:+6.2f}%) "
                f"D1mw={d1mw:.4f} DLmw256={(dl/b256-1)*100:+5.1f}% "
                f"chunks={st['chunks_kept']} rf={st['rf_chunks']} ext={st['extinct']} na={st['notify_all']} maxw={st['spawned_max']}"
            )

    # 3. Idle-VM Paired Interleaved Wall-Time A/B (1w + 9r)
    print("\n=== 3. Idle-VM Wall-Time A/B (1w+9r, load1<0.6 target; 4-vCPU Xeon 8581C) ===")
    for t in (4, 10):
        tkey = f"t{t}"
        results["wall"][tkey] = {}
        for name, path in WALL_CORPORA:
            load1 = wait_for_idle(90)
            none_s = [time_cmd_ms([str(BIN), "cg", "none", "w6_stream_ht", str(path), "1048576", str(t)])[0] for _ in range(7)]
            for arm in WALL_ARMS:
                time_cmd_ms([str(BIN), "cg", "stream", arm, str(path), "1048576", str(t)])
            samples = {arm: [] for arm in WALL_ARMS}
            for r in range(9):
                order = WALL_ARMS if r % 2 == 0 else list(reversed(WALL_ARMS))
                for arm in order:
                    ms, ctx, flt = time_cmd_ms([str(BIN), "cg", "stream", arm, str(path), "1048576", str(t)])
                    samples[arm].append({"total_ms": ms, "ctxsw": ctx, "minflt": flt})
            med_none = statistics.median(none_s)
            entry = {"load1": load1, "none_med_ms": med_none, "none_samples_ms": none_s, "arms": {}}
            parts = []
            for arm in WALL_ARMS:
                vals = [x["total_ms"] for x in samples[arm]]
                med = statistics.median(vals)
                q = statistics.quantiles(vals, n=4)
                entry["arms"][arm] = {
                    "med_total_ms": med,
                    "iqr_ms": q[2] - q[0],
                    "med_net_ms": med - med_none,
                    "med_ctxsw": statistics.median([x["ctxsw"] for x in samples[arm]]),
                    "med_minflt": statistics.median([x["minflt"] for x in samples[arm]]),
                    "samples": samples[arm],
                }
                short = "w6" if arm == "w6_stream_ht" else arm.replace("w6_stream_ht_", "")
                parts.append(f"{short}={med:.2f}({med-med_none:.2f})")
            results["wall"][tkey][name] = entry
            print(f"  t={t:2d} {name:16s} (load={load1:.2f}, none={med_none:.2f}ms): " + " | ".join(parts))

    OUT_JSON.write_text(json.dumps(results, indent=2), encoding="utf-8")
    print(f"\nWrote {OUT_JSON}")


if __name__ == "__main__":
    main()
