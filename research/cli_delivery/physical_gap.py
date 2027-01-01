#!/usr/bin/env python3
"""Replay immutable physical i9-10900K receipts for upigz 0.1.5.

Writes a compact JSON summary quantifying the CLI vs stream vs fresh gap,
competitor deltas (rapidgzip, gzippy, rapidgzip-rust, isa-l, libdeflate),
and the exact phase breakdown from qual_0_1_5 rerun samples.
"""

import hashlib
import io
import json
import statistics
import subprocess
import tarfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
OUT = Path(__file__).resolve().parent / "evidence" / "physical_gap.json"

RECEIPTS = {
    "compete_0_1_5": {
        "ref": "4bc2730a799e22d4bca6ed25a292f116414dfcad",
        "path": "i9-compete-0-1-5/20261231T232454Z.tar.gz",
        "sha256": "4b57e360082863793819327b5d9cf13e5c003a027f16649dac135f7fe2a88121",
    },
    "qual_0_1_5_rerun": {
        "ref": "093c6dd4060f833d9cd312fd464e4a6b7091ac9a",
        "path": "i9-qual-0-1-5/20261231T183427Z.tar.gz",
        "sha256": "e532f7f206844b16ca2b8538697f934717db0c7b183a06c00347a48c76a285db",
    },
}

RAW_BYTES = {
    "wd-256": 268385295,
    "wd-race": 1342125409,
    "silesia": 211957760,
}
GZ_BYTES = {
    "wd-256": 40095641,
    "wd-race": 194936431,
    "silesia": 68238516,
}


def fetch_blob(ref: str, path: str, expected_sha: str) -> bytes:
    sha = subprocess.check_output(
        ["gh", "api", f"repos/lmmx/upigz/contents/{path}?ref={ref}", "--jq", ".sha"],
        text=True,
    ).strip()
    data = subprocess.check_output(
        [
            "gh",
            "api",
            f"repos/lmmx/upigz/git/blobs/{sha}",
            "--header",
            "Accept: application/vnd.github.raw+json",
        ]
    )
    got = hashlib.sha256(data).hexdigest()
    assert got == expected_sha, f"sha mismatch for {path}: {got} != {expected_sha}"
    return data


def summarize_compete() -> dict:
    r = RECEIPTS["compete_0_1_5"]
    data = fetch_blob(r["ref"], r["path"], r["sha256"])
    with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as tar:
        member = [m for m in tar.getmembers() if m.name.endswith("report.json")][0]
        rep = json.loads(tar.extractfile(member).read())

    pts = {}
    for step in rep:
        f = step["file"]
        for p in step["points"]:
            if "aa" in p:
                continue
            pts[(f, p["contract"], p["arm"], p["workers"])] = p

    out = {}
    for f in ("silesia", "wd-256", "wd-race"):
        ub = RAW_BYTES[f]
        cb = GZ_BYTES[f]
        rows = []
        for t in (1, 2, 4, 5, 8, 10, 12, 16, 20):
            for arm in ("upigz", "rapidgzip", "gzippy", "rapidgzip-rust", "isa-l", "libdeflate"):
                pc = pts.get((f, "cli", arm, t))
                ps = pts.get((f, "stream", arm, t))
                pf = pts.get((f, "fresh", arm, t))
                if not pc and not ps and not pf:
                    continue
                entry = {"arm": arm, "threads": t}
                if pc:
                    entry["cli_gbps"] = pc["gbps"][0]
                    entry["cli_ms"] = ub / pc["gbps"][0] / 1e6
                    entry["cli_cpus"] = pc["cpus"]
                    entry["cli_cpu_ms"] = entry["cli_ms"] * pc["cpus"]
                    entry["cli_rss_mib"] = pc["rss_mib"]
                if ps:
                    entry["stream_gbps"] = ps["gbps"][0]
                    entry["stream_ms"] = ub / ps["gbps"][0] / 1e6
                    entry["stream_cpus"] = ps["cpus"]
                    entry["stream_cpu_ms"] = entry["stream_ms"] * ps["cpus"]
                    entry["stream_rss_mib"] = ps["rss_mib"]
                if pf:
                    entry["fresh_gbps"] = pf["gbps"][0]
                    entry["fresh_ms"] = ub / pf["gbps"][0] / 1e6
                    entry["fresh_cpus"] = pf["cpus"]
                    entry["fresh_rss_mib"] = pf["rss_mib"]
                if pc and ps:
                    diff = entry["cli_ms"] - entry["stream_ms"]
                    entry["cli_minus_stream_ms"] = diff
                    entry["cli_overhead_frac"] = diff / entry["cli_ms"]
                    entry["cli_minus_stream_ms_per_gz_mb"] = diff / (cb / 1e6)
                    entry["cli_minus_stream_rss_mib"] = (
                        entry["cli_rss_mib"] - entry["stream_rss_mib"]
                    )
                    entry["cli_minus_stream_cpu_ms"] = (
                        entry["cli_cpu_ms"] - entry["stream_cpu_ms"]
                    )
                rows.append(entry)
        out[f] = {"gz_bytes": cb, "raw_bytes": ub, "ratio": ub / cb, "rows": rows}
    return out


def summarize_qual() -> dict:
    r = RECEIPTS["qual_0_1_5_rerun"]
    data = fetch_blob(r["ref"], r["path"], r["sha256"])
    with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as tar:
        member = [m for m in tar.getmembers() if m.name.endswith("samples.jsonl")][0]
        samples = [
            json.loads(line)
            for line in tar.extractfile(member).read().decode().splitlines()
        ]

    # Row format from bench/qual_0_1_4_v2/run.py + qual_0_1_5:
    # [file, contract, round, arm, t, wall_ns, drop_ns, cpu_ns, rss_kib, minflt,
    #  rss_load, rss_ret, rss_drop, load_ns, load_cpu_ns, td_ns, td_cpu_ns]
    groups = {}
    for s in samples:
        if s[2] == 0 or s[3] != "cand":
            continue
        groups.setdefault((s[0], s[1], s[4]), []).append(s)

    out = {}
    for f in ("wd-256", "silesia"):
        cb = GZ_BYTES[f]
        ub = RAW_BYTES[f]
        rows = []
        for t in (1, 4, 10, 20):
            st = groups[(f, "stream", t)]
            cl = groups[(f, "cli", t)]
            st_call_ms = statistics.median(x[5] for x in st) / 1e6
            st_cpu_ms = statistics.median(x[7] for x in st) / 1e6
            st_load_ms = statistics.median(x[13] for x in st) / 1e6
            st_load_cpu_ms = statistics.median(x[14] for x in st) / 1e6
            st_td_ms = statistics.median(x[15] for x in st) / 1e6
            st_td_cpu_ms = statistics.median(x[16] for x in st) / 1e6
            st_minflt = statistics.median(x[9] for x in st)
            st_rss_mib = statistics.median(x[8] for x in st) / 1024.0
            st_rss_load_mib = statistics.median(x[10] for x in st) / 1024.0
            st_rss_ret_mib = statistics.median(x[11] for x in st) / 1024.0
            st_rss_drop_mib = statistics.median(x[12] for x in st) / 1024.0

            cl_wall_ms = statistics.median(x[5] for x in cl) / 1e6
            cl_cpu_ms = statistics.median(x[7] for x in cl) / 1e6
            cl_minflt = statistics.median(x[9] for x in cl)
            cl_rss_mib = statistics.median(x[8] for x in cl) / 1024.0

            exposed_load_td_ms = st_load_ms + st_td_ms
            residual_ms = cl_wall_ms - (st_call_ms + st_load_ms + st_td_ms)
            cli_extra_ms = cl_wall_ms - st_call_ms
            rows.append(
                {
                    "threads": t,
                    "stream_call_ms": round(st_call_ms, 4),
                    "stream_cpu_ms": round(st_cpu_ms, 4),
                    "stream_minflt": st_minflt,
                    "stream_rss_mib": round(st_rss_mib, 3),
                    "rss_load_mib": round(st_rss_load_mib, 3),
                    "rss_retained_mib": round(st_rss_ret_mib, 3),
                    "rss_after_drop_mib": round(st_rss_drop_mib, 3),
                    "load_ms": round(st_load_ms, 4),
                    "load_cpu_ms": round(st_load_cpu_ms, 4),
                    "load_ms_per_gz_mb": round(st_load_ms / (cb / 1e6), 4),
                    "teardown_ms": round(st_td_ms, 4),
                    "teardown_cpu_ms": round(st_td_cpu_ms, 4),
                    "cli_wall_ms": round(cl_wall_ms, 4),
                    "cli_cpu_ms": round(cl_cpu_ms, 4),
                    "cli_minflt": cl_minflt,
                    "cli_rss_mib": round(cl_rss_mib, 3),
                    "cli_minus_stream_ms": round(cli_extra_ms, 4),
                    "cli_minus_stream_cpu_ms": round(cl_cpu_ms - st_cpu_ms, 4),
                    "cli_minus_stream_minflt": cl_minflt - st_minflt,
                    "exposed_load_plus_td_ms": round(exposed_load_td_ms, 4),
                    "residual_startup_exit_diff_ms": round(residual_ms, 4),
                    "cli_extra_frac_of_cli": round(cli_extra_ms / cl_wall_ms, 4),
                    "load_frac_of_cli": round(st_load_ms / cl_wall_ms, 4),
                    "cli_gbps": round(ub / cl_wall_ms / 1e6, 4),
                    "stream_gbps": round(ub / st_call_ms / 1e6, 4),
                    # Upper bound if load + td + input_unmap (~2/3 residual) were fully overlapped
                    "upper_bound_cli_ms_if_input_td_zero": round(st_call_ms + 0.5, 4),
                }
            )
        out[f] = {"gz_bytes": cb, "raw_bytes": ub, "rows": rows}
    return out


def main() -> None:
    payload = {
        "schema": "upigz-physical-cli-gap/v1",
        "receipts": RECEIPTS,
        "compete_0_1_5": summarize_compete(),
        "qual_0_1_5_rerun": summarize_qual(),
    }
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(json.dumps(payload, indent=2) + "\n")
    print(f"wrote {OUT}")
    for f in ("silesia", "wd-256"):
        print(f"\n=== i9 qual_0_1_5_rerun phase breakdown: {f} ===")
        for row in payload["qual_0_1_5_rerun"][f]["rows"]:
            print(
                f"  {row['threads']:2d}T: stream={row['stream_call_ms']:6.2f}ms "
                f"load={row['load_ms']:5.2f}ms ({100*row['load_frac_of_cli']:4.1f}%) "
                f"td={row['teardown_ms']:4.2f}ms rem={row['residual_startup_exit_diff_ms']:+5.2f}ms "
                f"| cli={row['cli_wall_ms']:6.2f}ms ({row['cli_gbps']:.3f} GB/s) "
                f"cli_extra={row['cli_minus_stream_ms']:5.2f}ms ({100*row['cli_extra_frac_of_cli']:4.1f}%) "
                f"diff_flt={row['cli_minus_stream_minflt']:.0f}"
            )


if __name__ == "__main__":
    main()
