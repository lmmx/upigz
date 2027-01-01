"""Emit exact rebuild and full-call commands from registered, independently auditable runs."""

import argparse
import gzip
import json
import re

from audit import DATA, RUNS, INTERACTIONS, MORE
from score import replay
from screen import need, LAYOUTS, GRIDS


def recipe(runs):
    """Check every archived design before emitting a script. Never run it implicitly."""
    pins = {}
    generic = {}
    members = False
    for trial in runs:
        path = DATA / (trial + ".jsonl.gz")
        grid, seed, pairs, arms = RUNS[trial]
        with gzip.open(path, "rt") as f:
            h = json.loads(next(f))
        need((h["seed"], h["pairs"], h["arms"]) == (seed, pairs, arms.split()), trial)
        expected = [[*k, l] for k in GRIDS[grid] for l in LAYOUTS[grid]]
        need(h["keys"] == expected and replay(path), trial + " coverage")
        members |= grid == "members"
        for name, (commit, _) in h["ids"].items():
            need(re.fullmatch("[a-z0-9]+", name) and re.fullmatch("[0-9a-f]{40}", commit), name)
            need(pins.setdefault(name, commit) == commit, "commit drift")
            if grid == "ordinary":
                generic[name] = True
    print("""#!/usr/bin/env bash
set -euo pipefail
# From the root of the research checkout. Prepare the two pinned corpora first.
test -d "${S:?set S to a new absolute scratch path}/corpus"
test ! -e "$S/artifacts"
P=research/compound_tokens
mkdir -p "$S/bin" "$S/results"
cpus=${CPUS:-0-3}""")
    if members:
        print('python3 "$P/members.py" "$S"')
    for name, commit in pins.items():
        print(f'bash "$P/build.sh" "$S" {name} {commit}')
    if generic:
        print('bash "$P/ordinary.sh" "$S"', *generic)
    for trial in runs:
        grid, seed, pairs, arms = RUNS[trial]
        print(f'out="$S/results/{trial}"')
        print(
            f'taskset -c "$cpus" python3 "$P/screen.py" "$S" "$out.jsonl" {arms} --grid {grid} --layouts {LAYOUTS[grid]} --pairs {pairs} --seed {seed}'
        )
        refs = ["base"]
        if "dup" in arms.split():
            refs += ["dup", "center"]
        # Include every measured parent including prior negative variants.
        refs.extend(k for k in arms.split() if k not in refs)
        print("for ref in", " ".join(refs), "; do")
        print(
            f'  python3 "$P/score.py" "$out.jsonl" --grid {grid} --ref "$ref" > "$out-vs-$ref.md"'
        )
        print("done")
        if trial in INTERACTIONS:
            print(
                'python3 "$P/factor.py" "$out.jsonl"',
                *INTERACTIONS[trial],
                '> "$out-interaction.md"',
            )
        for label, parent, single, both, origin in MORE.get(trial, ()):
            print(
                f'python3 "$P/factor.py" "$out.jsonl" {parent} {single} {both} --origin {origin} > "$out-interaction-{label}.md"'
            )


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("runs", nargs="+", choices=list(RUNS))
    names = p.parse_args().runs
    need(len(set(names)) == len(names), "duplicate trial")
    recipe(names)
