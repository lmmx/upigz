"""W5's comparisons on the physical benchmark of bench/physical, whose files are used unchanged.

  python3 -I bench/physical_w5/w5.py run OUT --plan PLAN --bin DIR --corpora DIR --seconds S [--dry]
  python3 -I bench/physical_w5/w5.py score RUN_DIR

bench/physical compares one candidate with one control over a grid. Here each cell also says which
decoder each of the two is (its `cand` and `ctrl`: DECODER:THREADS:CHUNK_KIB) and which of W5's
routes it helps decide, so that a route meets the strongest control for its own cells. What differs
from bench/physical is in this file alone: the cells' names, the timed process's arguments, the
check of what W5's dispatcher chose, and the rule, which judges each route on its own cells.
"""

import json
import os
import re
import subprocess
import sys
from collections import defaultdict

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(os.path.dirname(HERE), "physical"))
sys.dont_write_bytecode = True
import panels  # noqa: E402
import run  # noqa: E402
import score  # noqa: E402

# route: the path W5's dispatcher must take in its cells
ROUTES = {"direct": "Direct1t", "split": "SplitDirect2t", "high": "HighThread", "bypass": "Direct1t"}
CANDIDATE = "w5_candidate"  # W5's own dispatcher: what is measured is what would ship
PLAN = os.path.join(HERE, "plan.json")
M3A = "w3_m3a_lin_composed"
# The chunks, in KiB, that M3a was qualified with; and for heldout-docs, which it never was, the default.
# In other chunks it is a control of its own
CHUNK = {"wd-256": 1024, "wd-64": 1024, "binary": 256, "source": 64, "heldout-docs": 1024}
# A slow process is put down to the clock only if the candidate has at most twice the control's
# share of them (the condition of #30's third review, made part of the rule)
CLOCK_ALIKE = 2.0


def decoder(s):
    arm, threads, chunk = s.split(":")
    return arm, int(threads), int(chunk)


def against(p):
    """The control a cell counts towards: a route must pass against each on its own."""
    arm, _, chunk = decoder(p["ctrl"])
    return arm if arm != M3A or chunk == CHUNK[p["corpus"]] else f"{arm} in {chunk} KiB chunks"


plain = panels.name


def name(p):
    """A cell's name: bench/physical's, between its route and its control (one cell may meet two)."""
    return f"{p['route']}-{plain(p)}-vs-{p['ctrl'].replace(':', '_')}" if "route" in p else plain(p)


def dry(plan):
    """One short cell of each route and mode: it checks the machinery on any machine."""
    seen, cells = set(), []
    for p in plan["panels"]:
        key = p["route"], p["mode"]
        if key not in seen and p["corpus"] in ("binary", "source"):
            seen.add(key)
            cells.append({**p, "batches": 2})
    return {**plan, "rounds_per_batch": 2 * panels.CYCLE, "panels": cells}


def check(plan):
    out = []
    for p in plan["panels"]:
        (arm, threads, _), (ctrl, _, _) = decoder(p["cand"]), decoder(p["ctrl"])
        if p["route"] not in ROUTES or arm != CANDIDATE or ctrl == CANDIDATE or threads != p["threads"]:
            out.append(f"{name(p)}: not a route of W5's against another decoder")
        if p["mode"] == "oneshot" and p["how"] != "calloc_4k":
            out.append(f"{name(p)}: W5 allocates its own output, so no other page backing can be asked for")
        if p["route"] == "high" and p["mode"] != "stream":
            out.append(f"{name(p)}: W5 keeps W3's decoder for fresh output at three threads or more")
    return out


def load(path):
    plan = panels.load(path)
    if problems := check(plan):
        raise ValueError(f"{path}: " + "; ".join(problems))
    return plan


def misrouted(p, arm, r):
    """Why an exactness record doesn't show the registered decoder at work (None: it does)."""
    want = decoder(p["ctrl"])[0] if arm.startswith("ctrl") else ROUTES[p["route"]]
    if r.get("path") != want:
        return f"{arm} on {name(p)} took {r.get('path')}, not {want}"
    if want == "SplitDirect2t" and not r.get("split_hits"):
        return f"{arm} on {name(p)} never split its input"
    if want == "HighThread" and r.get("chunks_kept", 0) < 2:
        return f"{arm} on {name(p)} decoded its input in one chunk"
    return None


class Runner(run.Runner):
    def child(self, p, arm, env=None, how=None):
        """Every arm gets both decoders, so that its arguments' length says nothing of which it is."""
        r = super().child(p, arm, env, f"{how or p['how']},{p['cand']},{p['ctrl']}")
        if env and r["termination"] == "success" and (why := misrouted(p, arm, r)):
            raise RuntimeError(f"MISROUTED: {why}")
        return r


def branches(exe):
    """bench/physical's count, over W3's functions and W5's."""
    text = subprocess.run(["objdump", "-d", "-C", exe], check=True, capture_output=True, text=True).stdout
    ours, n, bad = False, 0, 0
    for line in text.split("\n"):
        if line.endswith(">:"):
            ours = "upigz_integration_candidate" in line or "upigz_w5_candidate" in line
        elif ours and (m := re.match(r"\s*([0-9a-f]+):\t((?:[0-9a-f]{2} )+)\s*\t(j\w+)\s", line)):
            at, size = int(m[1], 16), len(m[2].split())
            n += 1
            bad += at // 32 != (at + size) // 32
    return n, bad


# bench/physical looks these up in its own modules
panels.name, panels.dry = name, dry
run.Runner, run.branches = Runner, branches


# ---- the rule --------------------------------------------------------------------------------


def versus(cells, against):
    """One route in one mode and metric against one control: PASS, LOSS or STOP."""
    route = cells[0]["route"]
    if route == "bypass" or against == "w3_m1_lin_composed":
        # few cells, and none of the policy's classes to weigh them by: each stands for itself
        lost = [score.label(c) for c in cells if score.slower(c["ab"])]
        gains = [score.label(c) for c in cells if score.faster(c["ab"])]
        enough = len(gains) == len(cells) if route == "bypass" else True
        return {"verdict": "LOSS" if lost else "PASS" if enough else "STOP", "gains": gains, "losses": lost, "accepted_losses": []}
    v = score.verdict(cells)
    # (bench/physical counts a gain at four threads or more only: here each route has its own threads)
    v["gains"] = [score.label(c) for c in cells if c["primary"] and score.faster(c["ab"])]
    v["verdict"] = "STOP" if not v["gains"] else "LOSS" if v["losses"] else "PASS"
    return v


def decide(cells):
    """One decision, a route in one mode: PASS only against every control and in every metric."""
    parts = defaultdict(list)
    for c in cells:
        parts[c["against"], c["metric"]].append(c)
    got = {f"{a}, {m}": versus(v, a) for (a, m), v in parts.items()}
    kinds = {v["verdict"] for v in got.values()}
    failed = defaultdict(list)
    for c in cells:
        if not c["aa_pass"]:
            failed[c["why"]["kind"]].append(f"{score.label(c)} vs {c['against']} {c['metric']}")
    verdict = "LOSS" if "LOSS" in kinds else "STOP" if "STOP" in kinds else "PASS"
    # peak memory never fails a route here, but a PASS that costs over 10% more says so
    memory = max(c["rss_ratio"] for c in cells)
    return {"verdict": "INVALID" if failed else verdict, "verdict_if_valid": verdict, "memory": memory, "aa_failures": failed, "against": got}


def hold(decisions):
    """`split` met W5's own one-thread decoder and `bypass` runs it. Unless that one passed in the
    same mode, W3's may be the faster, which neither has met: their PASS is held."""
    for k, d in decisions.items():
        route, mode = k.split()
        first = decisions.get(f"direct {mode}")
        if route in ("split", "bypass") and d["verdict"] == "PASS" and first and first["verdict"] != "PASS":
            d["verdict"] = "HELD"


def said(d):
    weigh = d["verdict"] in ("PASS", "HELD") and d["memory"] > score.RSS_MOST
    return d["verdict"] + (f" (peak memory {d['memory'] - 1:+.0%}, to be weighed)" if weigh else "")


def judge_all(plan, samples, batches):
    try:
        grid = score.grid(plan, samples, batches)
    except (ValueError, KeyError, TypeError, IndexError) as e:
        return {"outcome": f"INVALID (MACHINERY): {e if isinstance(e, ValueError) else repr(e)}", "decisions": {}, "cells": []}
    todo = [(p, m) for p in plan["panels"] for m in (("api", "drop_inc") if p["mode"] == "oneshot" else ("api",))]
    cells = []
    for p, m in todo:
        c = score.cell(plan, p, grid[name(p)], m, len(panels.LAYOUTS) * len(todo))
        c.update(route=p["route"], against=against(p), cand=p["cand"], ctrl=p["ctrl"])
        low = c["low_clock"]
        if not c["aa_pass"] and c["why"]["kind"] == "CLOCK" and low["cand"] > CLOCK_ALIKE * low["ctrl"]:
            c["why"]["kind"] = "DECODER"
        cells.append(c)
    by = defaultdict(list)
    for c in cells:
        by[f"{c['route']} {c['mode']}"].append(c)
    decisions = {k: decide(v) for k, v in by.items()}
    hold(decisions)
    problems, load_ = score.outside(samples)
    biased = [k for k, d in decisions.items() if "BIAS" in d["aa_failures"]]
    named = "; ".join(f"{k} {said(d)}" for k, d in decisions.items())
    if problems:
        text = "INVALID (ENVIRONMENT): " + "; ".join(problems)
    elif biased:
        text = f"INVALID (BIAS): a program differs from itself, in {', '.join(biased)}"
    elif all(d["aa_failures"] for d in decisions.values()):
        text = "INVALID (A/A): no decision's cells all pass"
    else:
        n = sum(not d["aa_failures"] for d in decisions.values())
        text = f"VALID: {n} of {len(decisions)} decided: " + named
    if not text.startswith("VALID"):
        for d in decisions.values():
            d["verdict"] = "INVALID"
    variable = [f"{name_of(c)}" for c in cells if c["variable"] and c["metric"] == "api"]
    return {
        "outcome": text, "decisions": decisions, "outside": load_, "variable": variable, "clock_mhz": score.clock(samples),
        "memory_over_1.10": sorted({f"{name_of(c)} {c['rss_ratio']:.2f}" for c in cells if c["rss_ratio"] > score.RSS_MOST}),
        "low_clock": sorted({f"{name_of(c)} {c['low_clock']['cand']:.1%} / {c['low_clock']['ctrl']:.1%}" for c in cells if max(c["low_clock"].values()) > 0}),
        "package_c_max": max((b["package_c"] for b in batches if b.get("package_c")), default=None),
        "core_throttles": batches[-1].get("core_throttles", 0) - batches[0].get("core_throttles", 0), "cells": cells,
    }  # fmt: skip


def name_of(c):
    return f"{c['route']} {c['mode']} {score.label(c)} vs {c['ctrl']}"


def markdown(r):
    def ci(c):
        return f"{c[0]:.3f} [{c[1]:.3f}, {c[2]:.3f}]"

    out = [f"**{r['outcome']}**", ""]
    if not r["cells"]:
        return "\n".join(out)
    if not r["outcome"].startswith("VALID"):
        out += ["The ratios below are descriptions. They decide nothing.", ""]
    for k, d in r["decisions"].items():
        out += [f"## {k}: {said(d)}", ""]
        if d["aa_failures"]:
            out += [f"The A/A gate failed, so nothing is decided (it would have read {d['verdict_if_valid']}):"]
            out += [f"- {kind}: {', '.join(v)}" for kind, v in sorted(d["aa_failures"].items())]
        for a, v in d["against"].items():
            out += [f"- against {a}: {v['verdict']}; gains {v['gains']}; losses {v['losses']}; accepted losses {v['accepted_losses']}"]
        out += ["", "| corpus, threads | control | metric | GB/s W5 | GB/s control | W5 / control, pooled | ordinary | aligned | A/A ordinary | A/A aligned | A/A | peak memory, ratio |"]
        out += ["|---|---|---|---:|---:|---|---|---|---|---|---|---:|"]
        for c in (c for c in r["cells"] if f"{c['route']} {c['mode']}" == k):
            ok = "pass" if c["aa_pass"] else f"FAIL: {c['why']['kind']}, {c['why']['rounds_needed']} rounds needed of {c['why']['rounds']}"
            out += [f"| {score.label(c)} | {c['ctrl']} | {c['metric']} | {c['gb_s']['cand']:.2f} | {c['gb_s']['ctrl']:.2f} | {ci(c['ab']['pooled'])} | {ci(c['ab']['D'])} | {ci(c['ab']['J'])} | {ci(c['aa']['D'])} | {ci(c['aa']['J'])} | {ok} | {c['rss_ratio']:.2f} |"]  # fmt: skip
        out += ["", "| corpus, threads | control | metric | W5 ms p5 / p50 / p95 / p99 / max | control | tail, W5 / control | spread of a sample, cand / same / ctrl | aligned / ordinary, W5 | control | A/A by batch | time by place in the round |"]
        out += ["|---|---|---|---|---|---|---|---|---|---|---|"]
        for c in (c for c in r["cells"] if f"{c['route']} {c['mode']}" == k):
            q = [" / ".join(f"{c['spread'][a][x]:.2f}" for x in ("p5", "p50", "p95", "p99", "max")) for a in ("cand", "ctrl")]
            tail = f"{c['spread']['cand']['tail']:.1%} / {c['spread']['ctrl']['tail']:.1%}" + (" VARIABLE" if c["variable"] else "")
            sd = " / ".join(f"{c['sample_sd'][a + '-D']:.1%}" for a in panels.KINDS)
            place = " ".join(f"{x:.3f}" for x in c["by_place"])
            out += [f"| {score.label(c)} | {c['ctrl']} | {c['metric']} | {q[0]} | {q[1]} | {tail} | {sd} | {ci(c['layout']['cand'])} | {ci(c['layout']['ctrl'])} | {ci(c['aa_by_batch'])} | {place} |"]  # fmt: skip
        out += [""]
    out += ["## The machine", "", f"- other work: {json.dumps(r['outside'])}", f"- clock before each process, MHz: {json.dumps(r['clock_mhz'])}"]
    out += [f"- processes over {score.LOW_CLOCK} times their usual CPU time, W5 / control: {r['low_clock']}"]
    out += [f"- hottest {r['package_c_max']} C; {r['core_throttles']} throttle events", f"- memory over {score.RSS_MOST}: {r['memory_over_1.10']}", f"- variable: {r['variable']}"]
    return "\n".join(out)


def judge(d, registered):
    """The report of the run in directory `d`."""
    plan = load(os.path.join(d, "plan.json"))
    rows = score.lines(os.path.join(d, "exactness.jsonl"))
    r = judge_all(plan, score.lines(os.path.join(d, "samples.jsonl")), score.lines(os.path.join(d, "batches.jsonl")))
    problem = score.unchecked(plan, rows)
    if not problem:
        want = [(p, a) for p in plan["panels"] for a in panels.ARMS]
        problem = next((w for (p, a), x in zip(want, rows, strict=True) if (w := misrouted(p, a, x))), None)
    if not os.path.exists(os.path.join(d, "complete.txt")):
        problem = "the run did not finish"
    if problem:
        for x in r["decisions"].values():
            x["verdict"] = "INVALID"
        r["outcome"] = f"INVALID (MACHINERY): {problem}"
    if plan != registered:
        r["outcome"] = "NOT EVIDENCE (its plan is not the registered one): " + r["outcome"]
    return r


def main():
    if len(sys.argv) < 3 or sys.argv[1] not in ("run", "score"):
        sys.exit(__doc__)
    what = sys.argv.pop(1)
    if what == "run":
        load(sys.argv[sys.argv.index("--plan") + 1])
        return run.main()
    d = sys.argv[1]
    r = judge(d, load(PLAN))
    for file, text in (("report.json", json.dumps(r, indent=1)), ("report.md", markdown(r)), ("outcome.txt", r["outcome"])):
        with open(os.path.join(d, file), "w") as f:
            f.write(text + "\n")
    print(r["outcome"])


if __name__ == "__main__":
    main()
