"""Regenerate the research index and goal-cell summaries from individual same-run contrasts."""

from functools import lru_cache
import gzip
import json
import subprocess

from audit import DATA, RUNS
from screen import ROOT, need
from score import replay

# (forecast before editing, added mechanism, comparison for the increment)
PLAN = {
    "c1": ("cb33a69", "compound table", "base"),
    "c2": ("6c757e1", "bounded staging on C1", "c1"),
    "r1": ("cd63f68", "replay alone", "base"),
    "c3": ("cd63f68", "replay on C2", "c2"),
    "c4": ("cab5643", "provisional replay copies", "c3"),
    "c5": ("12dbd34", "single history position", "c3"),
    "c6": ("49c24f7", "shorter symbolic copy", "c3"),
    "c6r": ("4303395", "same copy schedule in the existing loop", "c3"),
    "f1": ("d8a49ba", "wake relay alone", "base"),
    "c7": ("d8a49ba", "wake relay on C3", "c3"),
    "s1": ("35c7375", "release turns with staging alone", "base"),
    "c8": ("35c7375", "release turns with staging on replay", "r1"),
    "f2": ("6b5a2c4", "dispatch preference alone", "base"),
    "r9": ("6b5a2c4", "dispatch preference on replay", "r1"),
    "c9": ("6b5a2c4", "dispatch preference on C8", "c8"),
    "s10": ("c424ff5", "third-symbol split alone", "s1"),
    "c10": ("c424ff5", "third-symbol split with replay", "c8"),
    "s11": ("a069261", "interior grouping alone", "s1"),
    "c11": ("a069261", "interior grouping with replay", "c8"),
    "s12": ("04a9c72", "single literal decision on S1", "s1"),
    "c12": ("04a9c72", "single literal decision with replay", "c8"),
    "s13": ("7ac1add", "selected length and distance prefixes on S1", "s1"),
    "c13": ("7ac1add", "selected length and distance prefixes with replay", "c8"),
}


def git(*args):
    """Resolve short immutable references in this history."""
    return subprocess.check_output(["git", *args], cwd=ROOT, text=True).strip()


def link(rev):
    """Link to the full SHA even when the displayed identifier is abbreviated."""
    if len(rev) < 40:
        rev = git("rev-parse", rev + "^{commit}")
    return f"[`{rev[:7]}`](https://github.com/lmmx/upigz/commit/{rev})"


@lru_cache
def lookup(name, ref):
    """Cache checked ratios by run and reference."""
    return {(r["key"], r["arm"]): r["ratios"] for r in replay(DATA / (name + ".jsonl.gz"), ref)}


def name_of(who):
    """Use the release name and the exact label of every other arm."""
    return {"base": "#100", "center": "center"}.get(who, who.upper())


def values(name, ref, arm, file, contract, workers, metric):
    """Flag directions only when an individual interval resolves."""
    d = lookup(name, ref)
    vals = []
    for layout in "dj":
        t = d[((file, contract, workers, layout), arm)][metric]
        vals.append(f"{t[0]:.3f}" + ("↓" if t[2] < 1 else "↑" if t[1] > 1 else ""))
    return " / ".join(vals)


def report():
    """Include negative controls. Keep distinct trials and references separate."""
    seen = {}
    rows = []
    trials = []
    for trial, (grid, seed, n, arms) in RUNS.items():
        if grid not in ("all", "candidate", "threshold", "probe", "wake", "targets"):
            continue
        with gzip.open(DATA / (trial + ".jsonl.gz"), "rt") as f:
            h = json.loads(next(f))
        names = arms.split()
        need(h["seed"] == seed and h["pairs"] == n and h["arms"] == names, trial)
        new = []
        for a, ids in h["ids"].items():
            if a not in seen:
                need(grid == "all", a)
                if a != "base":
                    need(
                        int(git("show", "-s", "--format=%ct", ids[0])) <= h["start"],
                        a + " measured before source",
                    )
                    new.append(a)
                    rows.append((trial, a, ids))
            need(seen.setdefault(a, ids) == ids, a)
        selected = new if grid == "all" else [trial.split("-")[0]]
        if trial == "c6-confirm":
            selected = ["c6r"]
        if trial == "c8-targets":
            selected = ["r1", "s1", "c8"]
        for a in selected:
            parent = PLAN[a][2]
            ref = "center" if "dup" in names else "base"
            comparisons = [ref, parent]
            if a == "c8" and "s1" in names:
                comparisons.append("s1")
            for bench in dict.fromkeys(comparisons):
                if bench == "base" and ref == "center":
                    continue
                if bench not in names and bench != "center":
                    continue
                trials.append((trial, n, a, bench))
    need(set(seen) - {"base"} == set(PLAN), "unindexed source")
    print("# Source and measurement index\n")
    print(
        f"Release control {link(seen['base'][0])}, src `{seen['base'][1]}`. Use the original commits as comparison points. Several are deliberately incompatible with adoption. [Start with the decision record](HANDOFF.md).\n"
    )
    print("| Arm | Change being measured | Forecast | Source | Exact src tree | Full comparison |")
    print("|---|---|---|---|---|---|")
    for trial, a, (rev, tree) in rows:
        freeze, desc, _ = PLAN[a]
        number = trial.split("-")[0].upper()
        page = "README" if number == "C1" else number
        need(git("rev-parse", rev + ":src") == tree, a)
        for point in (freeze, rev):
            need(
                git("merge-base", point, "HEAD") == git("rev-parse", point + "^{commit}"),
                a + " missing from review history",
            )
        need(
            int(git("show", "-s", "--format=%ct", freeze))
            <= int(git("show", "-s", "--format=%ct", rev)),
            a + " forecast chronology",
        )
        print(
            f"| {a.upper()} | {desc} | {link(freeze)} | {link(rev)} | `{tree}` | [{number}]({page}.md) |"
        )
    print("\n## Same-run contrasts\n")
    print(
        "Each row uses one shuffled, mirrored comparison. Ratios below one favor the numerator. D and J are the two binary layouts. The arrows mark paired 95% intervals wholly below or above parity, without multiplicity adjustment. No arrow means the interval includes one. The center is the geometric mean of two measurements of the same release executable. Untimed outputs were compared to the reference before each trial. The detailed per-cell tables include CPU, peak memory, faults and the process clock. Treat these as guest observations.\n"
    )
    for label, metric in [("Elapsed time", "wall_ns"), ("CPU time", "cpu_ns")]:
        print(f"### {label}\n")
        print(
            "| Run | Pairs | Comparison | WD stream 16 | WD fresh 20 | Silesia stream 16 | Silesia fresh 20 |"
        )
        print("|---|---:|---|---:|---:|---:|---:|")
        for trial, n, a, bench in trials:
            row = [f"[{trial}](data/{trial}.jsonl.gz)", str(n), f"{name_of(a)} / {name_of(bench)}"]
            for f in ("wd-256", "silesia"):
                for c, t in [("stream", 16), ("fresh", 20)]:
                    row.append(values(trial, bench, a, f, c, t, metric))
            print("| " + " | ".join(row) + " |")
        if metric == "wall_ns":
            print()


if __name__ == "__main__":
    report()
