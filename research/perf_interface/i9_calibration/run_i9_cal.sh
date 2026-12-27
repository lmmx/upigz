#!/usr/bin/env bash
# Preregistered minimal i9-10900K calibration script (<15 min single unattended run).
#
# STATUS: PREPARED ONLY — NOT DISPATCHED, NOT QUEUED, NOT TAGGED.
# DO NOT RUN WHILE ANY FROZEN QUALIFICATION IS PENDING OR ACTIVE.
#
# CP11 fixes:
#   - Includes `duration_time` in PMU event list (no aggregate cycles/GHz fallback!).
#   - Saves command stdout to `$DIR/stdout_${label}.txt` instead of `/dev/null`.
#   - Records ACTUAL call/drop wall times in `$DIR/wall_${label}.json` (`call_wall_s`,
#     `drop_wall_s`, `drop_inc_wall_s`, `raw_bytes`, `threads`, `chunk_bytes`, `boundary`).
#   - Adds Step 1b (`core-branch-probe`) to recalibrate Comet Lake-S i9 TAGE/ITTAGE
#     branch mispredict penalties independently on physical hardware.
#   - Adds mixed contrast cells: `source` (64 KiB), `binary` (256 KiB), `wd-64` (1 MiB & 256 KiB),
#     and `wd-256` (1 MiB, when present), plus `W6_BIN_${VARIANT}` when provided.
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
[[ -f "$WD16" && -f "$WD64" ]] || { echo "REFUSED: missing cg_wd-16.json.gz or wd-64.json.gz in $CORPORA_DIR" >&2; exit 1; }

SHA_FILES=("$WD16" "$WD64")
[[ -f "$WD256" ]] && SHA_FILES+=("$WD256")
[[ -f "$SRC" ]] && SHA_FILES+=("$SRC")
[[ -f "$BIN" ]] && SHA_FILES+=("$BIN")
sha256sum "${SHA_FILES[@]}" > "$DIR/corpus_sha256.txt"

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

# 3. Default + jcc32 perf stat cells WITH actual call/drop wall timing (`wall_${label}.json`)
EVENTS="duration_time,cycles,instructions,branches,branch-misses,LONGEST_LAT_CACHE.REFERENCE,LONGEST_LAT_CACHE.MISS,MEM_LOAD_RETIRED.L3_MISS"

run_perf_timed() {
  local label="$1"
  local boundary="$2"
  local raw_bytes="$3"
  local chunk_bytes="$4"
  local threads="$5"
  local is_w6_stats="$6"
  shift 6

  local stdout_file="$DIR/stdout_${label}.txt"
  local perf_file="$DIR/perf_${label}.csv"
  local wall_file="$DIR/wall_${label}.json"

  # 1) Measure PMU counters (save stdout, never discard!)
  perf stat -x, -e "$EVENTS" -r 3 -o "$perf_file" -- "$@" > "$stdout_file"

  # 2) Measure actual wall time (never derived from cycles/GHz!)
  python3 - "$wall_file" "$stdout_file" "$boundary" "$raw_bytes" "$chunk_bytes" "$threads" "$is_w6_stats" "$@" <<'PY'
import json, re, statistics, subprocess, sys, time
from pathlib import Path

wall_file, stdout_file, boundary, raw_b, cb, threads, is_w6_stats = sys.argv[1:8]
cmd = sys.argv[8:]
txt = Path(stdout_file).read_text(errors="replace")
m_call = re.search(r"\bcall_us=(\d+)\b", txt)
m_drop = re.search(r"\bdrop_us=(\d+)\b", txt)
if is_w6_stats == "1" and m_call:
    call_s = int(m_call.group(1)) / 1e6
    drop_s = int(m_drop.group(1)) / 1e6 if m_drop else 0.0
    source = "binary_stats_call_drop_us"
else:
    # Subtract paired `cg none` setup/read baseline if command is a `cg <mode>` call
    none_cmd = None
    if len(cmd) >= 4 and cmd[1] == "cg" and cmd[2] in ("stream", "fresh"):
        none_cmd = list(cmd)
        none_cmd[2] = "none"
    def med_ns(c, reps=3):
        vals = []
        for _ in range(reps):
            t0 = time.perf_counter_ns()
            subprocess.run(c, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True)
            vals.append(time.perf_counter_ns() - t0)
        return statistics.median(vals)
    total_ns = med_ns(cmd, 3)
    base_ns = med_ns(none_cmd, 3) if none_cmd else 0.0
    call_s = max(1e-6, (total_ns - base_ns) / 1e9)
    drop_s = 0.0 if boundary == "streaming" else None
    source = "perf_counter_ns_minus_cg_none" if none_cmd else "perf_counter_ns_process_wall"

payload = {
    "boundary": boundary,
    "raw_bytes": int(raw_b),
    "chunk_bytes": int(cb),
    "threads": int(threads),
    "call_wall_s": round(call_s, 6),
    "drop_wall_s": round(drop_s, 6) if drop_s is not None else None,
    "drop_inc_wall_s": round(call_s + drop_s, 6) if drop_s is not None else None,
    "source": source,
}
Path(wall_file).write_text(json.dumps(payload, indent=2) + "\n")
PY
}

for VARIANT in default jcc32; do
  W3_VAR="W3_BIN_${VARIANT}"
  W5_VAR="W5_BIN_${VARIANT}"
  W6_VAR="W6_BIN_${VARIANT}"
  M_VAR="MASTER_BIN_${VARIANT}"

  if [[ -n "${!M_VAR:-}" && -x "${!M_VAR}" ]]; then
    run_perf_timed "master_fast_u8_t1_${VARIANT}" "streaming" 67098931 1048576 1 0 "${!M_VAR}" zcat "$WD64" 1 1024
  fi

  if [[ -n "${!W3_VAR:-}" && -x "${!W3_VAR}" ]]; then
    for T in 1 4 6 7 10 20; do
      run_perf_timed "w3_m3a_stream_t${T}_${VARIANT}" "streaming" 67098931 1048576 "$T" 0 "${!W3_VAR}" cg stream m3a_lin_composed "$WD64" 1048576 "$T"
    done
    run_perf_timed "w3_m3a_fresh_t10_${VARIANT}" "fresh_4k_call" 67098931 1048576 10 0 "${!W3_VAR}" cg fresh m3a_lin_composed "$WD64" 1048576 10
    # Mixed contrasts: wd-64/256K, source/64K, binary/256K, wd-256/1M
    for T in 4 10 20; do
      run_perf_timed "w3_m3a_stream_wd64_256k_t${T}_${VARIANT}" "streaming" 67098931 262144 "$T" 0 "${!W3_VAR}" cg stream m3a_lin_composed "$WD64" 262144 "$T"
    done
    if [[ -f "$SRC" ]]; then
      for T in 1 4 10 20; do
        run_perf_timed "w3_m3a_stream_source_64k_t${T}_${VARIANT}" "streaming" 1423360 65536 "$T" 0 "${!W3_VAR}" cg stream m3a_lin_composed "$SRC" 65536 "$T"
      done
    fi
    if [[ -f "$BIN" ]]; then
      for T in 1 4 10 20; do
        run_perf_timed "w3_m3a_stream_binary_256k_t${T}_${VARIANT}" "streaming" 17428480 262144 "$T" 0 "${!W3_VAR}" cg stream m3a_lin_composed "$BIN" 262144 "$T"
      done
    fi
    if [[ -f "$WD256" ]]; then
      for T in 4 10 20; do
        run_perf_timed "w3_m3a_stream_wd256_1m_t${T}_${VARIANT}" "streaming" 268385295 1048576 "$T" 0 "${!W3_VAR}" cg stream m3a_lin_composed "$WD256" 1048576 "$T"
        run_perf_timed "w3_m3a_stream_wd256_256k_t${T}_${VARIANT}" "streaming" 268385295 262144 "$T" 0 "${!W3_VAR}" cg stream m3a_lin_composed "$WD256" 262144 "$T"
      done
    fi
  fi

  if [[ -n "${!W5_VAR:-}" && -x "${!W5_VAR}" ]]; then
    run_perf_timed "w3_fast_bce_direct_stream_t1_${VARIANT}" "streaming" 67098931 1048576 1 0 "${!W5_VAR}" cg stream w3_fast_bce_direct "$WD64" 1048576 1
    for T in 1 2 4 6 7 10 20; do
      run_perf_timed "w5_cand_stream_t${T}_${VARIANT}" "streaming" 67098931 1048576 "$T" 0 "${!W5_VAR}" cg stream w5_candidate "$WD64" 1048576 "$T"
    done
    run_perf_timed "w5_cand_fresh_t1_${VARIANT}" "fresh_4k_call" 67098931 1048576 1 0 "${!W5_VAR}" cg fresh w5_candidate "$WD64" 1048576 1
    run_perf_timed "w5_cand_fresh_t2_${VARIANT}" "fresh_4k_call" 67098931 1048576 2 0 "${!W5_VAR}" cg fresh w5_candidate "$WD64" 1048576 2
    run_perf_timed "w5_cand_fresh_t10_${VARIANT}" "fresh_4k_call" 67098931 1048576 10 0 "${!W5_VAR}" cg fresh w5_candidate "$WD64" 1048576 10
    run_perf_timed "w5_ht_fresh_ablation_t10_${VARIANT}" "fresh_4k_call" 67098931 1048576 10 0 "${!W5_VAR}" cg fresh w5_highthread "$WD64" 1048576 10
  fi

  if [[ -n "${!W6_VAR:-}" && -x "${!W6_VAR}" ]]; then
    for T in 4 10 20; do
      run_perf_timed "w6_stream_ht_wd64_1m_t${T}_${VARIANT}" "streaming" 67098931 1048576 "$T" 1 "${!W6_VAR}" cg stream w6_stream_ht "$WD64" 1048576 "$T" --stats
      run_perf_timed "w6_stream_ht_wd64_256k_t${T}_${VARIANT}" "streaming" 67098931 262144 "$T" 1 "${!W6_VAR}" cg stream w6_stream_ht "$WD64" 262144 "$T" --stats
      run_perf_timed "w6_fresh_w3_swar_wd64_1m_t${T}_${VARIANT}" "fresh_4k_drop" 67098931 1048576 "$T" 1 "${!W6_VAR}" cg fresh w6_fresh_w3_swar "$WD64" 1048576 "$T" --stats
    done
    if [[ -f "$SRC" ]]; then
      for T in 4 10 20; do
        run_perf_timed "w6_stream_ht_source_64k_t${T}_${VARIANT}" "streaming" 1423360 65536 "$T" 1 "${!W6_VAR}" cg stream w6_stream_ht "$SRC" 65536 "$T" --stats
      done
    fi
    if [[ -f "$BIN" ]]; then
      for T in 4 10 20; do
        run_perf_timed "w6_stream_ht_binary_256k_t${T}_${VARIANT}" "streaming" 17428480 262144 "$T" 1 "${!W6_VAR}" cg stream w6_stream_ht "$BIN" 262144 "$T" --stats
      done
    fi
    if [[ -f "$WD256" ]]; then
      for T in 4 10 20; do
        run_perf_timed "w6_stream_ht_wd256_1m_t${T}_${VARIANT}" "streaming" 268385295 1048576 "$T" 1 "${!W6_VAR}" cg stream w6_stream_ht "$WD256" 1048576 "$T" --stats
        run_perf_timed "w6_stream_ht_wd256_256k_t${T}_${VARIANT}" "streaming" 268385295 262144 "$T" 1 "${!W6_VAR}" cg stream w6_stream_ht "$WD256" 262144 "$T" --stats
      done
    fi
  fi
done

if [[ -f "${REPO_ROOT}/bench/bundle.sh" ]]; then
  bash "${REPO_ROOT}/bench/bundle.sh" "$DIR"
fi
echo "# done: $DIR"
