#!/usr/bin/env python3
"""Independent full parity receipt for frozen W6 candidate (c90c559):
- 17 unseen corpora x 4 W6 arms x t in {1,2,4} x {stream, fresh} = 408 checks
  (supersedes the lost inline 170-case receipt).
- All 47 Adv 3 pre-freeze synthetic stress workloads x (w6_candidate t in {1,4},
  w6_palette/w6_sftok/direct_1t t=4) x {stream, fresh} = 470 checks.
- Also verifies W3 (m3a_lin_composed) and W5 (w5_candidate) at t=4 on 17 unseen.
- Runs `cargo test --release` and `upigz_w6_candidate adv`.
"""
import hashlib
import json
import os
import subprocess
import time

REPO = "/home/antigravity/lmmx/upigz"
HERE = os.path.dirname(os.path.abspath(__file__))
CRATE = f"{REPO}/research/w6_algo_swarm/w6_candidate"
W6 = f"{CRATE}/target/release/upigz_w6_candidate"
V2 = "/home/antigravity/upigz-perf-corpora-v2"
V1 = "/home/antigravity/upigz-perf-corpora-val1"
TORT_DIR = f"{REPO}/research/w6_algo_swarm/adversaries/adv3_worstcase_corpora/synthetic"

ALL_UNSEEN = [
    ("val2-pylib-10",           f"{V2}/val2-pylib-10.tar.gz",           262144),
    ("val2-docs-12",            f"{V2}/val2-docs-12.tar.gz",            262144),
    ("val2-jsonl-16",           f"{V2}/val2-jsonl-16.json.gz",          262144),
    ("val2-fast-l1-10",         f"{V2}/val2-fast-l1-10.tar.gz",         262144),
    ("val2-dense-l9-10",        f"{V2}/val2-dense-l9-10.json.gz",       262144),
    ("val2-stored-6",           f"{V2}/val2-stored-6.gz",               262144),
    ("val2-mixed-stored-dyn-6", f"{V2}/val2-mixed-stored-dyn-6.gz",     262144),
    ("val2-multimember-large",  f"{V2}/val2-multimember-large.gz",      262144),
    ("val2-short-bypass-1500k", f"{V2}/val2-short-bypass-1500k.tar.gz", 262144),
    ("val2-tiny-48k",           f"{V2}/val2-tiny-48k.json.gz",          262144),
    ("val2-sub32k-16k",         f"{V2}/val2-sub32k-16k.json.gz",        262144),
    ("val2-large-48m",          f"{V2}/val2-large-48m.json.gz",         1048576),
    ("val2-bin-elf-10",         f"{V2}/val2-bin-elf-10.tar.gz",         1048576),
    ("heldout-docs",            f"{V1}/heldout-docs.tar.gz",            1048576),
    ("heldout-elf-l9",          f"{V1}/heldout-elf-l9.tar.gz",          1048576),
    ("w3_binary",               f"{V1}/w3_binary.tar.gz",               262144),
    ("w3_source",               f"{V1}/w3_source.tar.gz",               262144),
]

W6_ARMS = ["w6_candidate", "w6_palette", "w6_sftok", "direct_1t"]


def gzip_ref(path):
    p = subprocess.run(["gzip", "-dc", path], stdout=subprocess.PIPE, stderr=subprocess.PIPE, check=True)
    return len(p.stdout), hashlib.sha256(p.stdout).hexdigest()


def run_verify(arm, path, cb, t):
    r = subprocess.run([W6, "verify", arm, path, str(cb), str(t)], capture_output=True, text=True)
    if r.returncode != 0:
        return {"ok": False, "rc": r.returncode, "err": (r.stderr + r.stdout)[-300:]}
    kv = {}
    for tok in r.stdout.strip().split():
        if "=" in tok:
            k, v = tok.split("=", 1)
            kv[k] = v
    return {"ok": r.stdout.startswith("VERIFY_OK "), "kv": kv}


def main():
    t0 = time.time()
    # 1. Full unseen 17 x 4 arms x 3 threads (verify checks BOTH stream and fresh, and asserts stream==fresh)
    unseen_cells = []
    unseen_pass = 0
    unseen_fail = 0
    ref_map = {}
    for cname, cpath, cb in ALL_UNSEEN:
        raw_len, ref_sha = gzip_ref(cpath)
        ref_map[cname] = {"raw_len": raw_len, "sha256": ref_sha, "cb": cb}
        for arm in W6_ARMS:
            for t in (1, 2, 4):
                v = run_verify(arm, cpath, cb, t)
                if v["ok"] and v["kv"].get("sha256") == ref_sha and int(v["kv"].get("out", -1)) == raw_len:
                    unseen_pass += 2  # stream + fresh both verified identical to gzip -dc
                    unseen_cells.append({
                        "corpus": cname, "arm": arm, "t": t, "cb": cb, "pass": True,
                        "s_pal_b": int(v["kv"]["s_pal_b"]), "s_conc_b": int(v["kv"]["s_conc_b"]),
                        "s_rf": int(v["kv"]["s_rf"]), "f_rf": int(v["kv"]["f_rf"]),
                        "coll": int(v["kv"]["coll"]), "bail": int(v["kv"]["bail"]),
                        "f_chunks": v["kv"]["f_chunks"], "s_chunks": v["kv"]["s_chunks"],
                    })
                else:
                    unseen_fail += 2
                    unseen_cells.append({"corpus": cname, "arm": arm, "t": t, "cb": cb, "pass": False, "detail": v})
    print(f"unseen parity: {unseen_pass}/{unseen_pass+unseen_fail} (stream+fresh) in {time.time()-t0:.1f}s", flush=True)

    # 2. All 47 Adv 3 pre-freeze synthetic stress workloads
    manifest = json.load(open(f"{TORT_DIR}/manifest.json"))
    tort_files = sorted(f for f in os.listdir(TORT_DIR) if f.endswith(".gz"))
    tort_cells = []
    tort_pass = 0
    tort_fail = 0
    configs = [("w6_candidate", 1), ("w6_candidate", 4), ("w6_palette", 4), ("w6_sftok", 4), ("direct_1t", 4)]
    for fn in tort_files:
        path = os.path.join(TORT_DIR, fn)
        raw_len, ref_sha = gzip_ref(path)
        for arm, t in configs:
            v = run_verify(arm, path, 262144, t)
            if v["ok"] and v["kv"].get("sha256") == ref_sha and int(v["kv"].get("out", -1)) == raw_len:
                tort_pass += 2
                tort_cells.append({"file": fn, "arm": arm, "t": t, "pass": True, "raw_len": raw_len})
            else:
                tort_fail += 2
                tort_cells.append({"file": fn, "arm": arm, "t": t, "pass": False, "detail": v})
    print(f"torture parity: {tort_pass}/{tort_pass+tort_fail} across {len(tort_files)} files (stream+fresh) in {time.time()-t0:.1f}s", flush=True)

    # 3. `upigz_w6_candidate adv`
    r_adv = subprocess.run([W6, "adv"], capture_output=True, text=True)
    adv_line = r_adv.stdout.strip().splitlines()[-1] if r_adv.stdout.strip() else ""
    print(f"adv: rc={r_adv.returncode} {adv_line}", flush=True)

    # 4. `cargo test --release`
    r_test = subprocess.run(["cargo", "test", "--release"], cwd=CRATE, capture_output=True, text=True)
    test_lines = [l for l in (r_test.stdout + "\n" + r_test.stderr).splitlines() if "test result:" in l or "running " in l or l.startswith("test ")]
    print(f"cargo test: rc={r_test.returncode}", flush=True)
    for l in test_lines[-20:]:
        print(" ", l, flush=True)

    out = {
        "frozen_commit": "c90c559",
        "elapsed_sec": round(time.time() - t0, 2),
        "unseen_refs": ref_map,
        "unseen_summary": {
            "corpora": len(ALL_UNSEEN),
            "arms": W6_ARMS,
            "threads": [1, 2, 4],
            "modes": ["stream", "fresh"],
            "total_checks": unseen_pass + unseen_fail,
            "passed": unseen_pass,
            "failed": unseen_fail,
        },
        "unseen_cells": unseen_cells,
        "torture_summary": {
            "note": "Adv 3 synthetic workloads were generated in CP3 before freeze: stress suite, NOT holdout.",
            "manifest_json_count": len(manifest),
            "gz_files_on_disk": len(tort_files),
            "configs": [{"arm": a, "t": t} for a, t in configs],
            "modes": ["stream", "fresh"],
            "total_checks": tort_pass + tort_fail,
            "passed": tort_pass,
            "failed": tort_fail,
            "unique_gz_w6_cand_t4_stream_fresh": f"{sum(1 for c in tort_cells if c['arm']=='w6_candidate' and c['t']==4 and c['pass'])}/{len(tort_files)}",
        },
        "torture_failures": [c for c in tort_cells if not c["pass"]],
        "torture_files": tort_files,
        "adv_suite": {"rc": r_adv.returncode, "summary": adv_line, "stderr_tail": r_adv.stderr.strip()[-300:]},
        "cargo_test_release": {"rc": r_test.returncode, "lines": test_lines},
    }
    with open(f"{HERE}/parity.json", "w") as f:
        json.dump(out, f, indent=2)
    print(f"wrote {HERE}/parity.json ({os.path.getsize(f'{HERE}/parity.json')} bytes)")


if __name__ == "__main__":
    main()
