"""The runner, synthetic replay and scorer share this one mapping to frozen cells."""
from __future__ import annotations

import hashlib
import json
import re
from dataclasses import dataclass
from pathlib import Path

HERE = Path(__file__).resolve().parent
FROZEN = {
    "v2": HERE / "predictions_frozen.json",
    "v3": HERE / "predictions_frozen_v3.json",
    "v4": HERE / "predictions_frozen_v4_contrasts.json",
}
GATES = HERE / "rank_abstention_gates_frozen.json"
LAYOUTS = ("default", "jcc32")
BOUNDARIES = ("streaming", "fresh_4k_call", "fresh_4k_drop", "fresh_thp_call", "fresh_thp_drop")
# Physical W3 archive filenames and uncompressed sizes are pinned independently of the forecasts.
CORPORA = {
    name.removeprefix("w3_"): item
    for name, item in json.loads((HERE.parent / "corpus_split.json").read_text())["corpora"].items()
    if name in ("w3_source", "w3_binary", "wd-64", "wd-256")
}
DECODERS = {
    "m3a_lin_composed": "w3_m3a_lin_composed",
    "m0_branchless_composed": "w3_m0_branchless_composed",
    "w3_fast_bce_direct": "w3_fast_bce_direct",
    "direct_1t": "w5_direct_1t",
    "split_direct_2t": "w5_split_direct_2t",
    "highthread": "w5_highthread",
    "w6_stream_ht": "w6_retained",
    "w6_fresh_w3_swar": "w6_retained",
    "fast_u8": "master_fast_u8",
}


def key_for(row: dict) -> str:
    """v3 has no cell field. Preserve its historical fallback, including the cb prefix."""
    if "cell" in row:
        key = row["cell"]
    else:
        key = (f"{row['label']}_{row['corpus']}_cb{row['chunk_kib']}k"
               f"_t{row['threads']}_{row['boundary']}")
    if not isinstance(key, str) or not re.fullmatch(r"[A-Za-z0-9_-]+", key):
        raise ValueError(f"unsafe cell name {key!r}")
    return key


def index_cells(frozen: dict) -> dict[str, dict]:
    out = {}
    for row in frozen["cells"]:
        key = key_for(row)
        if key in out:
            raise ValueError(f"duplicate frozen cell {key}")
        out[key] = row
    if frozen.get("n_cells", len(out)) != len(out):
        raise ValueError("incorrect frozen cell count")
    return out


def validate_contrasts(frozen: dict, gates: dict | None, idx: dict) -> list[dict]:
    pairs = frozen.get("contrasts", [])
    if gates and "contrasts" in gates:
        if pairs and pairs != gates["contrasts"]:
            raise ValueError("contrasts disagree with gates")
        pairs = gates["contrasts"]
    if frozen.get("n_contrasts", len(pairs)) != len(pairs):
        raise ValueError("incorrect frozen contrast count")
    seen = set()
    for pair in pairs:
        name = pair["id"]
        if name in seen or pair["cell_a"] == pair["cell_b"]:
            raise ValueError(f"duplicate or degenerate contrast {name}")
        seen.add(name)
        for side in ("a", "b"):
            row = idx[pair["cell_" + side]]
            if any(k in row and k in pair and row[k] != pair[k] for k in ("corpus", "boundary")):
                raise ValueError(f"mismatched contrast {name}")
        if pair["verdict"] not in ("PREDICT_A_FASTER", "PREDICT_B_FASTER", "PREDICT_ABSTAIN"):
            raise ValueError(f"unknown verdict {name}")
        if "ratio_low" in pair or "ratio_high" in pair:
            lo, mid, hi = (pair["ratio_" + b] for b in ("low", "central", "high"))
            if not 0 < lo <= mid <= hi < float("inf"):
                raise ValueError(f"invalid interval {name}")
            expected = ("PREDICT_A_FASTER" if lo > 1 else
                        "PREDICT_B_FASTER" if hi < 1 else "PREDICT_ABSTAIN")
            if expected != pair["verdict"]:
                raise ValueError(f"inconsistent abstention {name}")
    return pairs


@dataclass(frozen=True)
class Run:
    """One process per layout. A fresh result can have two frozen boundaries."""

    corpus: str
    chunk_bytes: int
    threads: int
    backing: str
    decoder: str
    layout: str

    def identity(self) -> dict:
        return {
            "corpus": self.corpus,
            "chunk_bytes": self.chunk_bytes,
            "threads": self.threads,
            "backing": self.backing,
            "decoder": self.decoder,
            "layout": self.layout,
            "raw_bytes": CORPORA[self.corpus]["raw_bytes"],
        }

    def argv(self, binary: Path, corpus_dir: Path) -> list[str]:
        return [
            str(binary), self.decoder, self.backing, str(self.threads), str(self.chunk_bytes),
            str(corpus_dir / CORPORA[self.corpus]["filename"]), str(CORPORA[self.corpus]["raw_bytes"]),
        ]


def boundary(row: dict) -> str:
    return row.get("boundary", "fresh_4k_call" if row.get("mode") == "fresh" else "streaming")


def plan(frozen: dict) -> dict[Run, list[tuple[str, str]]]:
    runs = {}
    for key, row in index_cells(frozen).items():
        b = boundary(row)
        c = row["corpus"]
        n = CORPORA[c]["raw_bytes"]
        if b not in BOUNDARIES or row.get("raw_bytes", n) != n:
            raise ValueError(f"invalid size or boundary for {key}")
        if b == "streaming":
            backing = "stream"
        elif b.startswith("fresh_4k"):
            backing = "calloc_4k"
        else:
            backing = "madv_hugepage"
        if row.get("mode", "stream" if backing == "stream" else "fresh") != (
            "stream" if backing == "stream" else "fresh"
        ):
            raise ValueError(f"mode disagrees with boundary for {key}")
        decoder = DECODERS[row["arm"]]
        # v2 records the resolved path (including W3 fresh retention) but tests the dispatcher.
        if key.startswith("w5_cand_"):
            decoder = "w5_candidate"
        for layout in LAYOUTS:
            run = Run(c, row.get("chunk_kib", 1024) * 1024, row["threads"], backing, decoder, layout)
            if min(run.chunk_bytes, run.threads) <= 0:
                raise ValueError(f"invalid geometry for {key}")
            runs.setdefault(run, []).append((key, b))
    return runs


def fingerprint(frozen: dict) -> str:
    content = json.dumps(frozen, sort_keys=True, separators=(",", ":"), allow_nan=False)
    return hashlib.sha256(content.encode()).hexdigest()
