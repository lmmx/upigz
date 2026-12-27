"""The 22-cell pay-once fresh-output physical benchmark, on bench/physical's method and W5's runner.

  python3 -I bench/physical_pay_once/pay_once.py run RUN_DIR --plan PLAN --bin BIN --corpora DIR [--dry]
  python3 -I bench/physical_pay_once/pay_once.py score RUN_DIR

Three independent decisions, all `oneshot` into fresh `calloc_4k` output (`stream` excluded):
- `fresh_ht` (14 cells): dynamic single-member corpora (`t >= 4`) vs W3 `w3_m3a_lin_composed`
  (including explicit quarter-chunk `256 KiB` tail controls on `wd-64` at `t = 10, 20`).
- `fresh_2t` (3 cells): `wd-64` vs both repaired W5 `w5_split_direct_2t` and W3 `w3_m3a_lin_composed`,
  plus `wd-256` vs `w5_split_direct_2t`.
- `fresh_mm` (5 cells): multi-member fresh (`mm-lead2b-wd64`, `mm-10x-wd` vs W3; `mm-bgzf-64k` vs
  repaired `w5_direct_1t`).
"""

import os
import re
import subprocess
import sys
from collections import defaultdict

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(os.path.dirname(HERE), "physical_w5"))
sys.dont_write_bytecode = True
import w5  # noqa: E402  (hooks bench/physical onto the path and imports its modules)

panels, run, score = w5.panels, w5.run, w5.score
decoder, name, policy = w5.decoder, w5.name, w5.versus

PLAN = os.path.join(HERE, "plan.json")
CANDIDATE = "pay_once_fresh"
M3A = "w3_m3a_lin_composed"
SPLIT2 = "w5_split_direct_2t"
DIRECT1 = "w5_direct_1t"
CONTROLS = (M3A, SPLIT2, DIRECT1)
ROUTES = ("fresh_ht", "fresh_2t", "fresh_mm")
CRATES = ("upigz_fresh_pay_once", "upigz_w5_candidate", "upigz_integration_candidate")
CHUNK = {"binary": 256, "source": 64}  # KiB default; 1024 for all other corpora
MM_EXPECT = {
    "mm-lead2b-wd64": ("shape1_peel_pay_once", 2, None),
    "mm-10x-wd": ("shape2_parallel_calloc", 10, 10),
    "mm-bgzf-64k": ("shape2_parallel_calloc", 128, 128),
}


def control(c):
    """A control as the rule counts them: decoder name, plus chunk suffix when non-default."""
    arm, _, chunk = decoder(c["ctrl"])
    return arm, "" if chunk == CHUNK.get(c["corpus"], 1024) else f" in {chunk} KiB chunks"


def against(p):
    return "".join(control(p))


def dry(plan):
    """One short cell from each of the three decisions (2 batches x 12 rounds each)."""
    pick = (
        ("fresh_ht", "source", 4, M3A),
        ("fresh_2t", "wd-64", 2, SPLIT2),
        ("fresh_mm", "mm-bgzf-64k", 4, DIRECT1),
    )
    cells = []
    for route, corpus, threads, ctrl in pick:
        for p in plan["panels"]:
            if (
                p["route"] == route
                and p["corpus"] == corpus
                and p["threads"] == threads
                and decoder(p["ctrl"])[0] == ctrl
            ):
                cells.append({**p, "batches": 2})
                break
    return {**plan, "rounds_per_batch": 2 * panels.CYCLE, "panels": cells}


def check(plan):
    out = []
    seen_names = set()
    for p in plan["panels"]:
        pid = name(p)
        if pid in seen_names:
            out.append(f"{pid}: duplicate route-aware cell id")
        seen_names.add(pid)
        if p.get("route") not in ROUTES:
            out.append(f"{pid}: unknown route {p.get('route')}")
            continue
        if p["mode"] != "oneshot":
            out.append(f"{pid}: pay_once_fresh is fresh-output (oneshot) only")
        if p["how"] != "calloc_4k":
            out.append(f"{pid}: only calloc_4k backing is permitted")
        (arm, threads, _), (ctrl, _, _) = decoder(p["cand"]), decoder(p["ctrl"])
        if arm != CANDIDATE or threads != p["threads"]:
            out.append(f"{pid}: cand must be {CANDIDATE} at cell thread count")
        if ctrl not in CONTROLS or ctrl == CANDIDATE:
            out.append(f"{pid}: unsupported control {ctrl}")
        if p["route"] == "fresh_ht" and threads < 4:
            out.append(f"{pid}: fresh_ht requires threads >= 4")
        if p["route"] == "fresh_2t" and threads != 2:
            out.append(f"{pid}: fresh_2t requires threads == 2")
        if p["route"] == "fresh_mm" and threads < 4:
            out.append(f"{pid}: fresh_mm requires threads >= 4")
    return out


def misrouted(p, arm, r):
    """Pre-flight routing and spill gate (None if valid; string reason otherwise)."""
    if arm.startswith("ctrl"):
        want = decoder(p["ctrl"])[0]
        return None if r.get("path") == want else f"{arm} on {name(p)} took {r.get('path')}, not {want}"
    if r.get("spills") != 0:
        return f"{arm} on {name(p)} reported spills={r.get('spills')} (expected 0)"
    if p["route"] == "fresh_mm":
        want_path, want_members, want_chunks = MM_EXPECT.get(p["corpus"], (None, None, None))
        if want_path is None:
            return f"{arm} on {name(p)} has unknown multi-member corpus {p['corpus']}"
        if r.get("path") != want_path:
            return f"{arm} on {name(p)} took {r.get('path')}, not {want_path}"
        if r.get("members") != want_members:
            return f"{arm} on {name(p)} saw members={r.get('members')}, not {want_members}"
        kept = r.get("chunks_kept", 0)
        if want_chunks is not None:
            if kept != want_chunks:
                return f"{arm} on {name(p)} kept {kept} chunks, not {want_chunks}"
        elif kept < 2:
            return f"{arm} on {name(p)} kept {kept} chunks (< 2)"
        return None
    if r.get("path") != "single_scope_pay_once":
        return f"{arm} on {name(p)} took {r.get('path')}, not single_scope_pay_once"
    if r.get("chunks_kept", 0) < 2:
        return f"{arm} on {name(p)} kept {r.get('chunks_kept')} chunks (< 2)"
    return None


def branches(exe):
    """bench/physical's 32-byte branch-boundary count across all three measured crates."""
    text = subprocess.run(["objdump", "-d", "-C", exe], check=True, capture_output=True, text=True).stdout
    ours, n, bad = False, 0, 0
    for line in text.split("\n"):
        if line.endswith(">:"):
            ours = any(c in line for c in CRATES)
        elif ours and (m := re.match(r"\s*([0-9a-f]+):\t((?:[0-9a-f]{2} )+)\s*\t(j\w+)\s", line)):
            at, size = int(m[1], 16), len(m[2].split())
            n += 1
            bad += at // 32 != (at + size) // 32
    return n, bad


# ---- the rule --------------------------------------------------------------------------------


def versus(cells, against_arm):
    """Evaluate one decision, one control, one metric (`api` or `drop_inc`)."""
    route = cells[0]["route"]
    if route == "fresh_ht":
        return policy(cells, against_arm)
    gains = [score.label(c) for c in cells if score.faster(c["ab"])]
    lost = [score.label(c) for c in cells if score.slower(c["ab"])]
    verdict = "LOSS" if lost else "PASS" if len(gains) == len(cells) else "STOP"
    return {"verdict": verdict, "gains": gains, "losses": lost, "accepted_losses": []}


def _combine(verdicts):
    s = set(verdicts)
    return "LOSS" if "LOSS" in s else "STOP" if "STOP" in s else "PASS"


def decide(cells):
    """One decision: evaluate `api` and `drop_inc` separately across every control."""
    parts, failed = defaultdict(list), defaultdict(list)
    for c in cells:
        parts[*control(c), c["metric"]].append(c)
        if not c["aa_pass"]:
            failed[c["why"]["kind"]].append(f"{score.label(c)} vs {c['against']} {c['metric']}")
    got = {k: versus(v, k[0]) for k, v in parts.items()}
    by_metric = {}
    for m in ("api", "drop_inc"):
        mv = [v["verdict"] for (_, _, mk), v in got.items() if mk == m]
        if mv:
            by_metric[m] = _combine(mv)
    verdict = _combine(v["verdict"] for v in got.values())
    return {
        "verdict": "INVALID" if failed else verdict,
        "verdict_if_valid": verdict,
        "by_metric": by_metric,
        "memory": max(c["rss_ratio"] for c in cells),
        "aa_failures": failed,
        "against": {f"{a}{k}, {m}": v for (a, k, m), v in got.items()},
    }


def hold(_decisions):
    """No cross-decision hold: fresh_ht, fresh_2t, and fresh_mm stand independently."""
    return None


def said(d):
    bm = ", ".join(f"{m} {v}" for m, v in d.get("by_metric", {}).items())
    weigh = d["verdict"] in ("PASS", "STOP", "LOSS") and d["memory"] > score.RSS_MOST
    mem = f" (peak memory {d['memory'] - 1:+.0%}, to be weighed)" if weigh else ""
    return f"{d['verdict']} [{bm}]{mem}" if bm and d["verdict"] != "INVALID" else f"{d['verdict']}{mem}"


w5_markdown = w5.markdown


def markdown(r):
    return w5_markdown(r).replace("W5", "pay_once_fresh")


# Hook W5's runner and scorer (and bench/physical's underneath)
for f in (check, misrouted, against, versus, decide, hold, said, markdown):
    setattr(w5, f.__name__, f)
w5.PLAN, w5.__doc__ = PLAN, __doc__
panels.dry, run.branches = dry, branches
load, judge_all, judge = w5.load, w5.judge_all, w5.judge

if __name__ == "__main__":
    w5.main()
