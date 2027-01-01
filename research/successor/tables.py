"""Render the archived VM cells, including every original flag, without running workloads."""

import json
import math
from pathlib import Path
from statistics import mean, median, stdev

data = Path(__file__).resolve().parent / "data"


def read(name):
    """Load one intact archive."""
    return list(map(json.loads, (data / name).read_text().splitlines()))


def interval(x):
    """Ratios are candidate divided by baseline. Smaller is better."""
    return f"{x[0]:.4f} ({x[1]:.4f}–{x[2]:.4f})"


def confirm():
    """Include the repeated-baseline observations for each release layout."""
    print("""# Measurements on the four-CPU VM

[Method and commands](METHOD.md) · [summary and limits](README.md)

Ratios below one favor the candidate. Parentheses show 95% paired log intervals. All tables keep both halves of every mirrored pair. No i9 candidate measurements.

## Bounded streaming confirmation

[History API driver, 16 pairs](data/confirm.jsonl). The wall ratio covers the call. CPU and peak ratios cover the process. The last column compares the same baseline executable run twice.

| Layout | Workers | Call | CPU | Peak | Duplicate call |
|---|---:|---:|---:|---:|---:|""")
    rows = [r for r in read("confirm.jsonl") if isinstance(r, dict) and "scores" in r]
    assert len(rows) == 8
    for row in sorted(rows, key=lambda r: (r["cell"][3], r["cell"][2])):
        _, _, t, layout = row["cell"]
        a = row["scores"]["combo"]
        d = row["scores"]["dup"]
        print(
            f"| {layout} | {t} | {interval(a['call'])} | {interval(a['lifetime_cpu'])} | {a['peak'][0]:.4f} | {interval(d['call'])} |"
        )


def grid():
    """Retain ordinary D and branch-aligned J separately. No post-data cell selection."""
    raw = read("samples.jsonl")
    cells = {tuple(r["cell"]): r["scores"] for r in raw if isinstance(r, dict) and "cell" in r}
    assert len(cells) == 40
    print("""
## Contracts and memory

[Qualification driver, eight pairs per cell](data/samples.jsonl) · [80 full outputs checked first](data/checks.jsonl)

For APIs the wall and CPU clocks cover the same decode call. For the CLI they cover the command process, including input and output. The peak is process maximum RSS. Per-arm numbers show geometric means in the order 0.1.5 → candidate. J is a diagnostic CLI layout. The raw API vectors include output drop time, faults, retention and load. The physical protocol uses a different sample count, controls and a median peak gate.""")
    for f, title in [("wd-256", "Wikidata"), ("silesia", "Silesia")]:
        print(f"""
### {title}

| Call | Workers | Wall ms | Wall ratio | CPU ms | CPU ratio | Peak MiB | Peak ratio |
|---|---:|---:|---:|---:|---:|---:|---:|""")
        for c, name in [
            ("stream", "Stream"),
            ("fresh", "Fresh"),
            ("cli", "CLI"),
            ("cli-jcc", "CLI J"),
        ]:
            for t in [1, 4, 10, 16, 20]:
                r = cells[f, c, t]

                def arms(i):
                    return f"{r['base'][i]:.2f} → {r['cand'][i]:.2f}"

                print(
                    f"| {name} | {t} | {arms(0)} | {interval(r['wall'])} | {arms(1)} | {interval(r['cpu'])} | {arms(2)} | {r['rss'][0]:.4f} |"
                )
    print("""
## Guard attribution

[One primary recheck](data/flags.log), 24 mirrored triples. These observations supplement the original rows. The rule on [#2](https://github.com/lmmx/upigz/pull/2#issuecomment-8268496115) identified Wikidata 1T CLI and 16T fresh. No secondary cell was re-timed to settle a flag.

| Contract | First wall | Recheck wall | Recheck CPU | Duplicate wall |
|---|---:|---:|---:|---:|""")
    for entry in read("flags.log"):
        key = tuple(entry["cell"])
        assert entry["hashes"] == raw[0]["hashes"] and len(entry["rows"]) == 24
        label = {"cli": "CLI", "fresh": "Fresh"}[key[1]]

        def repeat(arm, column):
            logs = []
            for pair in entry["rows"]:

                def center(a):
                    return mean(math.log(v[column]) for whom, v in pair if whom == a)

                logs.append(center(arm) - center("base"))
            m = mean(logs)
            h = 2.069 * stdev(logs) / math.sqrt(24)  # same table as screen.py
            return [round(math.exp(v), 5) for v in (m, m - h, m + h)]

        print(
            f"| {label} {key[2]}T | {interval(cells[key]['wall'])} | {interval(repeat('cand', 0))} | {repeat('cand', 2)[0]:.4f} | {interval(repeat('dup', 0))} |"
        )
    fresh = [x for x in raw if isinstance(x, list) and x[0] == ["silesia", "fresh", 1]]
    per_arm = [[v for _, rows in fresh for a, v in rows if a == arm] for arm in ("base", "cand")]
    base, cand = per_arm
    assert len(base) == len(cand) == 16
    slow = sorted(cand, key=lambda x: -x[0])[:3]
    assert len({x[4] for x in slow}) == 1
    print(f"""
The **Silesia fresh 1T** point exceeded 1.10. The three largest candidate calls were {", ".join(f"{x[0] / 1e6:.1f}" for x in slow)} ms. Their call CPU times were {", ".join(f"{x[2] / 1e6:.1f}" for x in slow)} ms. They were in the first and last pairs. Each incurred {slow[0][4]:,} minor faults, with a range of {min(x[4] for x in base + cand):,}–{max(x[4] for x in base + cand):,} across all 32 calls. Their separately measured input loads took {", ".join(f"{x[8] / 1e6:.1f}" for x in slow)} ms. The extra CPU was charged inside the call and the page counts barely moved. These records cannot distinguish placement, slower memory service and VM effects. The largest baseline call was {max(x[0] for x in base) / 1e6:.1f} ms. Medians were {median(x[0] for x in base) / 1e6:.1f} and {median(x[0] for x in cand) / 1e6:.1f} ms. All observations enter the geometric means and intervals. A median comparison cannot clear the guard. The 1T J CLI point also exceeded 1.05, and 20T ordinary fresh had a lower wall limit above parity. The 4T Silesia CLI CPU increase also warrants attention.

With default chunk size, [fresh](../../src/lib.rs#L238) and [streaming](../../src/lib.rs#L286) use the direct decoder for one worker, bypassing both changed modules. [Direct diagnostic](data/direct.json) on the exact guard files. No TokenDecoder, replay or commit symbols executed. In each pair the normalized assembly hashes of both the direct body and table builder agree. Their instruction, load, store and branch counts also agree. Differences in simulated cache and branch misses remain. Addresses are offsets modulo 64 for the hot body. Dynamic counts below cover the process, in millions.

| 1T case | Offset | Instructions | D1 misses | Simulated L2 data misses | Conditional misses |
|---|---:|---:|---:|---:|---:|""")
    direct = json.loads((data / "direct.json").read_text())
    for key, title, binary in [
        ("cli", "Wikidata CLI", "upigz-{}"),
        ("fresh", "Silesia fresh", "upigz-api-{}"),
        ("aligned", "Silesia CLI J", "upigz-{}-jcc"),
    ]:
        runs = direct[key]
        for a, run in runs.items():
            assert run["sha256"] == raw[0]["hashes"][binary.format(a)]
            assert not run["changed_functions_seen"]
        for method in ("body", "tables_opt"):
            l, r = [runs[a]["kernels"][method] for a in ("base", "cand")]
            assert l["assembly"]["normalized_sha256"] == r["assembly"]["normalized_sha256"]
            for e in ("Ir", "Dr", "Dw", "Bc", "Bi"):
                assert l["events"][e] == r["events"][e]
        offsets = " → ".join(
            str(runs[a]["kernels"]["body"]["assembly"]["offset_mod_64"]) for a in ("base", "cand")
        )

        def count(*keys):
            return " → ".join(
                f"{sum(runs[a]['summary'][k] for k in keys) / 1e6:.5f}" for a in ("base", "cand")
            )

        print(
            f"| {title} | {offsets} | {count('Ir')} | {count('D1mr', 'D1mw')} | {count('DLmr', 'DLmw')} | {count('Bcm')} |"
        )
    print("""
This narrows the source of risk. It does not measure the native cost of placement or exclude effects outside the two matched functions. No sample is discarded and the 1T result remains unresolved.""")


def traffic():
    """Account separate surfaces, retaining both replay alternatives."""
    costs = json.loads((data / "traffic.json").read_text())
    print("""
## Logical traffic

[Counter build](data/traffic.json), decimal MB. Surplus counts both reads and writes for matches and replay literals. First-pass literal surplus counts only stores into the byte tape and two-byte symbolic history. Rewinds count both directions. The last column counts commands accepted in packets. Worker and striped are alternative schedules of the same commands.

| File | Stage | Match surplus | Literal surplus | Rewind traffic | Grouped commands |
|---|---|---:|---:|---:|---:|""")
    for f in ("wd-256", "silesia"):
        for stage in ("p1", "worker", "striped"):
            left, right = [costs[f][a][stage] for a in ("base", "combo")]
            assert left["fast_matches"] == right["fast_matches"]
            assert left["rewind_rw"] == right["rewind_rw"]

            def pair(key):
                return f"{left[key] / 1e6:.2f} → {right[key] / 1e6:.2f}"

            print(
                f"| {f} | {stage} | {pair('match_surplus_rw')} | {pair('literal_surplus_rw')} | {left['rewind_rw'] / 1e6:.2f} | {right['grouped_commands']:,} |"
            )


if __name__ == "__main__":
    assert __debug__
    confirm()
    grid()
    traffic()
