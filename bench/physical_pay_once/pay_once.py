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

import json
import os
import re
import subprocess
import sys
from collections import defaultdict
from pathlib import Path
from statistics import median

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(os.path.dirname(HERE), "physical_w5"))
sys.dont_write_bytecode = True
import w5  # noqa: E402  (hooks bench/physical onto the path and imports its modules)

panels, run, score = w5.panels, w5.run, w5.score
decoder, name, policy = w5.decoder, w5.name, w5.versus

PLAN = os.path.join(HERE, "plan.json")
REGISTRATION = Path(HERE).parent / "i9-pay-once.frozen"
# Exact adapter projection, including the eight 64-bit output hashes absent from plan_frozen.
PLAN_SHA256 = "b283e2de058f72f9a98b421f263b7f751afe118fff120241c3dd12fd5be97d33"
CANDIDATE = "pay_once_fresh"
M3A = "w3_m3a_lin_composed"
SPLIT2 = "w5_split_direct_2t"
DIRECT1 = "w5_direct_1t"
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


def registered():
    return [
        line.split()
        for line in REGISTRATION.read_text().splitlines()
        if line.split()[:1] == ["status"]
    ] == [["status", "frozen"]]


def reference():
    if run.digest(PLAN) != PLAN_SHA256:
        raise ValueError("adapter plan differs from the reviewed registration")
    return panels.load(PLAN)


def check(plan):
    full = reference()
    if plan != full and plan != dry(full):
        return ["expected the exact registered plan or its three-cell dry projection"]
    return []


def load(path):
    plan = panels.load(path)
    if errors := check(plan):
        raise ValueError(f"{path}: {errors[0]}")
    return plan


# Effective bytes from choose_geometry on the pinned inputs, checked against
# the original exactness receipt. Shape 2 splits by member, not by chunk.
EFFECTIVE = {
    "wd-256": {2: 2097152, 4: 524288, 10: 524288, 20: 262144},
    "wd-64": {2: 1167581, 4: 524288, 10: 262144, 20: 262144},
    "binary": {4: 262144, 10: 262144, 20: 262144},
    "heldout-docs": {4: 524288, 10: 262144},
    "source": {4: 65536},
    "mm-lead2b-wd64": {4: 524288, 10: 262144},
    "mm-10x-wd": {4: 0, 10: 0},
    "mm-bgzf-64k": {4: 0},
}


def misrouted(p, arm, r):
    """Pre-flight routing and spill gate (None if valid; string reason otherwise)."""
    if arm.startswith("ctrl"):
        want = decoder(p["ctrl"])[0]
        return (
            None
            if r.get("path") == want
            else f"{arm} on {name(p)} took {r.get('path')}, not {want}"
        )
    if any(type(r.get(k)) is not int for k in ("members", "chunks_kept", "spills", "eff_cb")):
        return f"{arm} on {name(p)} missing or malformed candidate telemetry"
    expected = EFFECTIVE[p["corpus"]][p["threads"]]
    if r["eff_cb"] != expected:
        return f"{arm} on {name(p)} effective chunk {r['eff_cb']}, expected {expected}"
    if r["spills"] != 0:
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
    if r["members"] != 1:
        return f"{arm} on {name(p)} expected exactly one member"
    if r.get("path") != "single_scope_pay_once":
        return f"{arm} on {name(p)} took {r.get('path')}, not single_scope_pay_once"
    # Even source (387871 bytes) exceeds twice its effective chunk.
    # Reaching BFINAL before a handoff is not the small-input fallback.
    if r.get("chunks_kept", 0) < 2:
        return f"{arm} on {name(p)} kept {r.get('chunks_kept')} chunks (< 2)"
    return None


def branches(exe):
    """bench/physical's 32-byte branch-boundary count across all three measured crates."""
    text = subprocess.run(
        ["objdump", "-d", "-C", exe], check=True, capture_output=True, text=True
    ).stdout
    ours, n, bad = set(), 0, 0
    seen = set()
    for line in text.split("\n"):
        if line.endswith(">:"):
            ours = {c for c in CRATES if c in line}
        elif ours and (m := re.match(r"\s*([0-9a-f]+):\t((?:[0-9a-f]{2} )+)\s*\t(j\w+)\s", line)):
            at, size = int(m[1], 16), len(m[2].split())
            seen.update(ours)
            n += 1
            bad += at // 32 != (at + size) // 32
    if missing := set(CRATES) - seen:
        raise ValueError(f"{exe}: no decoder branches for {sorted(missing)}")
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
        arm, suffix = control(c)
        parts[arm, suffix, c["metric"]].append(c)
        if not c["aa_pass"]:
            failed[c["why"]["kind"]].append(f"{score.label(c)} vs {c['against']} {c['metric']}")
    got = {k: versus(v, k[0]) for k, v in parts.items()}
    # Keep W5's per-control gain/STOP rule. The secondary-loss exception, however,
    # requires *every* same-thread Wikidata comparison, including the 256 KiB ones.
    if cells[0]["route"] == "fresh_ht":
        for (_, suffix, metric), v in got.items():
            if not suffix:
                pooled = score.verdict([c for c in cells if c["metric"] == metric])
                v["losses"].extend(
                    loss for loss in v["accepted_losses"] if loss in pooled["losses"]
                )
                v["accepted_losses"] = pooled["accepted_losses"]
                if v["gains"] and v["losses"]:
                    v["verdict"] = "LOSS"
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
    return (
        f"{d['verdict']} [{bm}]{mem}"
        if bm and d["verdict"] != "INVALID"
        else f"{d['verdict']}{mem}"
    )


w5_markdown = w5.markdown


def require(ok, why):
    if not ok:
        raise ValueError(why)


def verify_process(p, r, corpus):
    require(r["termination"] == "success" and not r.get("err"), "failed child")
    require((r["out_bytes"], r["hash"]) == (corpus["raw_bytes"], corpus["hash"]), "wrong output")
    require(r["warm_ms"] == [], "unexpected warm calls")
    require(
        len(r["api_ms"]) == 1 and score.number(r["api_ms"][0]) and score.number(r["drop_ms"]),
        "missing or impossible decode/drop time",
    )
    require(
        len(r["cpu_ms"]) == 1 and score.number(r["cpu_ms"][0]), "missing or impossible CPU time"
    )
    require(type(r["rss_kb"]) is int and r["rss_kb"] > 0, "missing or impossible peak memory")
    require(
        len(r["minflt"]) == 1 and type(r["minflt"][0]) is int and r["minflt"][0] >= 0,
        f"{name(p)}: invalid minor fault count",
    )


def verify_machine(m):
    require(
        m["thp"] == "always [madvise] never" and m["quota"] == "unlimited",
        "wrong memory or CPU regime",
    )
    require(
        m["driver"] not in ("none", None)
        and m["governor"] not in ("none", None)
        and m["epp"]
        and type(m["turbo"]) is bool,
        "missing clock settings",
    )


class Runner(w5.Runner):
    """Apply the same guards to the warm-up, exactness and timed paths."""

    def __init__(self, a, plan):
        require(plan == (dry(reference()) if a.dry else reference()), "wrong plan for run mode")
        if not a.dry:
            require(registered(), "draft registration requires --dry")
            require(0 < a.seconds <= plan["budget_seconds"], "invalid time budget")
            verify_machine(run.machine(run.cpu_list(run.read(run.CPU + "online"))))
            require(score.number(run.package_c()), "missing package temperature")
        self.builds = {x: run.digest(os.path.join(a.bin, x)) for x in panels.LAYOUTS}
        require(self.builds["D"] != self.builds["J"], "identical builds")
        Path(a.out, "builds.json").write_text(json.dumps(self.builds))
        super().__init__(a, plan)
        self.initial = run.machine(self.cpus)

    def copy(self):
        super().copy()
        for arm, exe in self.exe.items():
            require(run.digest(exe) == self.builds[arm[-1]], f"changed binary {arm}")

    def child(self, p, arm, env=None, how=None):
        r = super().child(p, arm, env, how)
        verify_process(p, r, self.plan["corpora"][p["corpus"]])
        self.left()
        return r

    def batch(self, p, index):
        require(run.machine(self.cpus) == self.initial, "machine changed")
        super().batch(p, index)
        require(run.machine(self.cpus) == self.initial, "machine changed")
        self.left()


def verify_records(plan, samples, batches, builds, short):
    expected = [(name(p), i) for p, i in panels.schedule(plan)]
    require([(b["panel"], b["index"]) for b in batches] == expected, "wrong batch schedule")
    require(
        all(score.number(b["effort_seconds"]) for b in batches)
        and sum(b["effort_seconds"] for b in batches) <= plan["budget_seconds"],
        "invalid total effort",
    )
    by_name = {name(p): p for p in plan["panels"]}
    executables = {a: builds[a[-1]] for a in panels.ARMS}
    per_batch = plan["rounds_per_batch"] * panels.CYCLE
    require(len(samples) == len(batches) * per_batch, "wrong process count")
    for n, b in enumerate(batches):
        p = by_name[b["panel"]]
        c = plan["corpora"][p["corpus"]]
        m = b["machine"]
        require(
            type(b["core_throttles"]) is int and b["core_throttles"] >= 0, "invalid throttle count"
        )
        require(
            score.number(b["package_c"]) or (short and b["package_c"] is None),
            "invalid temperature",
        )
        if not short:
            verify_machine(m)
        require(m["files"] == {c["file"]: c["gz_sha256"]}, "wrong corpus digest")
        require(m["executables"] == executables, "wrong executable digest")
        for s in samples[n * per_batch : (n + 1) * per_batch]:
            require((s["panel"], s["batch"]) == expected[n], "out-of-order batch")
            verify_process(p, s, c)
            freq = s["mhz"]
            require(
                len(freq) == 2 and all(score.number(v) or (short and v is None) for v in freq),
                "missing before/after process clock",
            )


def diagnostics(r, plan, samples, batches):
    by = defaultdict(list)
    for s in samples:
        by[s["panel"], s["arm"].split("-")[0]].append(s)
    r["over_1.05"] = []
    for c in r["cells"]:
        n = name(c)
        raw = plan["corpora"][c["corpus"]]["raw_bytes"]
        arms = {k: by[n, k] for k in ("cand", "ctrl")}
        faults = {k: median(s["minflt"][0] for s in rows) for k, rows in arms.items()}
        require(faults["ctrl"] > 0, f"{n}: undefined fault ratio")
        c["minflt"] = faults
        c["minflt_ratio"] = faults["cand"] / faults["ctrl"]
        c["drop_ns_per_byte"] = {
            k: median(s["drop_ms"] for s in rows) * 1e6 / raw for k, rows in arms.items()
        }
        if c["metric"] == "api":
            for field in ("minflt_ratio", "rss_ratio"):
                if c[field] > 1.05:
                    r["over_1.05"].append(f"{n} {field} {c[field]:.4f}")
    r["clock_after_mhz"] = score.clock([{"mhz": s["mhz"][1:]} for s in samples])
    for key in ("package_c", "core_throttles"):
        values = [b[key] for b in batches if b[key] is not None]
        r[key + "_distribution"] = (
            {f"p{q}": score.quantile(values, q / 100) for q in (5, 50, 95)} if values else None
        )


def markdown(r):
    text = w5_markdown(r).replace("W5", "pay_once_fresh")
    if not r.get("cells") or "over_1.05" not in r:
        return text
    rows = [
        "",
        "## Fresh output",
        "",
        f"Over 1.05× {r['over_1.05']}",
        "",
        "| Cell | Fault ratio | VmHWM ratio | Drop ns/B candidate | Drop ns/B control |",
        "|---|---:|---:|---:|---:|",
    ]
    for c in r["cells"]:
        if c["metric"] == "api":
            d = c["drop_ns_per_byte"]
            rows.append(
                f"| {name(c)} | {c['minflt_ratio']:.4f} | {c['rss_ratio']:.4f} | {d['cand']:.5f} | {d['ctrl']:.5f} |"
            )
    return text + "\n".join(rows)


def judge(directory, full=None):
    d = Path(directory)
    try:
        if full is None:
            full = reference()
        plan = load(d / "plan.json")
        short = plan == dry(full)
        require(short or plan == full, "unregistered plan")
        require(not (d / "stopped.txt").exists(), "run stopped")
        done = re.fullmatch(
            r"(\d+) batches, (\d+) s waited for a quiet machine",
            (d / "complete.txt").read_text().strip(),
        )
        count = sum(p["batches"] for p in plan["panels"])
        require(
            done and int(done[1]) == count and int(done[2]) <= plan["wait_seconds"],
            "incomplete or excessive wait",
        )
        layout = json.loads((d / "layout.json").read_text())
        for x in panels.LAYOUTS:
            total, bad = layout[x]
            require(
                type(total) is int and type(bad) is int and total > 0 and 0 <= bad <= total,
                "invalid layout",
            )
        require(
            0 <= 20 * layout["J"][1] <= layout["D"][1] and layout["D"][1] > 0, "layout gate failed"
        )
        builds = json.loads((d / "builds.json").read_text())
        require(
            builds["D"] != builds["J"]
            and all(re.fullmatch("[0-9a-f]{64}", builds[x]) for x in panels.LAYOUTS),
            "bad build pins",
        )
        exact = score.lines(d / "exactness.jsonl")
        if problem := score.unchecked(plan, exact):
            raise ValueError(problem)
        for (p, a), row in zip(
            ((p, a) for p in plan["panels"] for a in panels.ARMS), exact, strict=True
        ):
            verify_process(p, row, plan["corpora"][p["corpus"]])
            if problem := misrouted(p, a, row):
                raise ValueError(problem)
        batches = score.lines(d / "batches.jsonl")
        samples = score.lines(d / "samples.jsonl")
        r = judge_all(plan, samples, batches, builds)
        if not r["cells"]:
            return r
        synthetic = any(b["machine"]["host"] == "SYNTHETIC" for b in batches)
        require(synthetic or short or registered(), "unregistered full run in draft")
        if synthetic or short:
            mode = "SYNTHETIC" if synthetic else "DRY"
            r["outcome"] = f"{mode} / NOT EVIDENCE: " + r["outcome"]
        return r
    except (
        OSError,
        ValueError,
        KeyError,
        IndexError,
        TypeError,
        ArithmeticError,
        AttributeError,
    ) as e:
        return {"outcome": f"INVALID (MACHINERY): {e}", "decisions": {}, "cells": []}


# W5 resolves its callbacks in its module, as does the shared runner.
for f in (check, misrouted, against, versus, decide, hold, said, markdown):
    setattr(w5, f.__name__, f)
w5.PLAN, w5.__doc__ = PLAN, __doc__
panels.dry, run.branches, run.Runner = dry, branches, Runner


def judge_all(plan, samples, batches, builds=None):
    """Replay records before reporting any decision. Unit-level rules use w5.judge_all."""
    try:
        if errors := check(plan):
            raise ValueError(errors[0])
        short = plan == dry(reference())
        if builds is None:
            copies = batches[0]["machine"]["executables"]
            builds = {x: copies[f"cand-{x}"] for x in panels.LAYOUTS}
        verify_records(plan, samples, batches, builds, short)
        r = w5.judge_all(plan, samples, batches)
        if r["cells"]:
            diagnostics(r, plan, samples, batches)
        for decision in r["decisions"].values():
            if decision["verdict"] == "INVALID":
                decision["by_metric_if_valid"] = decision["by_metric"]
                decision["by_metric"] = dict.fromkeys(decision["by_metric"], "INVALID")
        return r
    except (ValueError, KeyError, IndexError, TypeError, ArithmeticError, AttributeError) as e:
        return {"outcome": f"INVALID (MACHINERY): {e}", "decisions": {}, "cells": []}


def main():
    if len(sys.argv) >= 3 and sys.argv[1] == "run":
        if "--dry" not in sys.argv and not registered():
            sys.exit("REFUSED: draft registration requires --dry pending release")
        if "--dry" not in sys.argv:
            read_clock = run.clock_mhz

            def mandatory_clock(cpus):
                mhz = read_clock(cpus)
                require(score.number(mhz), "missing process clock")
                return mhz

            run.clock_mhz = mandatory_clock
        return w5.main()
    if len(sys.argv) != 3 or sys.argv[1] != "score":
        sys.exit(__doc__)
    d = Path(sys.argv[2])
    r = judge(d)
    for file, text in (
        ("report.json", json.dumps(r, indent=1, allow_nan=False)),
        ("report.md", markdown(r)),
        ("outcome.txt", r["outcome"]),
    ):
        (d / file).write_text(text + "\n")
    print(r["outcome"])
    return int("INVALID (" in r["outcome"])


if __name__ == "__main__":
    sys.exit(main())
