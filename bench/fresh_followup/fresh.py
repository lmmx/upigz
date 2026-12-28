"""Draft only. Print the new plan, check it on two short dry cells or score that dry bundle.

    python3 -I bench/fresh_followup/fresh.py plan
    python3 -I bench/fresh_followup/fresh.py dry OUT BIN_DIR CORPUS_DIR
    python3 -I bench/fresh_followup/fresh.py score OUT

There is deliberately no entry point for a qualification attempt.
"""

import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.dont_write_bytecode = True
sys.path.insert(0, str(HERE.parent / "physical_m3a"))
import m3a  # noqa: E402

# Indexed by corpus and thread count, from receipt.py on the verified #34 archive.
ROUNDS = {
    "wd-256": {4: 72, 10: 144, 20: 120},
    "wd-64": {4: 72, 10: 216, 20: 264},
    "binary": {10: 96, 20: 336},
    "heldout-docs": {10: 72, 20: 216},
    "source": {10: 192, 20: 192},
}


def plan():
    old = m3a.load(m3a.PLAN)
    panels = [
        {**p, "batches": ROUNDS[p["corpus"]][p["threads"]] // 24}
        for p in old["panels"]
        if (p["route"], p["mode"]) == ("guard", "oneshot")
    ]
    return {
        **old,
        "question": "Does corrected fresh output meet the proposed repair margin against qualified M3a?",
        "registration": "docs/journal/2026-12-28-m3a-fresh-registration.md",
        "seed": 341228,
        "wait_seconds": 900,
        "budget_seconds": 3600,
        "corpora": {k: old["corpora"][k] for k in ROUNDS},
        "panels": panels,
    }


def dry(full):
    return {
        **full,
        "rounds_per_batch": 12,
        "panels": [
            {**p, "batches": 2}
            for p in full["panels"]
            if (p["corpus"], p["threads"]) in {("binary", 20), ("heldout-docs", 10)}
        ],
    }


def check(candidate):
    if candidate not in (plan(), dry(plan())):
        raise ValueError("foreign plan")
    if errors := m3a.panels.check(candidate) + m3a.check(candidate):
        raise ValueError(errors)


def main(args):
    full = plan()
    check(full)
    if args == ["plan"]:
        print(json.dumps(full, indent=1))
        return
    if len(args) == 4 and args[0] == "dry":
        _, directory, builds, corpus = args
        path = Path(directory).with_suffix(".dry.json")
        short = dry(full)
        check(short)
        with path.open("x") as f:
            json.dump(short, f, indent=1)
        sys.argv = [
            __file__,
            directory,
            "--plan",
            str(path),
            "--bin",
            builds,
            "--corpora",
            corpus,
            "--seconds",
            "300",
        ]
        m3a.run.main()
    elif len(args) == 2 and args[0] == "score":
        directory = args[1]
    else:
        sys.exit(__doc__)
    out = Path(directory)
    if json.loads((out / "plan.json").read_text()) != dry(full):
        sys.exit("only the dry plan can be scored")
    result = m3a.judge(directory, full)
    result["outcome"] = "DRY ONLY. " + result["outcome"]
    (out / "report.json").write_text(json.dumps(result, indent=1) + "\n")
    (out / "report.md").write_text(m3a.markdown(result) + "\n")
    print(result["outcome"])
    if len(result["cells"]) != 4 or "INVALID (MACHINERY)" in result["outcome"]:
        sys.exit("dry run failed")


if __name__ == "__main__":
    main(sys.argv[1:])
