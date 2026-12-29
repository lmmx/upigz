#!/usr/bin/env bash
# Bare-metal i9-10900K qualification initial screen runner (ONE combined MAX_SECONDS cap).
#
# STATUS: TEMPLATE ONLY — NOT queued, NOT tagged, NOT dispatched.
# Do NOT run on a shared cloud VM and treat timings as acceptance evidence.
#
# Enforces strict separation:
#   - Track A: Fresh-Output Whole-Member (call-only and drop-included separately;
#              calloc_4k / madv_hugepage / map_hugetlb diagnostic)
#   - Track B: Streaming Bounded-Memory (cap = threads + 2, recycled buffers)
#
# Enforces:
#   - Fresh OUT_DIR (mkdir without -p; refuses to reuse an existing directory)
#   - ONE combined wall-clock budget (MAX_SECONDS=1800 default across ALL steps)
#   - Corpus-specific chunk sizes (CORPUS_CHUNKS default: wd-256:1024,wd-64:1024,binary:256,source:64)
#   - Pre-timing immutable digest pinning (corpus_manifest.json)
#   - Strict preflight, verify, analyzer completeness checks, and SHA256SUMS written ONLY on success

set -euo pipefail

: "${OUT_DIR:?set OUT_DIR to a fresh output directory}"
: "${CORPORA_DIR:?set CORPORA_DIR to the verified corpora directory}"
: "${BIN:?set BIN to the frozen qualification harness binary (upigz_qual)}"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/../.." && pwd)"
ROUNDS="${ROUNDS:-12}"          # round 0 warmup dropped -> 11 measured rounds
THREADS="${THREADS:-1,4,10,20}" # initial screen subset; full grid is 1,2,4,8,10,16,20
CORPUS_CHUNKS="${CORPUS_CHUNKS:-wd-256:1024,wd-64:1024,binary:256,source:64}"
ALLOC_MODES="${ALLOC_MODES:-calloc_4k,madv_hugepage,map_hugetlb}"
ALLOW_SKIP_HUGETLB="${ALLOW_SKIP_HUGETLB:-0}"
USE_PERF="${USE_PERF:-1}"
SKIP_TOOLS="${SKIP_TOOLS:-0}"
MAX_SECONDS="${MAX_SECONDS:-1800}" # ONE combined wall-clock cap (PERFORMANCE-POLICY.md §4a)
ARMS="${ARMS:-m3a_lin_composed,m3a_lin_composed_aa1,m3a_lin_composed_aa2,m1_lin_composed,m0_branchless_composed,m0_master}"

if [[ ! -x "${BIN}" ]]; then
  echo "ERROR: BIN='${BIN}' is not executable" >&2
  exit 2
fi
if (( ROUNDS < 3 )); then
  echo "ERROR: ROUNDS must be >= 3 (round 0 warmup + >= 2 measured rounds)" >&2
  exit 2
fi
if (( MAX_SECONDS <= 0 )); then
  echo "ERROR: MAX_SECONDS must be > 0" >&2
  exit 2
fi

# Require a strictly fresh OUT_DIR (never overwrite or mix previous runs).
mkdir "${OUT_DIR}"

START_EPOCH="$(date +%s)"
DEADLINE="$((START_EPOCH + MAX_SECONDS))"
MEASURED_ROUNDS="$((ROUNDS - 1))"

# Derive comma-separated expected corpus keys and required preflight keys from CORPUS_CHUNKS.
EXPECTED_CORPORA="$(python3 -c '
import sys
spec = sys.argv[1]
keys = [p.split(":", 1)[0].strip() for p in spec.split(",") if p.strip()]
print(",".join(keys))
' "${CORPUS_CHUNKS}")"

REQUIRE_KEYS="$(python3 -c '
import sys
m = {
    "wd-race": "wikidata-raw", "wikidata": "wikidata-raw",
    "zbmath": "zbmath-gz", "wd-256": "wd-256-gz",
    "wd-64": "wd-64-gz", "source": "source-gz", "binary": "binary-gz",
}
keys = [p.split(":", 1)[0].strip() for p in sys.argv[1].split(",") if p.strip()]
out = []
for k in keys:
    if k not in m:
        raise SystemExit(f"unknown corpus key in CORPUS_CHUNKS: {k}")
    out.append(m[k])
print(",".join(out))
' "${CORPUS_CHUNKS}")"

remaining_budget() {
  local now rem
  now="$(date +%s)"
  rem="$((DEADLINE - now))"
  if (( rem <= 0 )); then
    echo "ERROR: combined MAX_SECONDS=${MAX_SECONDS}s budget exhausted before step: $1" >&2
    exit 124
  fi
  echo "${rem}"
}

run_with_budget() {
  local label="$1"
  shift
  local rem
  rem="$(remaining_budget "${label}")"
  timeout "${rem}" "$@"
}

# Build optional flags for preflight and bench-fresh.
PREFLIGHT_ARGS=(
  --corpora-dir "${CORPORA_DIR}"
  --repo-root "${REPO_ROOT}"
  --require-keys "${REQUIRE_KEYS}"
  --corpus-chunks "${CORPUS_CHUNKS}"
  --alloc-modes "${ALLOC_MODES}"
  --pin-generated-out "${OUT_DIR}/corpus_manifest.json"
  --json-out "${OUT_DIR}/preflight.json"
)
BENCH_FRESH_EXTRA=()
if [[ "${ALLOW_SKIP_HUGETLB}" == "1" ]]; then
  PREFLIGHT_ARGS+=(--allow-skip-hugetlb)
  BENCH_FRESH_EXTRA+=(--allow-skip-hugetlb)
fi
if [[ "${SKIP_TOOLS}" == "1" ]]; then
  PREFLIGHT_ARGS+=(--skip-tools)
elif [[ "${USE_PERF}" == "0" ]]; then
  PREFLIGHT_ARGS+=(--no-require-perf)
fi

echo "[1/5] Pre-flight check + pre-timing digest pinning (read-only on repo/host)"
run_with_budget "preflight" python3 "${SCRIPT_DIR}/preflight.py" "${PREFLIGHT_ARGS[@]}"

# Compute exact expected alloc modes (excluding map_hugetlb ONLY if preflight explicitly recorded SKIPPED_UNPROVISIONED).
EXPECTED_FRESH_ALLOC_MODES="$(python3 -c '
import json, sys
rep = json.load(open(sys.argv[1]))
ok_modes = [k for k, v in rep.get("alloc_modes", {}).items() if v == "OK"]
print(",".join(ok_modes))
' "${OUT_DIR}/preflight.json")"

if [[ -z "${EXPECTED_FRESH_ALLOC_MODES}" ]]; then
  echo "ERROR: no runnable alloc_modes in preflight.json" >&2
  exit 2
fi

# Record run metadata (including explicit USE_PERF=0 / ALLOW_SKIP_HUGETLB state).
python3 -c '
import json, sys
from datetime import datetime, timezone
meta = {
    "started_at_utc": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
    "max_seconds_combined": int(sys.argv[1]),
    "rounds_total": int(sys.argv[2]),
    "rounds_measured": int(sys.argv[3]),
    "threads": sys.argv[4],
    "corpus_chunks": sys.argv[5],
    "alloc_modes_requested": sys.argv[6],
    "alloc_modes_active": sys.argv[7],
    "allow_skip_hugetlb": sys.argv[8] == "1",
    "use_perf": sys.argv[9] == "1",
    "skip_tools": sys.argv[10] == "1",
    "arms": sys.argv[11],
}
open(sys.argv[12], "w").write(json.dumps(meta, indent=2) + "\n")
' "${MAX_SECONDS}" "${ROUNDS}" "${MEASURED_ROUNDS}" "${THREADS}" "${CORPUS_CHUNKS}" \
  "${ALLOC_MODES}" "${EXPECTED_FRESH_ALLOC_MODES}" "${ALLOW_SKIP_HUGETLB}" "${USE_PERF}" \
  "${SKIP_TOOLS}" "${ARMS}" "${OUT_DIR}/screen_meta.json"

echo "[2/5] Correctness gate (545 adversarial + manifest corpus SHA-256 verification)"
run_with_budget "verify" "${BIN}" verify \
  --corpora-dir "${CORPORA_DIR}" \
  --manifest "${OUT_DIR}/corpus_manifest.json" \
  > "${OUT_DIR}/verify.txt" 2>&1

echo "[3/5] Track B: Streaming bounded-memory screen (cap = threads + 2)"
if [[ "${USE_PERF}" == "1" ]]; then
  run_with_budget "track_b_stream" perf stat -d -e \
    cycles,instructions,cache-misses,dTLB-load-misses,page-faults \
    -o "${OUT_DIR}/perf_track_b.txt" -- \
    "${BIN}" bench-stream \
      --corpora-dir "${CORPORA_DIR}" \
      --manifest "${OUT_DIR}/corpus_manifest.json" \
      --corpus-chunks "${CORPUS_CHUNKS}" \
      --threads "${THREADS}" \
      --rounds "${ROUNDS}" \
      --arms "${ARMS}" \
      --csv "${OUT_DIR}/track_b_stream.csv"
else
  echo "USE_PERF=0 (non-PMU dry run)" > "${OUT_DIR}/perf_track_b.txt"
  run_with_budget "track_b_stream" "${BIN}" bench-stream \
    --corpora-dir "${CORPORA_DIR}" \
    --manifest "${OUT_DIR}/corpus_manifest.json" \
    --corpus-chunks "${CORPUS_CHUNKS}" \
    --threads "${THREADS}" \
    --rounds "${ROUNDS}" \
    --arms "${ARMS}" \
    --csv "${OUT_DIR}/track_b_stream.csv"
fi

echo "[4/5] Track A: Fresh-output whole-member screen (call-only & drop-inc separate; ${EXPECTED_FRESH_ALLOC_MODES})"
if [[ "${USE_PERF}" == "1" ]]; then
  run_with_budget "track_a_fresh" perf stat -d -e \
    cycles,instructions,cache-misses,dTLB-load-misses,page-faults \
    -o "${OUT_DIR}/perf_track_a.txt" -- \
    "${BIN}" bench-fresh \
      --corpora-dir "${CORPORA_DIR}" \
      --manifest "${OUT_DIR}/corpus_manifest.json" \
      --corpus-chunks "${CORPUS_CHUNKS}" \
      --threads "${THREADS}" \
      --alloc-modes "${ALLOC_MODES}" \
      --rounds "${ROUNDS}" \
      --arms "${ARMS}" \
      "${BENCH_FRESH_EXTRA[@]}" \
      --csv "${OUT_DIR}/track_a_fresh.csv"
else
  echo "USE_PERF=0 (non-PMU dry run)" > "${OUT_DIR}/perf_track_a.txt"
  run_with_budget "track_a_fresh" "${BIN}" bench-fresh \
    --corpora-dir "${CORPORA_DIR}" \
    --manifest "${OUT_DIR}/corpus_manifest.json" \
    --corpus-chunks "${CORPUS_CHUNKS}" \
    --threads "${THREADS}" \
    --alloc-modes "${ALLOC_MODES}" \
    --rounds "${ROUNDS}" \
    --arms "${ARMS}" \
    "${BENCH_FRESH_EXTRA[@]}" \
    --csv "${OUT_DIR}/track_a_fresh.csv"
fi

echo "[5/5] Strict statistical summaries + SHA-256 digest manifest"
set +e
run_with_budget "analyze_track_b" python3 "${SCRIPT_DIR}/analyze_qual.py" \
  "${OUT_DIR}/track_b_stream.csv" \
  --candidate m3a_lin_composed \
  --control m0_branchless_composed \
  --aa-a m3a_lin_composed_aa1 \
  --aa-b m3a_lin_composed_aa2 \
  --expected-track stream \
  --expected-corpora "${EXPECTED_CORPORA}" \
  --expected-threads "${THREADS}" \
  --expected-rounds "${MEASURED_ROUNDS}" \
  --expected-arms "${ARMS}" \
  --expected-alloc-modes "stream_bounded" \
  --json-out "${OUT_DIR}/summary_track_b.json"
RC_B=$?

run_with_budget "analyze_track_a" python3 "${SCRIPT_DIR}/analyze_qual.py" \
  "${OUT_DIR}/track_a_fresh.csv" \
  --candidate m3a_lin_composed \
  --control m0_branchless_composed \
  --aa-a m3a_lin_composed_aa1 \
  --aa-b m3a_lin_composed_aa2 \
  --expected-track fresh \
  --expected-corpora "${EXPECTED_CORPORA}" \
  --expected-threads "${THREADS}" \
  --expected-rounds "${MEASURED_ROUNDS}" \
  --expected-arms "${ARMS}" \
  --expected-alloc-modes "${EXPECTED_FRESH_ALLOC_MODES}" \
  --json-out "${OUT_DIR}/summary_track_a.json"
RC_A=$?
set -e

# Refuse to write SHA256SUMS on ANY structural/integrity failure (only allow sealing
# when both summaries exist with zero structural errors — e.g. statistical A/A verdict).
python3 -c '
import json, sys
structural = {
    "INVALID_MISSING_CELLS",
    "INVALID_MIXED_TRACKS",
    "INVALID_TRACK",
    "INVALID_TRACK_MISMATCH",
    "INVALID_FAILED_OR_NON_EXACT",
    "INVALID_ALLOC_MODE",
    "INVALID_MADVISE_FAILURE",
}
for p in sys.argv[1:]:
    d = json.load(open(p))
    ov = d.get("overall")
    errs = d.get("errors")
    if errs or ov in structural:
        print("ERROR: structural failure in", p, "overall=", ov, "errors=", errs, file=sys.stderr)
        sys.exit(1)
' "${OUT_DIR}/summary_track_b.json" "${OUT_DIR}/summary_track_a.json"

(cd "${OUT_DIR}" && sha256sum ./*.json ./*.csv ./*.txt > SHA256SUMS)
echo "Immutable digests written to ${OUT_DIR}/SHA256SUMS"

if (( RC_B != 0 || RC_A != 0 )); then
  echo "WARNING: run complete and sealed, but analyzer returned non-zero statistical verdict (track_b_rc=${RC_B}, track_a_rc=${RC_A})" >&2
  exit 2
fi
echo "Screen complete (VALID)."
