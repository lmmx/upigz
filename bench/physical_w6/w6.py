"""W6's retained mechanisms on the physical benchmark, by W5's runner (bench/physical_w5/w5.py).

  python3 -I bench/physical_w6/w6.py run OUT --plan PLAN --bin DIR --corpora DIR --seconds S [--dry]
  python3 -I bench/physical_w6/w6.py score RUN_DIR

Each cell has a candidate and a control (DECODER:THREADS:CHUNK_KIB) and names the decision it helps
make. The runner, the statistics and the report are W5's and bench/physical's. What differs is here:
the decisions, what the exactness check must show of the candidate's path, and the rule.

- `stream`: streaming. Faster than every control on many threads, by the performance policy.
- `single`: streaming files with stored blocks, against one thread. It bounds what `stream` may claim.
- `stored`: fresh output on files with stored blocks. Faster than W3's decoder in every cell.
- `guard`: fresh output on every other file. Not slower than W3's. `stored` counts only with it.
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
decoder, name, policy = w5.decoder, w5.name, w5.versus

MODE = {"stream": "stream", "single": "stream", "stored": "oneshot", "guard": "oneshot"}
CANDIDATE, M3A = "w6_retained", "w3_m3a_lin_composed"
CRATES = ("upigz_integration_candidate", "upigz_w5_candidate", "upigz_w6_retained")
PLAN = os.path.join(HERE, "plan.json")
CHUNK = {"binary": 256, "source": 64}  # KiB, as W3 was qualified; 1024 for the others
# `guard`: on Wikidata the interval must also end below this, or nothing has been shown
MARGIN = 1.05
SECONDARY = 1.05  # and any other file may be this much slower at most


def dry(plan):
    """One short cell of each decision: it checks the machinery on any machine."""
    first = {}
    for p in plan["panels"]:
        if p["corpus"] in ("binary", "source", "stored-6", "mixed-6"):
            first.setdefault(p["route"], {**p, "batches": 2})
    return {**plan, "rounds_per_batch": 2 * panels.CYCLE, "panels": list(first.values())}


def check(plan):
    out = []
    for p in plan["panels"]:
        (arm, threads, _), (ctrl, _, _) = decoder(p["cand"]), decoder(p["ctrl"])
        if MODE.get(p["route"]) != p["mode"] or arm != CANDIDATE or ctrl == CANDIDATE or threads != p["threads"]:
            out.append(f"{name(p)}: not a decision of W6's against another decoder")
        if threads < 3:
            out.append(f"{name(p)}: W6 changes nothing below three threads")
        if p["mode"] == "oneshot" and p["how"] != "calloc_4k":
            out.append(f"{name(p)}: the decoders allocate their own output, so no other page backing can be asked for")
    return out


def misrouted(p, arm, r):
    """Why an exactness record doesn't show the registered decoder at work (None: it does)."""
    if arm.startswith("ctrl"):
        want = decoder(p["ctrl"])[0]
        return None if r.get("path") == want else f"{arm} on {name(p)} took {r.get('path')}, not {want}"
    if r.get("path") != "HighThread" or r.get("chunks_kept", 0) < 2:
        return f"{arm} on {name(p)} took {r.get('path')} in {r.get('chunks_kept')} chunks, not W6's path in two or more"
    if p["mode"] == "stream" and r.get("direct_c0") != 1:
        return f"{arm} on {name(p)} did not write its first chunk directly"
    return None


def branches(exe):
    """bench/physical's count, over the functions of all three crates."""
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
    """One decision, in one metric, against one control."""
    route = cells[0]["route"]
    if route == "stream":
        return policy(cells, against)
    gains = [score.label(c) for c in cells if score.faster(c["ab"])]
    lost = [score.label(c) for c in cells if score.slower(c["ab"])]
    listed = []
    if route in ("single", "stored"):
        verdict = "LOSS" if lost else "PASS" if len(gains) == len(cells) else "STOP"
    else:
        first = [c for c in cells if c["primary"]]
        lost = [score.label(c) for c in first if score.slower(c["ab"])]
        for c in cells:
            ratio = max(c["ab"]["pooled"][0], c["ab"]["D"][0])
            if not c["primary"] and ratio > 1:
                (lost if ratio > SECONDARY else listed).append(f"{score.label(c)} {ratio - 1:+.1%}")
        shown = all(c["ab"]["pooled"][2] <= MARGIN for c in first)  # (`source` in 16 KiB has no Wikidata beside it)
        verdict = "LOSS" if lost else "PASS" if shown else "STOP"
    return {"verdict": verdict, "gains": gains, "losses": lost, "accepted_losses": listed}


def control(c):
    """A control as the rule counts them: its decoder, and its chunk where that isn't the usual one."""
    arm, _, chunk = decoder(c["ctrl"])
    return arm, "" if chunk == CHUNK.get(c["corpus"], 1024) else f" in {chunk} KiB chunks"


def against(p):
    return "".join(control(p))


def decide(cells):
    """One decision. Every control and every metric counts. `stored` is a REPAIR when it beats W3's
    decoder everywhere and some other control not: the fault is mended, but it isn't the fastest."""
    parts, failed = defaultdict(list), defaultdict(list)
    for c in cells:
        parts[*control(c), c["metric"]].append(c)
        if not c["aa_pass"]:
            failed[c["why"]["kind"]].append(f"{score.label(c)} vs {c['against']} {c['metric']}")
    got = {k: versus(v, k[0]) for k, v in parts.items()}
    kinds = {v["verdict"] for v in got.values()}
    verdict = "LOSS" if "LOSS" in kinds else "STOP" if "STOP" in kinds else "PASS"
    if cells[0]["route"] == "stored" and verdict != "PASS":
        w3 = {v["verdict"] for (a, _, _), v in got.items() if a == M3A}
        verdict = "REPAIR" if w3 == {"PASS"} else "LOSS" if "LOSS" in w3 else "STOP"
    return {
        "verdict": "INVALID" if failed else verdict, "verdict_if_valid": verdict,
        "memory": max(c["rss_ratio"] for c in cells), "aa_failures": failed, "against": {f"{a}{k}, {m}": v for (a, k, m), v in got.items()},
    }  # fmt: skip


def hold(decisions):
    """The finder runs on every fresh decode, so `stored` is held unless `guard` passed."""
    stored, guard = (decisions.get(f"{k} oneshot") for k in ("stored", "guard"))
    if stored and stored["verdict"] in ("PASS", "REPAIR") and (not guard or guard["verdict"] != "PASS"):
        stored["verdict"] = "HELD"


def said(d):
    weigh = d["verdict"] in ("PASS", "REPAIR", "HELD") and d["memory"] > score.RSS_MOST
    return d["verdict"] + (f" (peak memory {d['memory'] - 1:+.0%}, to be weighed)" if weigh else "")


w5_markdown = w5.markdown


def markdown(r):
    return w5_markdown(r).replace("W5", "W6")


# W5's runner and scorer look these up in its own module, and bench/physical's in theirs
for f in (check, misrouted, against, versus, decide, hold, said, markdown):
    setattr(w5, f.__name__, f)
w5.PLAN, w5.__doc__ = PLAN, __doc__
panels.dry, run.branches = dry, branches
load, judge_all, judge = w5.load, w5.judge_all, w5.judge

if __name__ == "__main__":
    w5.main()
