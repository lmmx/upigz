#!/usr/bin/env bash
# Preregistered minimal i9-10900K calibration script (<10 min single unattended run).
#
# STATUS: PREPARED ONLY — NOT DISPATCHED, NOT QUEUED, NOT TAGGED.
# DO NOT RUN WHILE FROZEN W3 QUALIFICATION (PR #24) IS PENDING/ACTIVE.
#
# Measures the 7 physical hardware parameters required to calibrate the CFAR
# performance interface on i9-10900K, in both `default` and `jcc32` builds:
#   1. freq_ghz(t) & active-core throttling
#   2. L1/L2/L3/DRAM idle pointer-chase curve (upigz_distillate probe)
#   3. Loaded L3 latency curve (k in 1,2,4,6,8,10 with 8-lane 1.5 MiB loaders)
#   4. Cross-core 64B cache-line coherence handoff ping-pong
#   5. 4 KiB anonymous first-touch & munmap/drop cost (t in 1,2,4,10)
#   6. Hardware perf counters (cycles, instructions, LLC ref/miss, br_misses)
#      for master, W3 m3a_lin_composed, and W5 w5_candidate (default + jcc32)
#   7. dram_exposed calibration via multi-worker warm pool delta (t=1,6,7,10)
set -euo pipefail

if [[ $# -lt 2 ]]; then
  echo "usage: $0 <corpora_dir> <out_parent_dir>" >&2
  exit 2
fi
CORPORA_DIR="$1"
OUT_PARENT="$2"

# Refuse unless perf counters are available
PARANOID="$(cat /proc/sys/kernel/perf_event_paranoid 2>/dev/null || echo 99)"
if [[ "$PARANOID" -gt 1 ]]; then
  echo "REFUSED: kernel.perf_event_paranoid=$PARANOID (>1); perf counters unavailable" >&2
  exit 1
fi
command -v perf >/dev/null || { echo "REFUSED: perf not on PATH" >&2; exit 1; }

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
[[ -f "$WD16" && -f "$WD64" ]] || { echo "REFUSED: missing cg_wd-16.json.gz or wd-64.json.gz in $CORPORA_DIR" >&2; exit 1; }

sha256sum "$WD16" "$WD64" > "$DIR/corpus_sha256.txt"

DISTILL_BIN="${REPO_ROOT}/research/perf_interface/distillate/target/release/upigz_distillate"
[[ -x "$DISTILL_BIN" ]] || { echo "REFUSED: build upigz_distillate --release first" >&2; exit 1; }

# 1. Idle cache/DRAM/coherence/alloc/drop probe
"$DISTILL_BIN" probe 16,32,64,128,256,512,1024,2048,4096,16384,65536 9 64 1,2,4,10 > "$DIR/probe_idle.tsv"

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

# 3. Default + jcc32 perf stat cells (requires pre-built ref binaries via env vars)
EVENTS="cycles,instructions,branches,branch-misses,LONGEST_LAT_CACHE.REFERENCE,LONGEST_LAT_CACHE.MISS,MEM_LOAD_RETIRED.L3_MISS"
run_perf() {
  local label="$1"
  shift
  perf stat -x, -e "$EVENTS" -r 3 -o "$DIR/perf_${label}.csv" -- "$@" >/dev/null
}

for VARIANT in default jcc32; do
  W3_VAR="W3_BIN_${VARIANT}"
  W5_VAR="W5_BIN_${VARIANT}"
  M_VAR="MASTER_BIN_${VARIANT}"
  if [[ -n "${!M_VAR:-}" && -x "${!M_VAR}" ]]; then
    run_perf "master_fast_u8_t1_${VARIANT}" "${!M_VAR}" zcat "$WD64" 1 1024
  fi
  if [[ -n "${!W3_VAR:-}" && -x "${!W3_VAR}" ]]; then
    for T in 1 4 6 7 10 20; do
      run_perf "w3_m3a_stream_t${T}_${VARIANT}" "${!W3_VAR}" cg stream m3a_lin_composed "$WD64" 1048576 "$T"
    done
    run_perf "w3_m3a_fresh_t10_${VARIANT}" "${!W3_VAR}" cg fresh m3a_lin_composed "$WD64" 1048576 10
  fi
  if [[ -n "${!W5_VAR:-}" && -x "${!W5_VAR}" ]]; then
    # Control: strongest matched W3 1T direct baseline inside cc8d2643
    run_perf "w3_fast_bce_direct_stream_t1_${VARIANT}" "${!W5_VAR}" cg stream w3_fast_bce_direct "$WD64" 1048576 1
    # Selected W5 dispatch paths (t=1 direct_1t, t=2 split_direct_2t, t>=4 highthread)
    for T in 1 2 4 6 7 10 20; do
      run_perf "w5_cand_stream_t${T}_${VARIANT}" "${!W5_VAR}" cg stream w5_candidate "$WD64" 1048576 "$T"
    done
    run_perf "w5_cand_fresh_t1_${VARIANT}" "${!W5_VAR}" cg fresh w5_candidate "$WD64" 1048576 1
    run_perf "w5_cand_fresh_t2_${VARIANT}" "${!W5_VAR}" cg fresh w5_candidate "$WD64" 1048576 2
    # Selected fresh t=10 retains W3 m3a_lin_composed; explicit ablation measures w5_highthread fresh
    run_perf "w5_cand_fresh_t10_${VARIANT}" "${!W5_VAR}" cg fresh w5_candidate "$WD64" 1048576 10
    run_perf "w5_ht_fresh_ablation_t10_${VARIANT}" "${!W5_VAR}" cg fresh w5_highthread "$WD64" 1048576 10
  fi
done

if [[ -f "${REPO_ROOT}/bench/bundle.sh" ]]; then
  bash "${REPO_ROOT}/bench/bundle.sh" "$DIR"
fi
echo "# done: $DIR"
