# W6's retained streaming decoder and stored-block finder on the i9
# (docs/journal/2026-12-27-i9-w6-registration.md), by the method of bench-i9-physical and W5's runner,
# both used unchanged. bench/physical_w6/README.md says what it adds. One attempt, unattended.
# Needs objdump and gzip. Three of the corpora are made here (bench/w6_corpus.py); the others come from
# the bench-data and research/w5-bench-data branches. Each is checked by its pinned digests.
# A DRY value checks the recipe itself, never evidence: three short cells on any machine:
#   just bench-i9-w6 1
bench-i9-w6 DRY="":
    #!/usr/bin/env bash
    set -euo pipefail
    start=$(date +%s); budget=28800
    B=$PWD/target/i9-w6
    C=$PWD/target/i9-qual/corpus
    W=$B/$(date -u +%Y%m%dT%H%M%SZ)
    mkdir -p "$B" "$C"
    mkdir "$W" || { echo "bench-i9-w6: $W already exists; not reusing an attempt's directory"; exit 1; }
    exec > >(tee -a "$W/console.log") 2>&1
    outcome="INCOMPLETE: stopped before the run finished (see console.log)"
    finish() {
      status=$?
      echo "$outcome" > "$W/outcome.txt"
      echo "bench-i9-w6: OUTCOME: $outcome"
      # (bundle.sh leaves out files over 50 MB)
      find "$W" -type f -size +45M -exec gzip {} +
      bash bench/bundle.sh "$W"
      case "$outcome" in
        "VALID: "*|"DRY: "*) exit 0 ;;
        *) [ "$status" -ne 0 ] && exit "$status"; exit 1 ;;
      esac
    }
    trap finish EXIT
    fail() { outcome="REFUSED: $*"; echo "bench-i9-w6: $*"; exit 1; }
    left() { echo $((start + budget - $(date +%s))); }
    # a preparation step, inside the same budget
    prep() {
      local what=$1 s; shift; s=$(left)
      [ "$s" -gt 0 ] || fail "the $budget s budget ran out before: $what"
      timeout "$s" "$@" || { [ $? = 124 ] && fail "the $budget s budget ran out during: $what"; fail "$what failed"; }
    }
    dry="{{DRY}}"
    case "$dry" in "") flags=() ;; 1) flags=(--dry) ;; *) fail "DRY is 1 or nothing, not $dry" ;; esac

    # 1. what is measured is the reviewed W6, W5 and W3, and what measures it is as reviewed
    frozen=bench/i9-w6.frozen
    pin() { awk -v k="$1" '$1 == k {print $2}' "$frozen"; }
    machinery=$(pin machinery)
    measured=(research/w6_retained research/w5_candidate research/integration_candidate .cargo rust-toolchain.toml)
    for k in w6 w5 w3 cargo toolchain; do [[ $(pin $k) =~ ^[0-9a-f]{40}$ ]] || fail "$frozen pins no $k"; done
    [ -n "$dry" ] || [ "$(pin status)" = frozen ] || fail "this registration is a draft: its budget and review are not done"
    # (the objects themselves, so nothing else has to be fetched to compare them)
    [ "$(git rev-parse HEAD:research/w6_retained)" = "$(pin w6)" ] || fail "HEAD's W6 is not the reviewed one"
    [ "$(git rev-parse HEAD:research/w5_candidate)" = "$(pin w5)" ] || fail "HEAD's W5 is not the reviewed one"
    [ "$(git rev-parse HEAD:research/integration_candidate)" = "$(pin w3)" ] || fail "HEAD's W3 is not the qualified one"
    [ "$(git rev-parse HEAD:.cargo)" = "$(pin cargo)" ] || fail "HEAD's .cargo is not the frozen one"
    [ "$(git rev-parse HEAD:rust-toolchain.toml)" = "$(pin toolchain)" ] || fail "HEAD's toolchain is not the frozen one"
    [ -z "$(git status --porcelain --untracked-files=no)" ] || fail "the checkout has uncommitted changes"
    [ -z "$(git status --porcelain --untracked-files=all -- "${measured[@]}" bench/physical bench/physical_w5 bench/physical_w6 bench/w6_corpus.py)" ] || fail "untracked files among the inputs"
    [ "$(bash bench/i9-w6-digest.sh)" = "$machinery" ] || fail "the recipe, its machinery or its registration is not the reviewed one ($frozen)"
    overrides=$(env | cut -d= -f1 | grep -E '^(CARGO_|RUST)' | grep -vxE 'CARGO_HOME|RUSTUP_HOME|RUST_BACKTRACE|RUST_LOG|CARGO_(HTTP|NET|TERM)_[A-Z_]+' || true)
    [ -z "$overrides" ] || fail "unset these, so the builds run the registered way: $(echo $overrides)"
    printf 'head %s\nw6 %s\nw5 %s\nw3 %s\nmachinery %s\n' "$(git rev-parse HEAD)" "$(pin w6)" "$(pin w5)" "$(pin w3)" "$machinery" > "$W/commits.txt"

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
    prep "getting W5's corpus (w5_corpus.py)" python3 -I research/w5_candidate/scripts/w5_corpus.py fetch "$C" heldout-docs
    prep "making W6's corpora (w6_corpus.py)" python3 -I bench/w6_corpus.py make "$C"

    # 4. one source, two layouts, each built afresh so that its compiler line is recorded. The flags
    # are set where no cargo config of the user's can replace them
    base="-C target-cpu=x86-64-v3"
    aligned="$base -C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=fused+jcc+jmp"
    mkdir "$W/build"
    for x in D J; do
      rm -rf "$B/target-$x"
      if [ $x = D ]; then flagset=$base; else flagset=$aligned; fi
      RUSTFLAGS="$flagset" prep "the $x build" cargo build -v --release --locked --manifest-path bench/physical_w6/child/Cargo.toml --target-dir "$B/target-$x" 2> >(tee "$W/build-$x.txt" >&2)
      sleep 1
      line=$(grep -- '--crate-name child ' "$W/build-$x.txt" || true)
      for f in 'target-cpu=x86-64-v3' '-C lto' 'codegen-units=1' 'opt-level=3'; do
        [[ $line == *"$f"* ]] || fail "the $x build was not compiled with $f (build-$x.txt)"
      done
      cp "$B/target-$x/release/child" "$W/build/$x"
    done
    prep "the machinery's own tests" python3 bench/physical/test_physical.py
    prep "W5's own tests" python3 bench/physical_w5/test_w5.py
    prep "W6's own tests" python3 bench/physical_w6/test_w6.py
    { (cd "$W" && sha256sum build/D build/J); (cd "$C" && sha256sum ./*.gz); } | tee "$W/inputs.txt"

    # 5. the run, with what is left of the budget, then the score of what it wrote
    s=$(left)
    [ "$s" -gt 0 ] || fail "the $budget s budget ran out before the first sample"
    echo "bench-i9-w6: preparation took $((budget - s)) s; the run has $s s"
    outcome="INVALID (MACHINERY): the run stopped before its last batch (see console.log)"
    python3 -I bench/physical_w6/w6.py run "$W/run" --plan bench/physical_w6/plan.json --bin "$W/build" --corpora "$C" --seconds "$s" "${flags[@]}" \
      || { [ -s "$W/run/stopped.txt" ] && outcome=$(cat "$W/run/stopped.txt"); exit 1; }
    rm -r "$W/run/bin" # (copies of build/D and build/J, whose digests every batch records)
    python3 -I bench/physical_w6/w6.py score "$W/run" || { outcome="INVALID (MACHINERY): the scorer failed; the run's files are kept"; exit 1; }
    outcome=$(cat "$W/run/outcome.txt")
    cat "$W/run/report.md"
    find "$W/run" -type f -size +45M -exec gzip {} +
    (cd "$W/run" && find . -type f ! -name SHA256SUMS -print0 | sort -z | xargs -0 sha256sum > SHA256SUMS)
    if [ -n "$dry" ]; then outcome="DRY: $outcome (three short cells, not evidence)"; fi
