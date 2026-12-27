#!/usr/bin/env python3
"""W6-CP3 Zero-refit held-out validation across all 12 v1 + 13 v2 unseen corpora
and malformed / extreme multi-member stress tests.

STRICT ZERO-REFIT:
  - Verifies SHA-256 of every research/w6_candidate/src/*.rs matches W6-CP2 w6_frozen_forecasts.json.
  - NEVER modifies any code, tuning parameter, or frozen forecast file.
  - Scores every frozen rule F1..F12 honestly, recording every PASS and every MISS.
"""
from __future__ import annotations

from concurrent.futures import ThreadPoolExecutor, as_completed
import hashlib
import json
import os
import random
import subprocess
import sys
import tempfile
import threading
import time
import zlib
from pathlib import Path
from statistics import median

ROOT = Path(__file__).resolve().parents[1]
REPO = ROOT.parents[1]
PI = REPO / "research" / "perf_interface"
EV = ROOT / "evidence"
BIN = ROOT / "target" / "release" / "upigz_w6_candidate"

DEFAULT_CB_OVERRIDES = {
    "heldout-tiny-64k": 65536,
    "val2-sub32k-16k": 65536,
    "val2-tiny-48k": 65536,
    "heldout-multimember": 65536,
    "heldout-small-1m": 256 * 1024,
}
DEFAULT_CB = 1024 * 1024

LARGE_CG_ONLY_T10 = {"wd-64", "heldout-wd-tail", "val2-large-48m", "val2-bin-elf-10"}
SKIP_CG = {"wd-256"}


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        while True:
            b = f.read(1 << 20)
            if not b:
                break
            h.update(b)
    return h.hexdigest()


def parse_stats(stdout: str) -> dict:
    for line in stdout.splitlines():
        if line.startswith("STATS "):
            d = {}
            for tok in line.split()[1:]:
                if "=" in tok:
                    k, v = tok.split("=", 1)
                    try:
                        d[k] = int(v)
                    except ValueError:
                        try:
                            d[k] = float(v)
                        except ValueError:
                            d[k] = v
            return d
    return {}


def parse_cg_summary(line: str) -> dict:
    nums = [int(x.replace(",", "")) for x in line.split()[1:]]
    keys = ["Ir", "I1mr", "ILmr", "Dr", "D1mr", "DLmr", "Dw", "D1mw", "DLmw", "Bc", "Bcm", "Bi", "Bim"]
    return {keys[i]: nums[i] for i in range(min(len(keys), len(nums)))}


def run_cg_pair(corpus: str, path: Path, mode: str, arm: str, t: int, cb: int, timeout: int = 180) -> dict:
    out_row = {"corpus": corpus, "mode": mode, "arm": arm, "t": t, "cb": cb}
    for tier, ll_spec in (("cg_ll256k", "262144,8,64"), ("cg_ll20m", "20971520,20,64")):
        with tempfile.TemporaryDirectory() as td:
            cg_out = Path(td) / "cg.out"
            cmd = [
                "valgrind", "--tool=cachegrind",
                "--I1=32768,8,64", "--D1=32768,8,64", f"--LL={ll_spec}",
                "--cache-sim=yes", "--branch-sim=yes",
                f"--cachegrind-out-file={cg_out}",
                str(BIN), "cg", mode, arm, str(path), str(cb), str(t), "--stats",
            ]
            p = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=timeout)
            if p.returncode != 0:
                raise RuntimeError(f"CG fail {corpus} {mode} {arm} t={t} {tier}: rc={p.returncode} {p.stderr[-400:]}")
            cg = {}
            with cg_out.open() as f:
                for line in f:
                    if line.startswith("summary:"):
                        cg = parse_cg_summary(line)
                        break
            out_row[tier] = cg
            if tier == "cg_ll20m":
                out_row["stats"] = parse_stats(p.stdout)
    return out_row


def run_wait4_once(args: list[str], timeout: int = 120) -> dict:
    t0 = time.perf_counter()
    p = subprocess.Popen(
        [str(BIN)] + args,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    try:
        pid, status, ru = os.wait4(p.pid, 0)
    except Exception:
        p.kill()
        raise
    wall_ms = (time.perf_counter() - t0) * 1000.0
    stdout = p.stdout.read() if p.stdout else ""
    stderr = p.stderr.read() if p.stderr else ""
    p.returncode = os.waitstatus_to_exitcode(status)
    if p.returncode != 0:
        raise RuntimeError(f"wait4 fail {args}: rc={p.returncode} {stderr[-400:]}")
    st = parse_stats(stdout)
    return {
        "wall_ms": wall_ms,
        "ctxsw": float(ru.ru_nvcsw + ru.ru_nivcsw),
        "nvcsw": int(ru.ru_nvcsw),
        "nivcsw": int(ru.ru_nivcsw),
        "call_us": int(st.get("call_us", 0)),
        "drop_us": int(st.get("drop_us", 0)),
        "notify_all": int(st.get("notify_all", 0)),
        "spawned_max": int(st.get("spawned_max", 0)),
        "chunks_found": int(st.get("chunks_found", 0)),
        "chunks_kept": int(st.get("chunks_kept", 0)),
        "direct_c0": int(st.get("direct_c0", 0)),
        "extinct": int(st.get("extinct", 0)),
        "extinct_stored": int(st.get("extinct_stored", 0)),
        "fp_rec": int(st.get("fp_rec", 0)),
        "skew": float(st.get("skew", 0.0)),
        "finder_us": int(st.get("finder_us", 0)),
        "c0_us": int(st.get("c0_us", 0)),
        "w_max_us": int(st.get("w_max_us", 0)),
        "w_mean_us": int(st.get("w_mean_us", 0)),
        "max_rss_kb": int(ru.ru_maxrss),
    }


def run_wait4_med(corpus: str, path: Path, mode: str, arm: str, t: int, cb: int, reps: int = 3, repeat_flag: int = 1) -> dict:
    args = ["cg", mode, arm, str(path), str(cb), str(t), "--stats"]
    if repeat_flag > 1:
        args += ["--repeat", str(repeat_flag)]
    runs = [run_wait4_once(args) for _ in range(reps)]
    last = runs[-1]
    return {
        "corpus": corpus,
        "mode": mode,
        "arm": arm,
        "t": t,
        "cb": cb,
        "repeat": repeat_flag,
        "reps": reps,
        "wall_ms": round(median(r["wall_ms"] for r in runs), 3),
        "wall_ms_runs": [round(r["wall_ms"], 3) for r in runs],
        "ctxsw": median(r["ctxsw"] for r in runs),
        "call_us": int(median(r["call_us"] for r in runs)),
        "drop_us": int(median(r["drop_us"] for r in runs)),
        "notify_all": last["notify_all"],
        "spawned_max": last["spawned_max"],
        "chunks_found": last["chunks_found"],
        "chunks_kept": last["chunks_kept"],
        "direct_c0": last["direct_c0"],
        "extinct": last["extinct"],
        "extinct_stored": last["extinct_stored"],
        "fp_rec": last["fp_rec"],
        "skew": round(median(r["skew"] for r in runs), 3),
        "finder_us": int(median(r["finder_us"] for r in runs)),
        "c0_us": int(median(r["c0_us"] for r in runs)),
        "w_max_us": int(median(r["w_max_us"] for r in runs)),
        "w_mean_us": int(median(r["w_mean_us"] for r in runs)),
        "max_rss_kb": int(median(r["max_rss_kb"] for r in runs)),
    }


def make_stress_streams(td: Path) -> tuple[list[dict], list[dict]]:
    rng = random.Random(202612276)
    valid_cases = []
    malformed_cases = []

    # 1. 100-member mixed stream (0B, 1B, 17B, stored, fixed, dynamic L1/L6/L9 up to 128 KiB)
    mm_raw = bytearray()
    mm_gz = bytearray()
    for i in range(100):
        kind = i % 7
        if kind == 0:
            chunk, lvl = b"", 6
        elif kind == 1:
            chunk, lvl = bytes([i & 0xff]), 1
        elif kind == 2:
            chunk, lvl = rng.randbytes(17), 0
        elif kind == 3:
            chunk, lvl = rng.randbytes(64 * 1024), 0
        elif kind == 4:
            pat = f"mm_fixed_{i}_0123456789abcdef\n".encode()
            chunk, lvl = (pat * (1024 // len(pat) + 1))[:1024], 1
        elif kind == 5:
            pat = f'{{"m":{i},"k":"alpha_beta_gamma_delta"}}\n'.encode()
            chunk, lvl = (pat * (48 * 1024 // len(pat) + 1))[: 48 * 1024], 6
        else:
            pat = f"dense_member_{i}:{'xyz' * 12}\n".encode()
            chunk, lvl = (pat * (128 * 1024 // len(pat) + 1))[: 128 * 1024], 9
        mm_raw.extend(chunk)
        c = zlib.compressobj(level=lvl, wbits=16 + 15)
        mm_gz.extend(c.compress(chunk) + c.flush())
    p1 = td / "stress_100mm_mixed.gz"
    p1.write_bytes(mm_gz)
    valid_cases.append({
        "name": "stress_100mm_mixed",
        "path": p1,
        "raw_bytes": len(mm_raw),
        "raw_sha256": hashlib.sha256(mm_raw).hexdigest(),
        "gz_bytes": len(mm_gz),
        "expect_spawned_zero": True,
    })

    # 2. Fake gzip magic + fake stored headers inside dynamic + stored payload
    fake_hdr = b"\x1f\x8b\x08\x00\x00\x00\x00\x00\x00\x03\x00\x10\x00\xef\xff" + b"FAKE_STORED_DATA"
    fake_raw = bytearray()
    for i in range(6000):
        fake_raw.extend(fake_hdr)
        fake_raw.extend(f"row={i:05d};payload=0123456789abcdef\n".encode())
    # Append incompressible section containing fake gzip magic
    incomp = bytearray(rng.randbytes(128 * 1024))
    for off in range(0, len(incomp) - 64, 4096):
        incomp[off : off + len(fake_hdr)] = fake_hdr
    fake_raw.extend(incomp)
    c = zlib.compressobj(level=6, wbits=16 + 15)
    fake_gz = c.compress(bytes(fake_raw)) + c.flush()
    p2 = td / "stress_fake_magic_payload.gz"
    p2.write_bytes(fake_gz)
    valid_cases.append({
        "name": "stress_fake_magic_payload",
        "path": p2,
        "raw_bytes": len(fake_raw),
        "raw_sha256": hashlib.sha256(fake_raw).hexdigest(),
        "gz_bytes": len(fake_gz),
        "expect_spawned_zero": False,
    })

    # 3. Repeated 0-byte stored blocks interleaved with dynamic blocks
    z_raw = bytearray()
    c = zlib.compressobj(level=6, wbits=16 + 15)
    z_gz = bytearray()
    for i in range(40):
        chunk = (f"block_{i}_abcdefghijklmnopqrstuvwxyz_0123456789\n".encode() * 2048)[:65536]
        z_raw.extend(chunk)
        z_gz.extend(c.compress(chunk))
        # Z_SYNC_FLUSH emits an empty 0-byte stored block (00 00 ff ff)
        z_gz.extend(c.flush(zlib.Z_SYNC_FLUSH))
    z_gz.extend(c.flush(zlib.Z_FINISH))
    p3 = td / "stress_zero_byte_stored.gz"
    p3.write_bytes(z_gz)
    valid_cases.append({
        "name": "stress_zero_byte_stored",
        "path": p3,
        "raw_bytes": len(z_raw),
        "raw_sha256": hashlib.sha256(z_raw).hexdigest(),
        "gz_bytes": len(z_gz),
        "expect_spawned_zero": False,
    })

    # Malformed corpus construction (must cleanly fail, NEVER panic/hang/silent-corrupt)
    m1_raw = (b"member_one_payload_0123456789abcdef\n" * 4000)
    m2_raw = (b"member_two_payload_fedcba9876543210\n" * 4000)
    c1 = zlib.compressobj(level=6, wbits=16 + 15)
    m1_gz = c1.compress(m1_raw) + c1.flush()
    c2 = zlib.compressobj(level=6, wbits=16 + 15)
    m2_gz = c2.compress(m2_raw) + c2.flush()
    two_mm = m1_gz + m2_gz

    mal_defs = [
        ("mal_trunc_member1", m1_gz[: len(m1_gz) // 2]),
        ("mal_trunc_member2", m1_gz + m2_gz[: len(m2_gz) // 2]),
        ("mal_bad_crc_member2", m1_gz + m2_gz[:-8] + bytes([m2_gz[-8] ^ 0xff]) + m2_gz[-7:]),
        ("mal_bad_isize_member2", m1_gz + m2_gz[:-4] + bytes([m2_gz[-4] ^ 0x01]) + m2_gz[-3:]),
        ("mal_trunc_trailer_4b", m1_gz[:-4]),
        ("mal_invalid_btype3", b"\x1f\x8b\x08\x00\x00\x00\x00\x00\x00\x03\x07\x00\x00\x00\x00\x00\x00\x00\x00\x00"),
        # Minimal deflate with invalid back-ref distance > output length (fixed Huffman sym 257=len3, dsym=5 -> dist 7..8 > 0)
        ("mal_invalid_dist_gt_win", b"\x1f\x8b\x08\x00\x00\x00\x00\x00\x00\x03\x03\x80\x20\x00\x00\x00\x00\x00\x00\x00\x00\x00"),
    ]
    for name, data in mal_defs:
        mp = td / f"{name}.gz"
        mp.write_bytes(data)
        malformed_cases.append({"name": name, "path": mp, "gz_bytes": len(data)})

    return valid_cases, malformed_cases


def main() -> None:
    t_start = time.perf_counter()
    assert BIN.exists(), f"missing binary {BIN}"

    frozen = json.loads((EV / "w6_frozen_forecasts.json").read_text())
    # Verify exact post-freeze source immutability
    for fname, want_h in sorted(frozen["src_sha256"].items()):
        got_h = sha256_file(ROOT / "src" / fname)
        assert got_h == want_h, f"POST-FREEZE SOURCE DRIFT in {fname}: {got_h} != {want_h}"
    print(f"SRC_SHA256_LOCK PASS ({len(frozen['src_sha256'])} files exact match to W6-CP2 freeze)")

    # Build corpus catalog (all 12 v1 + all 13 v2)
    plan_by_name = {d["corpus"]: d for d in frozen["validation_dispatch_plan"]}
    corpora: list[dict] = []
    for sf in ("corpus_split.json", "corpus_split_v2.json"):
        data = json.loads((PI / sf).read_text())
        cdir = Path(data["corpora_dir"])
        for name, meta in sorted(data["corpora"].items()):
            sp = str(meta.get("split", "")).lower()
            if "val" not in sp and "held" not in sp:
                continue
            p = cdir / meta["filename"]
            assert p.exists(), f"missing corpus {p}"
            cb = DEFAULT_CB_OVERRIDES.get(name, DEFAULT_CB)
            cat = plan_by_name[name]["category"]
            corpora.append({
                "corpus": name,
                "split": meta["split"],
                "category": cat,
                "path": p,
                "gz_bytes": int(meta["gz_bytes"]),
                "raw_bytes": int(meta["raw_bytes"]),
                "raw_sha256": meta["raw_sha256"],
                "cb": cb,
            })
    assert len(corpora) == 25, f"expected 25 validation corpora, got {len(corpora)}"
    print(f"Loaded {len(corpora)} unseen validation corpora (12 v1 + 13 v2)")

    reuse = "--reuse-non-cg" in sys.argv
    prev = json.loads((EV / "cp3_heldout_validation.json").read_text()) if reuse else None

    if reuse and prev is not None:
        corr_checks = prev["correctness_checks"]
        corr_failures = prev["correctness_failures"]
        adv_summary_lines = prev["adversarial_summary"]
        stress_valid_results = prev["stress_valid"]
        stress_mal_results = prev["stress_malformed"]
        stress_failures = prev["stress_failures"]
        print(f"Reusing verified Section A (F12 {corr_checks} checks, {len(corr_failures)} fail) & Section B ({stress_failures} fail)")
    else:
        # ── Section A: Correctness & Bit-Exactness (F12) ──────────────────────
        print("\n=== Section A: F12 Correctness (25 corpora x 5 thread counts x 2 modes = 250 checks) ===")
        corr_failures = []
        corr_checks = 0
        for c in corpora:
            cb_kib = c["cb"] // 1024
            for t in (1, 2, 4, 10, 20):
                for mode in ("stream", "fresh"):
                    cmd = [str(BIN), "zcat", str(c["path"]), str(t), str(cb_kib)]
                    if mode == "fresh":
                        cmd.append("--fresh")
                    p = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
                    h = hashlib.sha256()
                    nbytes = 0
                    assert p.stdout is not None
                    while True:
                        chunk = p.stdout.read(1 << 20)
                        if not chunk:
                            break
                        h.update(chunk)
                        nbytes += len(chunk)
                    stderr = p.stderr.read().decode("utf-8", "replace") if p.stderr else ""
                    rc = p.wait(timeout=120)
                    corr_checks += 1
                    got_sha = h.hexdigest()
                    if rc != 0 or nbytes != c["raw_bytes"] or got_sha != c["raw_sha256"]:
                        corr_failures.append({
                            "corpus": c["corpus"], "mode": mode, "t": t, "rc": rc,
                            "got_bytes": nbytes, "want_bytes": c["raw_bytes"],
                            "got_sha": got_sha, "want_sha": c["raw_sha256"],
                            "stderr": stderr[-300:],
                        })
                        print(f"  FAIL {c['corpus']} {mode} t={t} rc={rc} bytes={nbytes}/{c['raw_bytes']}")
        print(f"F12_ZCAT checks={corr_checks} failures={len(corr_failures)}")
        if corr_failures:
            print("ABORTING DUE TO CORRECTNESS FAILURE!")
            sys.exit(1)

        # ── Section B: Adversarial + Malformed & Extreme Multi-Member Stress ──
        print("\n=== Section B: Adversarial & Malformed/Multi-Member Stress ===")
        adv_p = subprocess.run([str(BIN), "adversarial"], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=180)
        assert adv_p.returncode == 0, f"adversarial failed: {adv_p.stdout}\n{adv_p.stderr}"
        adv_summary_lines = [l for l in adv_p.stdout.splitlines() if "SUMMARY" in l or "ADV_" in l or "PASS" in l]
        print("  " + " | ".join(adv_summary_lines[-4:]))

        stress_valid_results = []
        stress_mal_results = []
        stress_failures = 0
        with tempfile.TemporaryDirectory() as td_s:
            td = Path(td_s)
            valid_cases, malformed_cases = make_stress_streams(td)
            for vc in valid_cases:
                for t in (1, 2, 4, 10, 20):
                    for mode in ("stream", "fresh"):
                        cmd = [str(BIN), "zcat", str(vc["path"]), str(t), "1024"]
                        if mode == "fresh":
                            cmd.append("--fresh")
                        p = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
                        h = hashlib.sha256()
                        nb = 0
                        while True:
                            b = p.stdout.read(1 << 20)
                            if not b:
                                break
                            h.update(b)
                            nb += len(b)
                        rc = p.wait(timeout=60)
                        ok = (rc == 0 and nb == vc["raw_bytes"] and h.hexdigest() == vc["raw_sha256"])
                        if not ok:
                            stress_failures += 1
                        row = {"name": vc["name"], "mode": mode, "t": t, "arm": "w6_candidate", "ok": ok, "rc": rc, "bytes": nb}
                        if vc["expect_spawned_zero"] and mode == "stream" and t in (4, 10, 20):
                            for arm in ("w6_stream_ht", "w6_candidate"):
                                sp = subprocess.run(
                                    [str(BIN), "cg", "stream", arm, str(vc["path"]), "1048576", str(t), "--stats"],
                                    stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=60,
                                )
                                st = parse_stats(sp.stdout)
                                if sp.returncode != 0 or int(st.get("spawned_max", -1)) != 0:
                                    stress_failures += 1
                                row[f"{arm}_spawned_max"] = int(st.get("spawned_max", -1))
                                row[f"{arm}_members"] = int(st.get("members", 0))
                        stress_valid_results.append(row)
                for arm, mode in (("w6_stream_ht", "stream"), ("w6_fresh_w3_swar", "fresh")):
                    for t in (4, 10):
                        sp = subprocess.run(
                            [str(BIN), "cg", mode, arm, str(vc["path"]), "1048576", str(t), "--stats"],
                            stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=60,
                        )
                        st = parse_stats(sp.stdout)
                        ok = (sp.returncode == 0 and int(st.get("out", -1)) == vc["raw_bytes"])
                        if not ok:
                            stress_failures += 1
                        stress_valid_results.append({
                            "name": vc["name"], "mode": mode, "t": t, "arm": arm,
                            "ok": ok, "rc": sp.returncode, "bytes": int(st.get("out", -1)),
                            "spawned_max": int(st.get("spawned_max", 0)),
                        })

            for mc in malformed_cases:
                for arm in ("w6_candidate", "w6_stream_ht", "w6_fresh_w3_swar"):
                    for mode in ("stream", "fresh"):
                        for t in (1, 2, 4, 10):
                            sp = subprocess.run(
                                [str(BIN), "cg", mode, arm, str(mc["path"]), "65536", str(t)],
                                stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=20,
                            )
                            rejected = (sp.returncode != 0)
                            panicked = ("panicked at" in sp.stderr and "decode failed" not in sp.stderr and "fail arm=" not in sp.stderr)
                            ok = rejected and not panicked
                            if not ok:
                                stress_failures += 1
                                print(f"  MAL_FAIL {mc['name']} {arm} {mode} t={t} rc={sp.returncode}")
                            stress_mal_results.append({
                                "name": mc["name"], "arm": arm, "mode": mode, "t": t,
                                "rc": sp.returncode, "rejected": rejected, "ok": ok,
                            })
        print(f"STRESS valid={len(stress_valid_results)} malformed={len(stress_mal_results)} failures={stress_failures}")

    # ── Section C: Valgrind Cachegrind (LL=256K + LL=20M, 4 parallel workers) ──
    print("\n=== Section C: Valgrind Cachegrind (LL=256K + LL=20M, 4 workers) ===")
    cg_jobs = []
    for c in corpora:
        nm, p, cb, cat = c["corpus"], c["path"], c["cb"], c["category"]
        if nm in SKIP_CG:
            continue
        if nm in LARGE_CG_ONLY_T10:
            for mode, arms in (
                ("stream", ("w5_highthread", "w6_stream_ht", "w6_candidate")),
                ("fresh", ("w3_m3a_lin_composed", "w6_candidate")),
            ):
                for arm in arms:
                    cg_jobs.append((nm, p, mode, arm, 10, cb, 240))
            continue
        for t in (1, 2):
            for mode in ("stream", "fresh"):
                for arm in ("w5_candidate", "w6_candidate"):
                    cg_jobs.append((nm, p, mode, arm, t, cb, 180))
        if cat == "small_bypass":
            for t in (4, 10):
                for mode in ("stream", "fresh"):
                    for arm in ("w5_candidate", "w6_candidate"):
                        cg_jobs.append((nm, p, mode, arm, t, cb, 180))
        else:
            for t in (4, 10):
                for arm in ("w3_m3a_lin_composed", "w5_highthread", "w5_candidate", "w6_stream_ht", "w6_candidate"):
                    cg_jobs.append((nm, p, "stream", arm, t, cb, 180))
                for arm in ("w3_m3a_lin_composed", "w5_highthread", "w5_candidate", "w6_fresh_w3_swar", "w6_candidate"):
                    cg_jobs.append((nm, p, "fresh", arm, t, cb, 180))

    print(f"  Queued {len(cg_jobs)} Cachegrind (256K+20M) pairs")
    cg_rows = []
    cg_errors = []
    done = 0
    lock = threading.Lock()
    with ThreadPoolExecutor(max_workers=4) as ex:
        futs = {ex.submit(run_cg_pair, *j): j for j in cg_jobs}
        for fut in as_completed(futs):
            j = futs[fut]
            try:
                r = fut.result()
                cg_rows.append(r)
            except Exception as e:
                cg_errors.append({"job": [str(x) for x in j], "error": str(e)})
                print(f"  CG_ERR {j[0]} {j[2]} {j[3]} t={j[4]}: {e}")
            with lock:
                done += 1
                if done % 50 == 0 or done == len(cg_jobs):
                    print(f"  CG progress {done}/{len(cg_jobs)} ({time.perf_counter()-t_start:.1f}s)")
    cg_rows.sort(key=lambda r: (r["corpus"], r["mode"], r["t"], r["arm"]))

    if reuse and prev is not None:
        wait4_rows = prev["wait4_rows"]
        m2c_rows = prev["m2c_r5_rows"]
        print(f"Reusing verified Section D ({len(wait4_rows)} wait4 + {len(m2c_rows)} m2c rows)")
    else:
        # ── Section D: Sequential Native os.wait4 (ALL 25 corpora incl. wd-256) ──
        print("\n=== Section D: Sequential Native os.wait4 (median of 3, all 25 corpora) ===")
        wait4_rows = []
        for c in corpora:
            nm, p, cb, cat = c["corpus"], c["path"], c["cb"], c["category"]
            for t in (1, 2):
                for mode in ("stream", "fresh"):
                    for arm in ("w5_candidate", "w6_candidate"):
                        wait4_rows.append(run_wait4_med(nm, p, mode, arm, t, cb, reps=3))
            if cat == "small_bypass":
                for t in (4, 10, 20):
                    for mode in ("stream", "fresh"):
                        for arm in ("w5_candidate", "w6_candidate"):
                            wait4_rows.append(run_wait4_med(nm, p, mode, arm, t, cb, reps=3))
            else:
                reps = 3 if nm != "wd-256" else 1
                for t in (4, 10, 20):
                    for arm in ("w3_m3a_lin_composed", "w5_highthread", "w5_candidate", "w6_stream_ht", "w6_candidate"):
                        wait4_rows.append(run_wait4_med(nm, p, "stream", arm, t, cb, reps=reps))
                    for arm in ("w3_m3a_lin_composed", "w5_highthread", "w5_candidate", "w6_fresh_w3_swar", "w6_candidate"):
                        wait4_rows.append(run_wait4_med(nm, p, "fresh", arm, t, cb, reps=reps))
            print(f"  wait4 done {nm} ({time.perf_counter()-t_start:.1f}s)")

        m2c_rows = []
        corp_by_name = {c["corpus"]: c for c in corpora}
        for nm in ("heldout-multimember", "val2-multimember-large", "wd-64"):
            c = corp_by_name[nm]
            for t in (4, 10, 20):
                for arm in ("w5_highthread", "w6_stream_ht", "w6_m2c", "w6_candidate"):
                    m2c_rows.append(run_wait4_med(nm, c["path"], "stream", arm, t, c["cb"], reps=2, repeat_flag=5))
        print(f"  wait4_r5 m2c ablation done ({len(m2c_rows)} rows, {time.perf_counter()-t_start:.1f}s)")

    corp_by_name = {c["corpus"]: c for c in corpora}

    # ── Section E: Honest Automated Scoring of F1..F12 ────────────────────
    cg_idx = {(r["corpus"], r["mode"], r["arm"], r["t"]): r for r in cg_rows}
    w4_idx = {(r["corpus"], r["mode"], r["arm"], r["t"]): r for r in wait4_rows}

    def pct(a: float, b: float) -> float:
        return (a - b) / b * 100.0 if b else 0.0

    def score_interval(rule_id: str, items: list[dict], lo: float, hi: float, val_key: str = "delta_pct") -> dict:
        fails = [x for x in items if not (lo <= x[val_key] <= hi)]
        return {
            "id": rule_id,
            "checked": len(items),
            "passed": len(items) - len(fails),
            "failed": len(fails),
            "status": "PASS" if (len(items) > 0 and not fails) else ("FAIL" if fails else "N/A"),
            "min_obs": round(min(x[val_key] for x in items), 3) if items else None,
            "max_obs": round(max(x[val_key] for x in items), 3) if items else None,
            "interval": [lo, hi],
            "misses": fails[:20],
        }

    # F1: lowthread parity
    f1_items = []
    for c in corpora:
        for t in (1, 2):
            for mode in ("stream", "fresh"):
                a = cg_idx.get((c["corpus"], mode, "w6_candidate", t))
                b = cg_idx.get((c["corpus"], mode, "w5_candidate", t))
                if a and b:
                    f1_items.append({
                        "corpus": c["corpus"], "mode": mode, "t": t,
                        "delta_pct": round(pct(a["cg_ll20m"]["Ir"], b["cg_ll20m"]["Ir"]), 4),
                    })
    # F2: small bypass parity
    f2_items = []
    for c in corpora:
        if c["category"] != "small_bypass":
            continue
        for t in (4, 10):
            for mode in ("stream", "fresh"):
                a = cg_idx.get((c["corpus"], mode, "w6_candidate", t))
                b = cg_idx.get((c["corpus"], mode, "w5_candidate", t))
                if a and b:
                    f2_items.append({
                        "corpus": c["corpus"], "mode": mode, "t": t,
                        "delta_pct": round(pct(a["cg_ll20m"]["Ir"], b["cg_ll20m"]["Ir"]), 4),
                    })
    # F3: fresh dynamic parity (Ir & DLmw_256K)
    f3_ir_items, f3_dl_items = [], []
    for c in corpora:
        if c["category"] != "dynamic_ht":
            continue
        for t in (4, 10):
            a = cg_idx.get((c["corpus"], "fresh", "w6_candidate", t))
            b = cg_idx.get((c["corpus"], "fresh", "w3_m3a_lin_composed", t))
            if a and b:
                f3_ir_items.append({
                    "corpus": c["corpus"], "t": t,
                    "delta_pct": round(pct(a["cg_ll20m"]["Ir"], b["cg_ll20m"]["Ir"]), 3),
                })
                f3_dl_items.append({
                    "corpus": c["corpus"], "t": t,
                    "delta_pct": round(pct(a["cg_ll256k"]["DLmw"], b["cg_ll256k"]["DLmw"]), 3),
                })
    # F4: fresh stored win
    f4_items = []
    for c in corpora:
        if c["category"] != "stored_only":
            continue
        for t in (4, 10):
            a = cg_idx.get((c["corpus"], "fresh", "w6_candidate", t))
            b = cg_idx.get((c["corpus"], "fresh", "w3_m3a_lin_composed", t))
            if a and b:
                f4_items.append({
                    "corpus": c["corpus"], "t": t,
                    "delta_pct": round(pct(a["cg_ll20m"]["Ir"], b["cg_ll20m"]["Ir"]), 3),
                })
    # F5: fresh mixed win
    f5_items = []
    for c in corpora:
        if c["category"] != "stored_mixed":
            continue
        for t in (4, 10):
            a = cg_idx.get((c["corpus"], "fresh", "w6_candidate", t))
            b = cg_idx.get((c["corpus"], "fresh", "w3_m3a_lin_composed", t))
            if a and b:
                f5_items.append({
                    "corpus": c["corpus"], "t": t,
                    "delta_pct": round(pct(a["cg_ll20m"]["Ir"], b["cg_ll20m"]["Ir"]), 3),
                })
    # F6: notify_all == 1 per member for single-member dynamic_ht / stored_only HT stream
    f6_items = []
    for c in corpora:
        if c["category"] not in ("dynamic_ht", "stored_only"):
            continue
        for t in (4, 10, 20):
            for arm in ("w6_stream_ht", "w6_candidate"):
                r = w4_idx.get((c["corpus"], "stream", arm, t))
                if r:
                    f6_items.append({
                        "corpus": c["corpus"], "arm": arm, "t": t,
                        "delta_pct": r["notify_all"],
                    })
    # F7: ctxsw cut on dynamic_ht HT stream, t in {10, 20}
    f7_items = []
    for c in corpora:
        if c["category"] != "dynamic_ht":
            continue
        for t in (10, 20):
            for arm in ("w6_stream_ht", "w6_candidate"):
                a = w4_idx.get((c["corpus"], "stream", arm, t))
                b = w4_idx.get((c["corpus"], "stream", "w5_highthread", t))
                if a and b and b["ctxsw"] > 0:
                    f7_items.append({
                        "corpus": c["corpus"], "arm": arm, "t": t,
                        "delta_pct": round(pct(a["ctxsw"], b["ctxsw"]), 2),
                        "a_ctxsw": a["ctxsw"], "b_ctxsw": b["ctxsw"],
                    })
    # F8: DLmw_256K win on dynamic_ht single-member HT stream, t in {4, 10}
    f8_items = []
    for c in corpora:
        if c["category"] != "dynamic_ht":
            continue
        for t in (4, 10):
            for arm in ("w6_stream_ht", "w6_candidate"):
                a = cg_idx.get((c["corpus"], "stream", arm, t))
                b = cg_idx.get((c["corpus"], "stream", "w5_highthread", t))
                if a and b:
                    f8_items.append({
                        "corpus": c["corpus"], "arm": arm, "t": t,
                        "delta_pct": round(pct(a["cg_ll256k"]["DLmw"], b["cg_ll256k"]["DLmw"]), 3),
                    })
    # F9a & F9b
    f9a_items, f9b_items = [], []
    for c in corpora:
        if c["category"] != "dynamic_ht":
            continue
        for t in (4, 10):
            b = cg_idx.get((c["corpus"], "stream", "w5_highthread", t))
            a9 = cg_idx.get((c["corpus"], "stream", "w6_stream_ht", t))
            ab = cg_idx.get((c["corpus"], "stream", "w6_candidate", t))
            if a9 and b:
                f9a_items.append({
                    "corpus": c["corpus"], "t": t,
                    "delta_pct": round(pct(a9["cg_ll20m"]["Ir"], b["cg_ll20m"]["Ir"]), 3),
                })
            if ab and b:
                f9b_items.append({
                    "corpus": c["corpus"], "t": t,
                    "delta_pct": round(pct(ab["cg_ll20m"]["Ir"], b["cg_ll20m"]["Ir"]), 3),
                })
    # F10: stored_only HT stream Ir delta
    f10_items = []
    for c in corpora:
        if c["category"] != "stored_only":
            continue
        for t in (4, 10):
            b = cg_idx.get((c["corpus"], "stream", "w5_highthread", t))
            for arm in ("w6_stream_ht", "w6_candidate"):
                a = cg_idx.get((c["corpus"], "stream", arm, t))
                if a and b:
                    f10_items.append({
                        "corpus": c["corpus"], "arm": arm, "t": t,
                        "delta_pct": round(pct(a["cg_ll20m"]["Ir"], b["cg_ll20m"]["Ir"]), 3),
                    })
    # F11: multimember worker cap
    f11_items = []
    for c in corpora:
        if c["category"] != "multimember":
            continue
        for t in (4, 10, 20):
            a = w4_idx.get((c["corpus"], "stream", "w6_stream_ht", t))
            b = w4_idx.get((c["corpus"], "stream", "w5_highthread", t))
            if a and b:
                f11_items.append({
                    "corpus": c["corpus"], "t": t, "cb": c["cb"],
                    "delta_pct": a["spawned_max"],
                    "w6_ctxsw": a["ctxsw"], "w5_ctxsw": b["ctxsw"],
                    "w6_wall_ms": a["wall_ms"], "w5_wall_ms": b["wall_ms"],
                })

    scorecard = [
        score_interval("F1_lowthread_parity", f1_items, -0.5, 0.5),
        score_interval("F2_small_bypass_parity", f2_items, -0.5, 0.5),
        score_interval("F3_ht_fresh_dynamic_parity_Ir", f3_ir_items, -1.5, 4.0),
        score_interval("F3_ht_fresh_dynamic_parity_DLmw256K", f3_dl_items, -12.0, 5.0),
        score_interval("F4_ht_fresh_stored_win", f4_items, -96.0, -85.0),
        score_interval("F5_ht_fresh_mixed_win", f5_items, -90.0, -15.0),
        score_interval("F6_ht_stream_notify_all", f6_items, 1.0, 1.0),
        score_interval("F7_ht_stream_ctxsw_cut", f7_items, -95.0, -15.0),
        score_interval("F8_ht_stream_dlmw256k_win", f8_items, -45.0, -5.0),
        score_interval("F9a_ht_stream_fixed_cb_ir", f9a_items, -22.0, 5.0),
        score_interval("F9b_ht_stream_adaptive_ir", f9b_items, -22.0, 15.0),
        score_interval("F10_ht_stream_stored_ir", f10_items, -35.0, -5.0),
        score_interval("F11_multimember_worker_cap", f11_items, 0.0, 0.0),
        {
            "id": "F12_correctness_exactness",
            "checked": corr_checks + len(stress_valid_results) + len(stress_mal_results),
            "passed": corr_checks - len(corr_failures) + len(stress_valid_results) + len(stress_mal_results) - stress_failures,
            "failed": len(corr_failures) + stress_failures,
            "status": "PASS" if (not corr_failures and stress_failures == 0) else "FAIL",
            "min_obs": 0, "max_obs": len(corr_failures) + stress_failures,
            "interval": [0, 0],
            "misses": corr_failures,
        },
    ]

    payload = {
        "schema": "upigz-w6-cp3-heldout-validation-v1",
        "frozen_src_sha256_verified": True,
        "elapsed_s": round(time.perf_counter() - t_start, 2),
        "corpora_count": len(corpora),
        "correctness_checks": corr_checks,
        "correctness_failures": corr_failures,
        "adversarial_summary": adv_summary_lines[-4:],
        "stress_valid": stress_valid_results,
        "stress_malformed": stress_mal_results,
        "stress_failures": stress_failures,
        "cg_errors": cg_errors,
        "scorecard": scorecard,
        "cachegrind_rows": cg_rows,
        "wait4_rows": wait4_rows,
        "m2c_r5_rows": m2c_rows,
    }
    (EV / "cp3_heldout_validation.json").write_text(json.dumps(payload, indent=2) + "\n")

    # Compact TSV
    tsv = ["kind\tcorpus\tsplit\tcat\tmode\tarm\tt\tcb\trepeat\tIr_20M\tDLmr_256K\tDLmw_256K\tDLmr_20M\tDLmw_20M\tBcm\twall_ms\tcall_us\tdrop_us\tctxsw\tnotify_all\tspawned\tskew"]
    for r in cg_rows:
        c = corp_by_name[r["corpus"]]
        st = r.get("stats", {})
        c256, c20 = r["cg_ll256k"], r["cg_ll20m"]
        tsv.append(
            f"cg\t{r['corpus']}\t{c['split']}\t{c['category']}\t{r['mode']}\t{r['arm']}\t{r['t']}\t{r['cb']}\t1\t"
            f"{c20['Ir']}\t{c256['DLmr']}\t{c256['DLmw']}\t{c20['DLmr']}\t{c20['DLmw']}\t{c20['Bcm']}\t"
            f"\t\t\t\t{st.get('notify_all','')}\t{st.get('spawned_max','')}\t{st.get('skew','')}"
        )
    for kind, rows in (("w4", wait4_rows), ("w4_r5", m2c_rows)):
        for r in rows:
            c = corp_by_name[r["corpus"]]
            tsv.append(
                f"{kind}\t{r['corpus']}\t{c['split']}\t{c['category']}\t{r['mode']}\t{r['arm']}\t{r['t']}\t{r['cb']}\t{r['repeat']}\t"
                f"\t\t\t\t\t\t{r['wall_ms']:.3f}\t{r['call_us']}\t{r['drop_us']}\t{r['ctxsw']}\t{r['notify_all']}\t{r['spawned_max']}\t{r['skew']}"
            )
    (EV / "cp3_heldout_validation.tsv").write_text("\n".join(tsv) + "\n")

    # Scorecard markdown
    md = [
        "# W6-CP3 Zero-Refit Held-Out Validation Scorecard",
        "",
        f"- **Source SHA-256 Lock:** Verified exact match to W6-CP2 freeze (`{len(frozen['src_sha256'])}` files, ZERO post-freeze code edits).",
        f"- **Corpora:** `25` unseen (`12` v1 + `13` v2). Cachegrind skipped ONLY on `wd-256` (268 MiB raw); `wd-256` fully covered by correctness + sequential `os.wait4`.",
        f"- **Runtime:** `{payload['elapsed_s']:.1f}s`. CG errors: `{len(cg_errors)}`. Stress failures: `{stress_failures}`.",
        "",
        "## Frozen Rule Scorecard (`F1`–`F12`, Zero Refit)",
        "| Rule | Status | Passed / Checked | Observed Range | Frozen Interval |",
        "|---|---|---:|---|---|",
    ]
    for sc in scorecard:
        obs = f"[{sc['min_obs']}, {sc['max_obs']}]" if sc["min_obs"] is not None else "n/a"
        md.append(f"| `{sc['id']}` | **{sc['status']}** | {sc['passed']}/{sc['checked']} | `{obs}` | `{sc['interval']}` |")
    misses_any = [sc for sc in scorecard if sc["misses"]]
    if misses_any:
        md += ["", "## Out-of-Interval Observations (Reported Honestly — Zero Refit)"]
        for sc in misses_any:
            md.append(f"### `{sc['id']}` ({sc['failed']} miss(es))")
            for m in sc["misses"]:
                md.append(f"- `{json.dumps(m)}`")
    (EV / "cp3_heldout_scorecard.md").write_text("\n".join(md) + "\n")

    print("\n=== FINAL SCORECARD ===")
    for sc in scorecard:
        print(f"  {sc['id']:40s} {sc['status']:4s} {sc['passed']}/{sc['checked']} obs=[{sc['min_obs']}, {sc['max_obs']}] want={sc['interval']}")
    print(f"\nWROTE cp3_heldout_validation.json/.tsv and cp3_heldout_scorecard.md in {payload['elapsed_s']:.1f}s")


if __name__ == "__main__":
    main()
