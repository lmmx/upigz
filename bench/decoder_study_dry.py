"""The dry check of `just bench-i9-decoder-study 1`: the frozen study's own exact checks and damage
probes on its 1 and 4 CPU cells, through its own functions. It writes counts, never a timing.
    python3 bench/decoder_study_dry.py STUDY_DIR OUT_DIR
"""

import sys
from pathlib import Path

study_dir, out = Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve()
sys.path.insert(0, str(study_dir))

import adapters  # noqa: E402
import host  # noqa: E402
import study  # noqa: E402

study.freeze_check()
cpus = host.host("local")["cpus"]
host.receipt()
exact = 0
for cell in adapters.exact_cells("local"):
    study.validate_row(cell, adapters.run_one(cell, cpus, True), True)
    exact += 1
probes = sum(1 for _ in adapters.negatives("local", cpus, out, lambda: {}))
line = f"{exact} exact checks and {probes} damage probes passed; no timing kept"
(out / "dry.txt").write_text(line + "\n")
print(line)
