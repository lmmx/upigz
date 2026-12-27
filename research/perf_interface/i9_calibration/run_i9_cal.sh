#!/usr/bin/env bash
# Preregistered i9-10900K calibration script (expanded grid, runtime unqualified).
#
# STATUS: PREPARED ONLY — NOT DISPATCHED, NOT QUEUED, NOT TAGGED.
# DO NOT RUN WHILE ANY FROZEN QUALIFICATION IS PENDING OR ACTIVE.
#
# --dry-run does not require perf, corpora or decoder binaries. It never enters the
# workstation path. All cell identities and both layouts come from grid.py.
set -euo pipefail
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
if [[ "${1:-}" == "--dry-run" ]]; then
  shift
  exec python3 "$HERE/collect_grid.py" --dry-run "$@"
fi

if [[ $# -ne 3 ]]; then
  echo "usage: $0 --dry-run [--out DIR] [--v5 FILE] | <corpora_dir> <out_parent_dir> <cfar_child_dir>" >&2
  exit 2
fi
CORPORA_DIR="$1"
OUT_PARENT="$2"
BIN_DIR="$3"
# Refuse unless perf counters are available
PARANOID="$(cat /proc/sys/kernel/perf_event_paranoid 2>/dev/null || echo 99)"
if [[ "$PARANOID" -gt 1 ]]; then
  echo "REFUSED: kernel.perf_event_paranoid=$PARANOID (>1); perf counters unavailable" >&2
  exit 1
fi
command -v perf >/dev/null || { echo "REFUSED: perf not on PATH" >&2; exit 1; }
command -v python3 >/dev/null || { echo "REFUSED: python3 not on PATH" >&2; exit 1; }

STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
DIR="${OUT_PARENT}/i9-cal-${STAMP}"
mkdir "$DIR"
exec > >(tee -a "$DIR/console.log") 2>&1

echo "# upigz CFAR i9-10900K calibration run: $STAMP"
echo "# NOT wired to Justfile or bench/workstation-queue.txt"
lscpu > "$DIR/lscpu.txt" || true
uname -a > "$DIR/uname.txt" || true
cat /proc/sys/kernel/perf_event_paranoid > "$DIR/perf_paranoid.txt" || true

REPO_ROOT="$(git rev-parse --show-toplevel)"
git rev-parse HEAD > "$DIR/commit.txt"

WD16="${CORPORA_DIR}/cg_wd-16.json.gz"
WD64="${CORPORA_DIR}/wd-64.json.gz"
WD256="${CORPORA_DIR}/wd-256.json.gz"
SRC="${CORPORA_DIR}/source.tar.gz"
BIN="${CORPORA_DIR}/binary.tar.gz"
for f in "$WD16" "$WD64" "$WD256" "$SRC" "$BIN" "$BIN_DIR/child_default" "$BIN_DIR/child_jcc32"; do
  [[ -f "$f" ]] || { echo "REFUSED: missing $f" >&2; exit 1; }
done

sha256sum "$WD16" "$WD64" "$WD256" "$SRC" "$BIN" > "$DIR/corpus_sha256.txt"
sha256sum "$BIN_DIR/child_default" "$BIN_DIR/child_jcc32" > "$DIR/binary_sha256.txt"

DISTILL_BIN="${REPO_ROOT}/research/perf_interface/distillate/target/release/upigz_distillate"
[[ -x "$DISTILL_BIN" ]] || { echo "REFUSED: build upigz_distillate --release first" >&2; exit 1; }

# 1a. Idle cache/DRAM/coherence/alloc/drop probe
"$DISTILL_BIN" probe 16,32,64,128,256,512,1024,2048,4096,16384,65536 9 64 1,2,4,10 > "$DIR/probe_idle.tsv"

# 1b. Independent Comet Lake-S core + TAGE/ITTAGE branch penalty probe (`br_prng50`, `ind_prng8`)
"$DISTILL_BIN" core-branch-probe --out "$DIR/core_branch_probe_i9.json"

# 2. Loaded L3 latency curve (k=1,2,4,6,8,10)
for K in 1 2 4 6 8 10; do
  LOADERS=()
  if [[ "$K" -gt 1 ]]; then
    for ((i=1; i<K; i++)); do
      taskset -c "$i" "$DISTILL_BIN" load 1536 6000 > "$DIR/loader_k${K}_${i}.tsv" &
      LOADERS+=($!)
    done
    sleep 0.3
  fi
  taskset -c 0 "$DISTILL_BIN" probe 2048,65536 5 1 1 > "$DIR/probe_l3_k${K}.tsv"
  for pid in "${LOADERS[@]:-}"; do
    [[ -n "$pid" ]] && wait "$pid" || true
  done
done

# 3. Exact v4 grid plus the v2 controls in their own namespace.
python3 "$HERE/collect_grid.py" --out "$DIR" --corpora "$CORPORA_DIR" --bin-dir "$BIN_DIR"

if [[ -f "${REPO_ROOT}/bench/bundle.sh" ]]; then
  bash "${REPO_ROOT}/bench/bundle.sh" "$DIR"
fi
echo "# done: $DIR"
