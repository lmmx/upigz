#!/usr/bin/env python3
"""Independent idle-VM cold-subprocess paired interleaved wall-time audit.
Saves ALL raw per-round samples, `none` baseline medians, IQR, min/max, and
sign-reproduction comparison vs UNSEEN_EVAL_RESULTS.json.

ALL WALL-TIME NUMBERS ARE FROM A 4-VCPU XEON 8581C CLOUD VM (INDICATIVE ONLY).
"""
import json
import os
import statistics
import subprocess
import time

REPO = "/home/antigravity/lmmx/upigz"
HERE = os.path.dirname(os.path.abspath(__file__))

W3 = "/home/antigravity/wt/ref-w3/research/integration_candidate/target/release/upigz_integration_candidate"
W5 = "/home/antigravity/wt/ref-w5-cc8d/research/w5_candidate/target/release/upigz_w5_candidate"
W6 = f"{REPO}/research/w6_algo_swarm/w6_candidate/target/release/upigz_w6_candidate"
W6D = "/home/antigravity/wt/ref-w6disc/research/w6_candidate/target/release/upigz_w6_candidate"
PO = "/home/antigravity/wt/ref-payonce/research/fresh_output_pay_once/target/release/upigz_fresh_pay_once"

V2 = "/home/antigravity/upigz-perf-corpora-v2"
V1 = "/home/antigravity/upigz-perf-corpora-val1"

CORPORA = [
    ("val2-fast-l1-10", f"{V2}/val2-fast-l1-10.tar.gz", 262144),
    ("val2-docs-12",    f"{V2}/val2-docs-12.tar.gz",    262144),
    ("val2-jsonl-16",   f"{V2}/val2-jsonl-16.json.gz",  262144),
    ("heldout-docs",    f"{V1}/heldout-docs.tar.gz",    1048576),
    ("w3_binary",       f"{V1}/w3_binary.tar.gz",       262144),
    ("val2-stored-6",   f"{V2}/val2-stored-6.gz",       262144),
    ("val2-pylib-10",   f"{V2}/val2-pylib-10.tar.gz",   262144),  # OVERLAP FLAGGED: 59.37% tar / 53.30% CDC vs cg_source-8
]

STREAM_ARMS = [
    ("w3_m3a",       lambda p, cb: [W3,  "cg", "stream", "m3a_lin_composed", p, str(cb), "4"]),
    ("w5_cand",      lambda p, cb: [W5,  "cg", "stream", "w5_candidate",     p, str(cb), "4"]),
    ("w6_stream_ht", lambda p, cb: [W6D, "cg", "stream", "w6_stream_ht",     p, str(cb), "4"]),
    ("w6_cand",      lambda p, cb: [W6,  "cg", "stream", "w6_candidate",     p, str(cb), "4"]),
    ("w6_pal",       lambda p, cb: [W6,  "cg", "stream", "w6_palette",       p, str(cb), "4"]),
    ("w6_sftok",     lambda p, cb: [W6,  "cg", "stream", "w6_sftok",         p, str(cb), "4"]),
]

FRESH_ARMS = [
    ("w3_m3a",         lambda p, cb: [W3, "cg", "fresh", "m3a_lin_composed", p, str(cb), "4"]),
    ("w5_cand",        lambda p, cb: [W5, "cg", "fresh", "w5_candidate",     p, str(cb), "4"]),
    ("pay_once_fresh", lambda p, cb: [PO, "cg", "pay_once_fresh", "fresh",   p, "4", str(cb)]),
    ("w6_cand",        lambda p, cb: [W6, "cg", "fresh", "w6_candidate",     p, str(cb), "4"]),
    ("w6_pal",         lambda p, cb: [W6, "cg", "fresh", "w6_palette",       p, str(cb), "4"]),
    ("w6_sftok",       lambda p, cb: [W6, "cg", "fresh", "w6_sftok",         p, str(cb), "4"]),
]

NONE_CMDS = {
    "w3_m3a":         lambda p, cb: [W3,  "cg", "none", "m3a_lin_composed", p, str(cb), "4"],
    "w5_cand":        lambda p, cb: [W5,  "cg", "none", "w5_candidate",     p, str(cb), "4"],
    "w6_stream_ht":   lambda p, cb: [W6D, "cg", "none", "w6_stream_ht",     p, str(cb), "4"],
    "pay_once_fresh": lambda p, cb: [PO,  "cg", "none", "fresh",            p, "4", str(cb)],
    "w6_cand":        lambda p, cb: [W6,  "cg", "none", "w6_candidate",     p, str(cb), "4"],
    "w6_pal":         lambda p, cb: [W6,  "cg", "none", "w6_candidate",     p, str(cb), "4"],
    "w6_sftok":       lambda p, cb: [W6,  "cg", "none", "w6_candidate",     p, str(cb), "4"],
}


def load1():
    return float(open("/proc/loadavg").read().split()[0])


def wait_idle(thresh=0.6, max_wait_s=300):
    hist = []
    t0 = time.time()
    while True:
        l = load1()
        hist.append({"t_s": round(time.time() - t0, 1), "load1": l})
        if l < thresh:
            return True, hist
        if time.time() - t0 >= max_wait_s:
            return False, hist
        time.sleep(5)


def time_cmd_ms(cmd):
    t0 = time.perf_counter()
    r = subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    dt = (time.perf_counter() - t0) * 1000.0
    if r.returncode != 0:
        raise RuntimeError(f"cmd failed {cmd}: {r.stderr.decode(errors='replace')[-300:]}")
    return dt


def stats(vals):
    s = sorted(vals)
    n = len(s)
    med = statistics.median(s)
    q1 = s[n // 4]
    q3 = s[(3 * n) // 4]
    return {
        "n": n,
        "min": round(s[0], 3),
        "q1": round(q1, 3),
        "median": round(med, 3),
        "q3": round(q3, 3),
        "max": round(s[-1], 3),
        "iqr": round(q3 - q1, 3),
        "raw": [round(x, 3) for x in vals],
    }


def main():
    rounds = 7
    idle_ok, load_hist = wait_idle(0.6, 300)
    print(f"idle_ok={idle_ok} final_load1={load_hist[-1]['load1']} samples={len(load_hist)}", flush=True)

    un = json.load(open(f"{REPO}/research/w6_algo_swarm/UNSEEN_EVAL_RESULTS.json"))
    orig_map = {(r["corpus"], r["mode"]): r for r in un["native_paired"]}

    results = []
    for cname, cpath, cb in CORPORA:
        for mode, arms in [("stream", STREAM_ARMS), ("fresh", FRESH_ARMS)]:
            # 1 warmup + 5 none runs per binary
            none_raw = {}
            none_med = {}
            for aname, _ in arms:
                ncmd = NONE_CMDS[aname](cpath, cb)
                time_cmd_ms(ncmd)
                vals = [time_cmd_ms(ncmd) for _ in range(5)]
                none_raw[aname] = stats(vals)
                none_med[aname] = statistics.median(vals)

            # 1 warmup per arm
            for aname, fn in arms:
                time_cmd_ms(fn(cpath, cb))

            # 7 alternating rounds (reverse order on odd rounds)
            raw_total = {aname: [] for aname, _ in arms}
            for r in range(rounds):
                order = arms if (r % 2 == 0) else list(reversed(arms))
                for aname, fn in order:
                    raw_total[aname].append(time_cmd_ms(fn(cpath, cb)))

            arm_stats = {}
            for aname, _ in arms:
                net_vals = [max(0.0, x - none_med[aname]) for x in raw_total[aname]]
                arm_stats[aname] = {
                    "total_ms": stats(raw_total[aname]),
                    "none_ms": none_raw[aname],
                    "net_ms": stats(net_vals),
                }

            orig = orig_map[(cname, mode)]
            orig_diff_pct = orig["vs_w5_pct"]
            new_w6 = arm_stats["w6_cand"]["net_ms"]["median"]
            new_w5 = arm_stats["w5_cand"]["net_ms"]["median"]
            new_diff_pct = (new_w6 / new_w5 - 1.0) * 100.0 if new_w5 > 0 else 0.0
            sign_match = (orig_diff_pct == 0 and new_diff_pct == 0) or (orig_diff_pct * new_diff_pct > 0)

            # Check IQR overlap between w6_cand and w5_cand
            q1_6, q3_6 = arm_stats["w6_cand"]["net_ms"]["q1"], arm_stats["w6_cand"]["net_ms"]["q3"]
            q1_5, q3_5 = arm_stats["w5_cand"]["net_ms"]["q1"], arm_stats["w5_cand"]["net_ms"]["q3"]
            iqr_overlap = not (q3_6 < q1_5 or q3_5 < q1_6)

            rec = {
                "corpus": cname,
                "mode": mode,
                "cb": cb,
                "load1_after": load1(),
                "arms": arm_stats,
                "orig_w6_vs_w5_pct": round(orig_diff_pct, 2),
                "audit_w6_vs_w5_pct": round(new_diff_pct, 2),
                "sign_reproduced": sign_match,
                "w6_vs_w5_iqr_overlap": iqr_overlap,
            }
            results.append(rec)
            extra_arm = "w6_stream_ht" if mode == "stream" else "pay_once_fresh"
            em = arm_stats[extra_arm]["net_ms"]["median"]
            print(
                f"{cname:16s} {mode:6s} | W5={new_w5:6.2f} {extra_arm}={em:6.2f} W6={new_w6:6.2f} sf={arm_stats['w6_sftok']['net_ms']['median']:6.2f} pal={arm_stats['w6_pal']['net_ms']['median']:6.2f} | "
                f"vsW5={new_diff_pct:+5.1f}% (orig {orig_diff_pct:+5.1f}%) sign={sign_match} iqr_ov={iqr_overlap}",
                flush=True,
            )

    out = {
        "note": "4-vCPU Xeon 8581C cloud VM, cold subprocess, indicative only. Original eval_unseen.py saved medians only (no raw per-round samples).",
        "idle_ok": idle_ok,
        "load_wait_history": load_hist,
        "rounds": rounds,
        "orig_has_raw_samples": ("raw" in un["native_paired"][0]),
        "results": results,
    }
    with open(f"{HERE}/timing_audit.json", "w") as f:
        json.dump(out, f, indent=2)
    print(f"wrote {HERE}/timing_audit.json")


if __name__ == "__main__":
    main()
