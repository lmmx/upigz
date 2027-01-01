#!/bin/bash
set -euo pipefail
: "${LAB:?absolute scratch directory}"
R=research/fresh
# Deterministic stored and dynamic blocks with a large decoded size, including
# boundaries inside huge pages. Write the gzip in Python for a second encoder.
python3 - "$LAB" <<'PY'
import gzip, random, sys
from pathlib import Path
lab=Path(sys.argv[1])
rng=random.Random(731)
parts=[rng.randbytes(1500) for _ in range(7)]
raw=b''.join(parts[i%7]+rng.randbytes(500) for i in range(6295))+b'!'
(lab/'own.raw').write_bytes(raw)
(lab/'own.gz').write_bytes(gzip.compress(raw,compresslevel=6,mtime=0))
PY
for bin in "$@"; do
    lib="$LAB/$bin-D/release"
    rustc --edition=2021 -O -C target-cpu=x86-64-v3 -L "dependency=$lib/deps" --extern "upigz=$lib/libupigz.rlib" "$R/ownership.rs" -o "$LAB/$bin-own"
    "$LAB/$bin-own" "$LAB/own.gz" "$LAB/own.raw" >"$R/data/$bin-own.txt"
    cmp "$R/data/base-own.txt" "$R/data/$bin-own.txt"
done
