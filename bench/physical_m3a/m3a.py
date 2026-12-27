"""The repaired M3a on the physical benchmark, by W5's runner (bench/physical_w5/w5.py).

  python3 -I bench/physical_m3a/m3a.py run OUT --plan PLAN --bin DIR --corpora DIR --seconds S [--dry]
  python3 -I bench/physical_m3a/m3a.py score RUN_DIR

The runner, the statistics and the report are W5's and bench/physical's. What differs is here: the
decisions, what the exactness check must show of the candidate's path, and the rule.

- `chunk4`, `chunk10`, `chunk20`: streaming in 256 KiB chunks against the qualified M3a in 1 MiB, at that
  many threads. Judged by the performance policy. If only files other than Wikidata lose, it reads
  WIKIDATA ONLY.
- `guard`: the same chunks as M3a, so only the repairs differ. Slower by a small margin at most. Fresh
  and streaming are two decisions.
"""

import os
import re
import subprocess
import sys
from collections import defaultdict

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(os.path.dirname(HERE), "physical_w5"))
sys.dont_write_bytecode = True
import w5  # noqa: E402  (it puts bench/physical on the path, and its own names into it)

panels, run, score = w5.panels, w5.run, w5.score
decoder, name = w5.decoder, w5.name

CANDIDATE, M3A = "m3a_repaired", "w3_m3a_lin_composed"
CRATES = ("upigz_integration_candidate", "upigz_m3a_repaired")
PLAN = os.path.join(HERE, "plan.json")
CHUNK = {"binary": 256, "source": 64}  # `guard`'s, in KiB, as M3a was qualified; 1024 for the others
OLD_CHUNK, NEW_CHUNK = 1024, 256
CHUNK_ROUTES = {f"chunk{t}": t for t in (4, 10, 20)}
VETO = ("wd-16",)  # Wikidata that can lose `chunk`, and not win it
# `guard`: on Wikidata the interval must end at or below this. Wholly above it is a loss
MARGIN = 1.03
SECONDARY = 1.05  # and any other file may be this much slower at most


def dry(plan):
    """One short cell of each decision: it checks the machinery on any machine."""
    first = {}
    for p in plan["panels"]:
        if p["corpus"] in ("wd-16", "binary"):
            first.setdefault((p["route"], p["mode"]), {**p, "batches": 2})
    return {**plan, "rounds_per_batch": 2 * panels.CYCLE, "panels": list(first.values())}


def check(plan):
    out = []
    for p in plan["panels"]:
        (arm, threads, chunk), (ctrl, ctrl_threads, ctrl_chunk) = decoder(p["cand"]), decoder(p["ctrl"])
        at = CHUNK_ROUTES.get(p["route"])
        same = CHUNK.get(p["corpus"], 1024)
        want = (NEW_CHUNK, OLD_CHUNK) if at else (same, same) if p["route"] == "guard" else None
        if (arm, ctrl) != (CANDIDATE, M3A) or not threads == ctrl_threads == p["threads"] or (chunk, ctrl_chunk) != want:
            out.append(f"{name(p)}: not a decision of this registration's")
        if at and (p["mode"], p["threads"]) != ("stream", at):
            out.append(f"{name(p)}: only streaming is offered other chunks, and each thread count apart")
        if p["mode"] == "oneshot" and p["how"] != "calloc_4k":
            out.append(f"{name(p)}: the decoders allocate their own output, so no other page backing can be asked for")
    return out


def misrouted(p, arm, r):
    """Why an exactness record doesn't show the registered decoder at work (None: it does)."""
    want = M3A if arm.startswith("ctrl") else CANDIDATE
    if r.get("path") != want:
        return f"{arm} on {name(p)} took {r.get('path')}, not {want}"
    if want == CANDIDATE and (r.get("chunks_kept", 0) < 2 or r.get("stretches") != 1):
        return f"{arm} on {name(p)} kept {r.get('chunks_kept')} chunks in {r.get('stretches')} stretches, not two or more in one"
    return None


def branches(exe):
    """bench/physical's count, over the functions of both crates."""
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


def versus(cells, against):
    """One decision in one metric."""
    first = [c for c in cells if c["primary"]]
    if cells[0]["route"] in CHUNK_ROUTES:
        v = score.verdict(cells)
        v["gains"] = [score.label(c) for c in first if score.faster(c["ab"])]
        wins = [score.label(c) for c in first if score.faster(c["ab"]) and c["corpus"] not in VETO]
        hurt = [score.label(c) for c in first if score.slower(c["ab"])]
        v["verdict"] = "LOSS" if hurt else "STOP" if not wins else "WIKIDATA ONLY" if v["losses"] else "PASS"
        return v
    over = [score.label(c) for c in first if c["ab"]["pooled"][1] > MARGIN]
    listed = []
    for c in cells:
        ratio = max(c["ab"]["pooled"][0], c["ab"]["D"][0])
        if not c["primary"] and ratio > 1:
            (over if ratio > SECONDARY else listed).append(f"{score.label(c)} {ratio - 1:+.1%}")
    shown = all(c["ab"]["pooled"][2] <= MARGIN for c in first)
    gains = [score.label(c) for c in cells if score.faster(c["ab"])]
    return {"verdict": "LOSS" if over else "PASS" if shown else "STOP", "gains": gains, "losses": over, "accepted_losses": listed}


def decide(cells):
    """One decision: every metric counts."""
    parts, failed = defaultdict(list), defaultdict(list)
    for c in cells:
        parts[c["metric"]].append(c)
        if not c["aa_pass"]:
            failed[c["why"]["kind"]].append(f"{score.label(c)} {c['metric']}")
    got = {f"{M3A}, {m}": versus(v, M3A) for m, v in parts.items()}
    kinds = {v["verdict"] for v in got.values()}
    verdict = next(k for k in ("LOSS", "STOP", "WIKIDATA ONLY", "PASS") if k in kinds)
    memory = max(c["rss_ratio"] for c in cells)
    return {"verdict": "INVALID" if failed else verdict, "verdict_if_valid": verdict, "memory": memory, "aa_failures": failed, "against": got}


def hold(decisions):
    """No decision here waits for another."""


def against(p):
    return M3A


def said(d):
    weigh = d["verdict"] in ("PASS", "WIKIDATA ONLY") and d["memory"] > score.RSS_MOST
    return d["verdict"] + (f" (peak memory {d['memory'] - 1:+.0%}, to be weighed)" if weigh else "")


w5_markdown = w5.markdown


def markdown(r):
    return w5_markdown(r).replace("W5", "repaired")


# W5's runner and scorer look these up in its own module, and bench/physical's in theirs
for f in (check, misrouted, against, versus, decide, hold, said, markdown):
    setattr(w5, f.__name__, f)
w5.PLAN, w5.__doc__ = PLAN, __doc__
panels.dry, run.branches = dry, branches
load, judge_all, judge = w5.load, w5.judge_all, w5.judge

if __name__ == "__main__":
    w5.main()
