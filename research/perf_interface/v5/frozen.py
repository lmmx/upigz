"""Verify the freeze and read completed predictions. Evaluation has no price-fitting entry point."""
from __future__ import annotations

import json
from pathlib import Path

from .inputs import EVIDENCE, ROOT, read, sha
from .design import STUDIES
from .observe import need

DEFAULT = EVIDENCE / "frozen"
SCHEMA = "cfar-v5-freeze-1"


def digest(paths, root):
    return {str(p.relative_to(root)): sha(p.read_bytes()) for p in sorted(paths)}


def products(path):
    return digest((p for p in path.rglob("*") if p.is_file() and p != path/"seal.json"), path)


def inputs():
    names = ("__init__ inputs overlap observe calibrate services aux search sweep headers detail discard geometry design "
             "machine micro faults trace replay transfer engine stages workload uncertainty forecast frozen freeze build")
    code = [ROOT/f"v5/{name}.py" for name in names.split()]
    code += [ROOT/"v5"/name for name in ("MODEL.md", "VALIDATION.md", "validate_vm.py",
                                        "metrics.py", "decision.py")]
    code.extend(p for p in (ROOT/"v5").iterdir() if p.suffix in (".rs", ".c", ".json"))
    code.extend(ROOT/f"corpus_split{suffix}.json" for suffix in ("", "_v2", "_v3", "_v5"))
    code += [ROOT/"V5_PROTOCOL.md", ROOT/"distillate/src/branch_trace.rs",
             ROOT/"projectors/Cargo.toml", ROOT/"projectors/Cargo.lock"]
    code.extend((ROOT/"projectors/src").glob("*.rs"))
    code.extend(ROOT/"i9_calibration"/n for n in (
        "grid.py", "build_child.py", "child.rs", "run_i9_cal.sh", "score_i9_cal.py", "collect_grid.py",
        "rank_abstention_gates_frozen.json", "predictions_frozen.json", "predictions_frozen_v3.json",
        "predictions_frozen_v4_contrasts.json"))
    code.extend(p for p in (EVIDENCE/"calibration").glob("*") if p.is_file())
    code.extend(EVIDENCE/k for k in ("geometry.jsonl", "copy_tiers.jsonl", "discard.json", "headers.json",
                                     "detail_build.json", "discard_build.json"))
    return digest(code, ROOT)


def verify(path=DEFAULT, source=True):
    path = Path(path)
    meta = read(path/"seal.json")
    need(meta["schema"] == SCHEMA, "unrecognized freeze")
    need(meta["products"] == products(path), "frozen prediction or product changed")
    if source:
        need(meta["inputs"] == inputs(), "source or calibration evidence changed")
    return sha((path/"seal.json").read_bytes())


def records(path):
    for line in path.read_text().splitlines():
        yield json.loads(line)


def index(path, field="key"):
    rows = {}
    for r in records(path):
        key = r[field]
        need(key not in rows, "duplicate prediction")
        rows[key] = r
    return rows


class Panel:
    def __init__(self, target, root=DEFAULT):
        need(target in (*STUDIES, "i9"), "unknown panel")
        self.seal = verify(root)
        self.target = target
        directory = root/target
        self.cells = index(directory / "walls.jsonl")
        self.explanations = index(directory / "paths.jsonl")
        self.pairs = index(directory / "pairs.jsonl", "id")
        self.scenarios = read(directory/"scenarios.json")
        self.summary = read(directory/"summary.json")
        need(len(self.cells) == self.summary["cells"] and len(self.pairs) == self.summary["contrasts"]
             and len(self.explanations) == self.summary["runs"], "incorrect prediction count")
        for p in self.pairs.values():
            need(p["a"] in self.cells and p["b"] in self.cells, "orphan contrast")


if __name__ == "__main__":
    print(verify())
