#!/usr/bin/env bash
# Bare-metal i9-10900K qualification initial screen runner (<= 30 minutes).
#
# STATUS: TEMPLATE ONLY — NOT queued, NOT tagged, NOT dispatched.
# Do NOT run on a shared cloud VM and treat timings as acceptance evidence.
#
# Enforces strict separation:
#   - Track A: Fresh-Output Whole-Member (call-only and drop-included separately;
#              plus 4K calloc vs MADV_HUGEPAGE vs pre-reserved MAP_HUGETLB diagnostic)
#   - Track B: Streaming Bounded-Memory (cap = threads + 2, recycled buffers)
#
# Usage (by Louis on bare-metal i9-10900K once mibz2 frees capacity):
#   OUT_DIR=/path/to/out CORPORA_DIR=/path/to/corpora BIN=/path/to/upigz_qual \
#     bash research/qualification/run_screen.sh

set -euo pipefail

: "${OUT_DIR:?set OUT_DIR to a fresh output directory}"
: "${CORPORA_DIR:?set CORPORA_DIR to the verified corpora directory}"
: "${BIN:?set BIN to the frozen qualification harness binary}"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/../.." && pwd)"
ROUNDS="${ROUNDS:-12}"          # round 0 warmup dropped -> 11 timed rounds
THREADS="${THREADS:-1,4,10,20}" # initial screen subset; full grid is 1,2,4,8,10,16,20
CHUNK_KIB="${CHUNK_KIB:-1024}"
MAX_SECONDS="${MAX_SECONDS:-1800}" # PERFORMANCE-POLICY.md §4a 30-min initial screen cap

mkdir -p "${OUT_DIR}"

echo "[1/5] Pre-flight check (read-only)"
python3 "${SCRIPT_DIR}/preflight.py" \
  --corpora-dir "${CORPORA_DIR}" \
  --repo-root "${REPO_ROOT}" \
  --require-keys "wd-256-gz,wd-64-gz,source-gz,binary-gz" \
  --json-out "${OUT_DIR}/preflight.json"

echo "[2/5] Correctness gate (545 adversarial + corpus byte-exactness)"
"${BIN}" verify "${CORPORA_DIR}" > "${OUT_DIR}/verify.txt" 2>&1

echo "[3/5] Track B: Streaming bounded-memory screen (cap = threads + 2)"
timeout "${MAX_SECONDS}" perf stat -d -e \
  cycles,instructions,cache-misses,dTLB-load-misses,page-faults \
  -o "${OUT_DIR}/perf_track_b.txt" -- \
  "${BIN}" bench-stream \
    --corpora-dir "${CORPORA_DIR}" \
    --threads "${THREADS}" \
    --chunk-kib "${CHUNK_KIB}" \
    --rounds "${ROUNDS}" \
    --csv "${OUT_DIR}/track_b_stream.csv"

echo "[4/5] Track A: Fresh-output whole-member screen (call-only & drop-inc separate; 4K/THP/HugeTLB)"
timeout "${MAX_SECONDS}" perf stat -d -e \
  cycles,instructions,cache-misses,dTLB-load-misses,page-faults \
  -o "${OUT_DIR}/perf_track_a.txt" -- \
  "${BIN}" bench-fresh \
    --corpora-dir "${CORPORA_DIR}" \
    --threads "${THREADS}" \
    --chunk-kib "${CHUNK_KIB}" \
    --alloc-modes "calloc_4k,madv_hugepage,map_hugetlb" \
    --rounds "${ROUNDS}" \
    --csv "${OUT_DIR}/track_a_fresh.csv"

echo "[5/5] Statistical summary + SHA-256 digest manifest"
python3 "${SCRIPT_DIR}/analyze_qual.py" \
  "${OUT_DIR}/track_b_stream.csv" \
  --candidate m3a_lin_composed \
  --control m0_branchless_composed \
  --aa-a m3a_lin_composed_aa1 \
  --aa-b m3a_lin_composed_aa2 \
  --json-out "${OUT_DIR}/summary_track_b.json"

python3 "${SCRIPT_DIR}/analyze_qual.py" \
  "${OUT_DIR}/track_a_fresh.csv" \
  --candidate m3a_lin_composed \
  --control m0_branchless_composed \
  --aa-a m3a_lin_composed_aa1 \
  --aa-b m3a_lin_composed_aa2 \
  --json-out "${OUT_DIR}/summary_track_a.json"

(cd "${OUT_DIR}" && sha256sum ./*.json ./*.csv ./*.txt > SHA256SUMS)
echo "Screen complete. Immutable digests written to ${OUT_DIR}/SHA256SUMS"
