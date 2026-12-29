# The i9 qualification by mibz2's method (docs/journal/2026-12-27-i9-physical-registration.md, frozen
# before any of its data): a fresh process for every sample, two code layouts, balanced cycles.
# bench/physical/README.md describes the machinery. One attempt, unattended, in about five hours.
# Needs objdump and gzip. The corpora come from the bench-data branch (bench/qual_corpus.py).
# A DRY value checks the recipe itself, never evidence: six short cells on any machine:
#   just bench-i9-physical 1
bench-i9-physical DRY="":
    #!/usr/bin/env bash
    set -euo pipefail
    start=$(date +%s); budget=28800
    B=$PWD/target/i9-physical
    C=$PWD/target/i9-qual/corpus
    W=$B/$(date -u +%Y%m%dT%H%M%SZ)
    mkdir -p "$B" "$C"
    mkdir "$W" || { echo "bench-i9-physical: $W already exists; not reusing an attempt's directory"; exit 1; }
    exec > >(tee -a "$W/console.log") 2>&1
    outcome="INCOMPLETE: stopped before the run finished (see console.log)"
    finish() {
      status=$?
      echo "$outcome" > "$W/outcome.txt"
      echo "bench-i9-physical: OUTCOME: $outcome"
      # (bundle.sh leaves out files over 50 MB)
      find "$W" -type f -size +45M -exec gzip {} +
      bash bench/bundle.sh "$W"
      case "$outcome" in
        "VALID: "*|"DRY: "*) exit 0 ;;
        *) [ "$status" -ne 0 ] && exit "$status"; exit 1 ;;
      esac
    }
    trap finish EXIT
    fail() { outcome="REFUSED: $*"; echo "bench-i9-physical: $*"; exit 1; }
    left() { echo $((start + budget - $(date +%s))); }
    # a preparation step, inside the same budget
    prep() {
      local what=$1 s; shift; s=$(left)
      [ "$s" -gt 0 ] || fail "the $budget s budget ran out before: $what"
      timeout "$s" "$@" || { [ $? = 124 ] && fail "the $budget s budget ran out during: $what"; fail "$what failed"; }
    }
    dry="{{DRY}}"
    case "$dry" in "") flags=() ;; 1) flags=(--dry) ;; *) fail "DRY is 1 or nothing, not $dry" ;; esac

    # 1. what is measured is the reviewed candidate's source, and what measures it is as reviewed
    frozen=bench/i9-physical.frozen
    cand=$(awk '$1 == "candidate" {print $2}' "$frozen")
    machinery=$(awk '$1 == "machinery" {print $2}' "$frozen")
    measured=(research/integration_candidate .cargo rust-toolchain.toml)
    [[ $cand =~ ^[0-9a-f]{40}$ ]] || fail "$frozen names no frozen candidate"
    git cat-file -e "$cand^{commit}" || fail "fetch the branch: the frozen candidate is missing"
    git diff --quiet "$cand" HEAD -- "${measured[@]}" || fail "HEAD's candidate or toolchain differs from the frozen $cand"
    [ -z "$(git status --porcelain --untracked-files=no)" ] || fail "the checkout has uncommitted changes"
    [ -z "$(git status --porcelain --untracked-files=all -- "${measured[@]}" bench/physical)" ] || fail "untracked files among the inputs"
    [ "$(bash bench/i9-physical-digest.sh)" = "$machinery" ] || fail "the recipe, its machinery or its registration is not the reviewed one ($frozen)"
    overrides=$(env | cut -d= -f1 | grep -E '^(CARGO_|RUST)' | grep -vxE 'CARGO_HOME|RUSTUP_HOME|RUST_BACKTRACE|RUST_LOG|CARGO_(HTTP|NET|TERM)_[A-Z_]+' || true)
    [ -z "$overrides" ] || fail "unset these, so the builds run the registered way: $(echo $overrides)"
    printf 'head %s\ncandidate %s\nmachinery %s\n' "$(git rev-parse HEAD)" "$cand" "$machinery" > "$W/commits.txt"

    # 2. the machine: what is missing is said before anything is built
    for t in git python3 gzip timeout cargo objdump; do command -v "$t" >/dev/null || fail "$t is not installed"; done
    if [ -z "$dry" ]; then
      grep -q "i9-10900K" /proc/cpuinfo || fail "this is not the i9-10900K"
      [ -r /sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq ] || fail "the clock can't be read here"
    fi
    lscpu > "$W/lscpu.txt"
    { uname -a; free -m; uptime; cat /sys/kernel/mm/transparent_hugepage/enabled; } > "$W/machine.txt"

    # 3. the corpora, each checked compressed and decoded
    prep "getting the corpora (bench/qual_corpus.py)" python3 -I bench/qual_corpus.py fetch "$C"

    # 4. one source, two layouts, each built afresh so that its compiler line is recorded. The flags
    # are set where no cargo config of the user's can replace them
    base="-C target-cpu=x86-64-v3"
    aligned="$base -C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=fused+jcc+jmp"
    mkdir "$W/build"
    for x in D J; do
      rm -rf "$B/target-$x"
      if [ $x = D ]; then flagset=$base; else flagset=$aligned; fi
      RUSTFLAGS="$flagset" prep "the $x build" cargo build -v --release --locked --manifest-path bench/physical/child/Cargo.toml --target-dir "$B/target-$x" 2> >(tee "$W/build-$x.txt" >&2)
      sleep 1
      line=$(grep -- '--crate-name child ' "$W/build-$x.txt" || true)
      for f in 'target-cpu=x86-64-v3' '-C lto' 'codegen-units=1' 'opt-level=3'; do
        [[ $line == *"$f"* ]] || fail "the $x build was not compiled with $f (build-$x.txt)"
      done
      cp "$B/target-$x/release/child" "$W/build/$x"
    done
    prep "the machinery's own tests" python3 bench/physical/test_physical.py
    { (cd "$W" && sha256sum build/D build/J); (cd "$C" && sha256sum ./*.gz); } | tee "$W/inputs.txt"

    # 5. the run, with what is left of the budget, then the score of what it wrote
    s=$(left)
    [ "$s" -gt 0 ] || fail "the $budget s budget ran out before the first sample"
    echo "bench-i9-physical: preparation took $((budget - s)) s; the run has $s s"
    outcome="INVALID (MACHINERY): the run stopped before its last batch (see console.log)"
    python3 -I bench/physical/run.py "$W/run" --plan bench/physical/plan.json --bin "$W/build" --corpora "$C" --seconds "$s" "${flags[@]}" \
      || { [ -s "$W/run/stopped.txt" ] && outcome=$(cat "$W/run/stopped.txt"); exit 1; }
    rm -r "$W/run/bin" # (copies of build/D and build/J, whose digests every batch records)
    python3 -I bench/physical/score.py "$W/run" || { outcome="INVALID (MACHINERY): the scorer failed; the run's files are kept"; exit 1; }
    outcome=$(cat "$W/run/outcome.txt")
    cat "$W/run/report.md"
    find "$W/run" -type f -size +45M -exec gzip {} +
    (cd "$W/run" && find . -type f ! -name SHA256SUMS -print0 | sort -z | xargs -0 sha256sum > SHA256SUMS)
    if [ -n "$dry" ]; then outcome="DRY: $outcome (six short cells, not evidence)"; fi
