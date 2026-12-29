"""Local experiments in fresh processes. See PLAN.md. Never a qualification runner."""

import argparse
import csv
import json
import os
import random
import subprocess
import sys
from pathlib import Path

import extra
import lab


def schedule(cells, pairs, arms, seed):
    """Randomly rotate an arm permutation across pairs; reverse each one, preserving adjacency."""
    rng = random.Random(seed)
    order = []
    for cell in cells:
        for i in range(pairs):
            if i % len(arms) == 0:
                row = rng.sample(arms, len(arms))
            row = row[1:] + row[:1]
            for layout in lab.FLAGS:
                order.append((cell, layout, i, row.copy()))
    rng.shuffle(order)
    for cell, layout, i, row in order:
        for reverse in [0, 1]:
            for pos, arm in enumerate(row[::-1] if reverse else row):
                yield (*cell, layout, i, reverse, pos, arm)


def risks(summary):
    """Local diagnostic triggers fixed in LOG.md. Never a qualification score."""
    flagged = []
    for key, t in lab.GUARD:
        q = summary[f"{key}/{t}"]["ratios"]["ctrl"]
        watch = q["rss"] > 1.10
        for m in ("api_ms", "incl"):
            d, j, both = (q[m][x] for x in ("D", "J", "DJ"))
            if lab.PLAN["corpora"][key]["primary"]:
                watch |= max(d[0], j[0], both[2]) > 1.03
            else:
                watch |= max(d[2], j[0], both[2]) > 1.05
        if watch:
            flagged.append((key, t))
    return flagged


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("out", type=Path)
    ap.add_argument("revision")
    ap.add_argument(
        "--recheck",
        type=Path,
        help="for --set guard, select ambiguous guard cells from a completed local validation",
    )
    ap.add_argument("--prev", help="another repaired checkpoint as a fourth decoder")
    ap.add_argument("--pairs", type=int, required=True)
    ap.add_argument("--seed", type=int, required=True)
    ap.add_argument(
        "--set",
        choices=[
            "target",
            "binary",
            "continuation",
            "screen",
            "guard",
            "validate",
            "extra",
            "small",
        ],
        default="target",
    )
    ap.add_argument(
        "--inputs", type=Path, help="directory created by extra.py, for --set extra or small"
    )
    ap.add_argument(
        "--interaction", action="store_true", help="include R1 and R3 in the R7 vs R6 comparison"
    )
    args = ap.parse_args()
    out = args.out.resolve()
    cells = lab.TARGETS
    if args.set == "binary":
        cells = [("binary", t) for t in (4, 10, 20)]
    if args.set == "continuation":
        cells = cells + [("heldout-docs", 4), ("binary", 4)]
    if args.set == "screen":
        cells = cells + [("wd-64", 20), ("source", 20)]
    if args.set in ("guard", "validate"):
        cells = lab.GUARD
    if args.recheck:
        if args.set != "guard" or args.prev or args.pairs != 80 or args.seed != 2994:
            ap.error("recheck requires --set guard --pairs 80 --seed 2994 and no --prev")
        earlier = json.loads((args.recheck / "inputs.json").read_text())
        if (
            earlier["cand"] != lab.git("rev-parse", args.revision + "^{commit}")
            or earlier["pairs"] != 60
            or earlier["seed"] != 2991
            or earlier["arms"] != ["cand", "same", "ctrl"]
            or list(map(tuple, earlier["cells"])) != lab.GUARD
        ):
            ap.error("wrong validation comparison")
        cells = risks(json.loads((args.recheck / "summary.json").read_text()))
        if not cells:
            print("No local guard follow-up indicated")
            return
    controls = {"base": lab.BASE}
    if args.prev:
        controls["prev"] = args.prev
    if args.interaction:
        if (
            args.set != "screen"
            or not args.prev
            or lab.git("rev-parse", args.prev + "^{commit}")
            != lab.git("rev-parse", "d4c07dd^{commit}")
        ):
            ap.error("the interaction comparison requires --set screen --prev d4c07dd")
        controls.update(step="b0d56bc", join="9512db0")
    # Final validation is the unmodified physical child, with no local adapter.
    if args.set == "validate":
        controls = {}
    pins = None
    if args.set in ("extra", "small"):
        if not args.inputs or args.prev:
            ap.error("extra/small requires --inputs and no --prev")
        lab.GZ = args.inputs.resolve()
        pins = json.loads((lab.GZ / "extra.json").read_text())
        extra.include(pins)
        cells = extra.EXTRA if args.set == "extra" else extra.SMALL
    elif args.inputs:
        ap.error("--inputs is for extra/small only")
    out.mkdir()
    meta = lab.sources(out, args.revision, controls)
    # The qualified reference can take quadratic time on concatenations.
    if args.set == "small":
        del meta["ctrl"]
    arms = list(meta)
    if args.recheck:
        meta["validation_sha256"] = lab.sha(args.recheck / "summary.json")
    if pins:
        meta["extra_inputs"] = pins
    if args.pairs % len(arms) != 0 or args.pairs < 6:
        raise ValueError("use at least six pairs in full balanced cycles")
    meta.update(
        cells=cells,
        arms=arms,
        pairs=args.pairs,
        seed=args.seed,
        affinity=sorted(os.sched_getaffinity(0)),
        rustc=subprocess.check_output(["rustc", "-Vv"], text=True),
        flags=lab.FLAGS,
        harness=lab.git("rev-parse", "HEAD"),
        machine=subprocess.check_output(["lscpu"], text=True),
        quota=Path("/sys/fs/cgroup/cpu.max").read_text().strip(),
    )
    lab.verify_inputs(cells)
    meta["builds"] = {layout: lab.build(out, layout) for layout in lab.FLAGS}
    (out / "inputs.json").write_text(json.dumps(meta, indent=1) + "\n")
    with (out / "preflight.jsonl").open("x") as f:
        for cell in cells:
            for layout in lab.FLAGS:
                for arm in arms:
                    result, err = lab.call(out / layout, arm, cell, check=True)
                    if err:
                        raise ValueError(err)
                    print(json.dumps(dict(cell=cell, layout=layout, arm=arm, **result)), file=f)
    print("all preflights exact", out, flush=True)
    with (out / "samples.csv").open("x") as f:
        w = csv.writer(f, lineterminator="\n")
        w.writerow(
            "file threads layout pair reverse position arm api_ms drop_ms cpu_ms faults rss_kib nivcsw hash bytes".split()
        )
        for row in schedule(cells, args.pairs, arms, args.seed):
            key, t, layout, i, rev, pos, arm = row
            r, err = lab.call(out / layout, arm, (key, t))
            if err:
                raise ValueError(err)
            w.writerow(
                [
                    *row,
                    r["api_ms"][0],
                    r["drop_ms"],
                    r["cpu_ms"][0],
                    r["minflt"][0],
                    r["rss_kb"],
                    r["nivcsw"][0],
                    r["hash"],
                    r["out_bytes"],
                ]
            )
            if pos == len(arms) - 1:
                f.flush()
    subprocess.run([sys.executable, lab.HERE / "analyze.py", out], check=True)


if __name__ == "__main__":
    main()
