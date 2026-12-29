"""Real decodes for `just bench-i9-decoder-study` with no timing kept, through the frozen study's own
functions: its exact checks and its damage probes. `local` is the dry run's (1 and 4 CPUs, all three files).
`i9` is the check before the attempt (1, 10 and 20 CPUs, heldout-docs only for the exact checks).
    python3 bench/decoder_study_dry.py local|i9 STUDY_DIR OUT_DIR
"""

import sys
from pathlib import Path

profile = sys.argv[1]
study_dir, out = Path(sys.argv[2]).resolve(), Path(sys.argv[3]).resolve()
sys.path.insert(0, str(study_dir))

import adapters  # noqa: E402
import host  # noqa: E402
import study  # noqa: E402

study.freeze_check()
cpus = host.host(profile)["cpus"]
host.receipt()
exact = 0
for cell in adapters.exact_cells(profile):
    if profile == "i9" and cell["corpus"] != "heldout-docs":
        continue
    study.validate_row(cell, adapters.run_one(cell, cpus, True), True)
    exact += 1
probes = sum(1 for _ in adapters.negatives(profile, cpus, out, lambda: {}))
line = f"{exact} exact checks and {probes} damage probes passed; no timing kept"
(out / "dry.txt").write_text(line + "\n")
print(line)
