# Pay-once fresh-output physical qualification (research/fresh_output_pay_once/qualification/QUALIFICATION_PROTOCOL.md).
# All 22 cells are oneshot calloc_4k (no streaming overlap with bench-i9-w6).
# Only a released registration may run on the workstation.
# A DRY value checks the recipe itself on any machine (never evidence):
#   just bench-i9-pay-once 1
bench-i9-pay-once DRY="":
    #!/usr/bin/env bash
    set -euo pipefail
    start=$(date +%s); budget=28800
    B=$PWD/target/i9-pay-once
    C=$PWD/target/i9-qual/corpus
    W=$B/$(date -u +%Y%m%dT%H%M%SZ)
    mkdir -p "$B" "$C"
    mkdir "$W" || { echo "bench-i9-pay-once: $W already exists; not reusing an attempt's directory"; exit 1; }
    exec > >(tee -a "$W/console.log") 2>&1
    outcome="INCOMPLETE: stopped before the run finished (see console.log)"
    finish() {
      status=$?
      echo "$outcome" > "$W/outcome.txt"
      echo "bench-i9-pay-once: OUTCOME: $outcome"
      find "$W" -type f -size +45M -exec gzip {} +
      bash bench/bundle.sh "$W"
      [ "$status" -eq 0 ] || exit "$status"
      case "$outcome" in
        "VALID: "*|"DRY: "*) exit 0 ;;
        *) exit 1 ;;
      esac
    }
    trap finish EXIT
    fail() { outcome="REFUSED: $*"; echo "bench-i9-pay-once: $*"; exit 1; }
    left() { echo $((start + budget - $(date +%s))); }
    prep() {
      local what=$1 s; shift; s=$(left)
      [ "$s" -gt 0 ] || fail "the $budget s budget ran out before: $what"
      timeout "$s" "$@" || { [ $? = 124 ] && fail "the $budget s budget ran out during: $what"; fail "$what failed"; }
    }
    dry={{quote(DRY)}}
    case "$dry" in "") flags=() ;; 1) flags=(--dry) ;; *) fail "DRY is 1 or nothing, not $dry" ;; esac

    # 1. Verify pinned candidate, control trees, toolchain, and machinery digest
    frozen=bench/i9-pay-once.frozen
    pin() { awk -v k="$1" '$1 == k {print $2}' "$frozen"; }
    machinery=$(pin machinery)
    measured=(research/fresh_output_pay_once research/w5_candidate research/integration_candidate .cargo rust-toolchain.toml)
    for k in pay_once w5 w3 cargo toolchain; do [[ $(pin $k) =~ ^[0-9a-f]{40}$ ]] || fail "$frozen pins no $k"; done
    [ -n "$dry" ] || [ "$(pin status)" = frozen ] || fail "this registration is a draft: waiting on release"
    [ "$(git rev-parse HEAD:research/fresh_output_pay_once)" = "$(pin pay_once)" ] || fail "HEAD's pay_once crate is not the pinned one"
    [ "$(git rev-parse HEAD:research/w5_candidate)" = "$(pin w5)" ] || fail "HEAD's W5 is not the repaired pinned one"
    [ "$(git rev-parse HEAD:research/integration_candidate)" = "$(pin w3)" ] || fail "HEAD's W3 is not the qualified pinned one"
    [ "$(git rev-parse HEAD:.cargo)" = "$(pin cargo)" ] || fail "HEAD's .cargo is not the frozen one"
    [ "$(git rev-parse HEAD:rust-toolchain.toml)" = "$(pin toolchain)" ] || fail "HEAD's toolchain is not the frozen one"
    [ -z "$(git status --porcelain --untracked-files=no)" ] || fail "the checkout has uncommitted changes"
    [ -z "$(git status --porcelain --untracked-files=all -- "${measured[@]}" bench/physical bench/physical_w5 bench/physical_pay_once bench/pay_once_corpus.py)" ] || fail "untracked files among the inputs"
    [ "$(bash bench/i9-pay-once-digest.sh)" = "$machinery" ] || fail "the recipe, machinery, plan, or registration differs from $frozen"
    overrides=$(env | cut -d= -f1 | grep -E '^(CARGO_|RUST)' | grep -vxE 'CARGO_HOME|RUSTUP_HOME|RUST_BACKTRACE|RUST_LOG|CARGO_(HTTP|NET|TERM)_[A-Z_]+' || true)
    [ -z "$overrides" ] || fail "unset these, so the builds run the registered way: $(echo $overrides)"
    printf 'head %s\npay_once %s\nw5 %s\nw3 %s\nmachinery %s\n' "$(git rev-parse HEAD)" "$(pin pay_once)" "$(pin w5)" "$(pin w3)" "$machinery" > "$W/commits.txt"

    cp "$frozen" "$W/registration.txt"
    # 2. Machine check
    for t in git python3 gzip timeout cargo objdump; do command -v "$t" >/dev/null || fail "$t is not installed"; done
    if [ -z "$dry" ]; then
      grep -q "i9-10900K" /proc/cpuinfo || fail "this is not the i9-10900K"
      [ -r /sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq ] || fail "the clock can't be read here"
    fi
    rustc -V | tee "$W/compiler.txt" | grep -q '^rustc 1\.99\.1 ' || fail "wrong Rust toolchain"
    lscpu > "$W/lscpu.txt"
    { uname -a; free -m; uptime; cat /sys/kernel/mm/transparent_hugepage/enabled; } > "$W/machine.txt"

    # 3. Corpora: 4 standard + heldout-docs + 3 deterministic multi-member files
    prep "getting the corpora (bench/qual_corpus.py)" python3 -I bench/qual_corpus.py fetch "$C"
    prep "getting heldout-docs (w5_corpus.py)" python3 -I research/w5_candidate/scripts/w5_corpus.py fetch "$C" heldout-docs
    prep "building multi-member corpora (bench/pay_once_corpus.py)" python3 -I bench/pay_once_corpus.py make "$C"

    # 4. Parity + FAULT-1/2/3 pre-flight test gate
    prep "frozen qualification manifest verification" python3 -I research/fresh_output_pay_once/qualification/freeze_manifest.py --verify
    prep "all eight frozen compressed and decoded corpus pins" python3 -I bench/physical_pay_once/rehearse.py --check-corpora "$C"
    prep "pay_once parity and FAULT-1/2/3 tests" env RUSTFLAGS="-C target-cpu=x86-64-v3" cargo test --release --locked --manifest-path research/fresh_output_pay_once/Cargo.toml --target-dir "$B/target-test" -- --test-threads=1

    # 5. One source, two layouts (D ordinary, J 32-byte branch-aligned)
    base="-C target-cpu=x86-64-v3"
    aligned="$base -C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=fused+jcc+jmp"
    mkdir "$W/build"
    for x in D J; do
      rm -rf "$B/target-$x"
      if [ $x = D ]; then flagset=$base; else flagset=$aligned; fi
      RUSTFLAGS="$flagset" prep "the $x build" cargo build -v --release --locked --manifest-path bench/physical_pay_once/child/Cargo.toml --target-dir "$B/target-$x" 2> >(tee "$W/build-$x.txt" >&2)
      sleep 1
      line=$(grep -- '--crate-name child ' "$W/build-$x.txt" || true)
      for f in 'target-cpu=x86-64-v3' '-C lto' 'codegen-units=1' 'opt-level=3'; do
        [[ $line == *"$f"* ]] || fail "the $x build was not compiled with $f (build-$x.txt)"
      done
      if [ "$x" = J ]; then
        for f in '-x86-align-branch-boundary=32' '-x86-align-branch=fused+jcc+jmp'; do
          [[ $line == *"$f"* ]] || fail "missing J alignment flag $f"
        done
      else
        [[ $line != *-x86-align-branch* ]] || fail "unexpected D alignment flags"
      fi
      cp "$B/target-$x/release/child" "$W/build/$x"
    done
    prep "the machinery's own tests" python3 bench/physical/test_physical.py
    prep "W5's own tests" python3 bench/physical_w5/test_w5.py
    prep "pay-once adapter tests" python3 bench/physical_pay_once/test_pay_once.py
    { (cd "$W" && sha256sum build/D build/J); (cd "$C" && sha256sum ./*.gz); } | tee "$W/inputs.txt"

    # 6. Run and score
    s=$(left)
    [ "$s" -gt 0 ] || fail "the $budget s budget ran out before the first sample"
    echo "bench-i9-pay-once: preparation took $((budget - s)) s; the run has $s s"
    outcome="INVALID (MACHINERY): the run stopped before its last batch (see console.log)"
    python3 -I bench/physical_pay_once/pay_once.py run "$W/run" --plan bench/physical_pay_once/plan.json --bin "$W/build" --corpora "$C" --seconds "$s" "${flags[@]}" \
      || { [ -s "$W/run/stopped.txt" ] && outcome=$(cat "$W/run/stopped.txt"); exit 1; }
    rm -r "$W/run/bin"
    if ! python3 -I bench/physical_pay_once/pay_once.py score "$W/run"; then
      outcome="INVALID (MACHINERY): the scorer failed"
      if [ -s "$W/run/outcome.txt" ]; then outcome=$(cat "$W/run/outcome.txt"); fi
      exit 1
    fi
    outcome=$(cat "$W/run/outcome.txt")
    cat "$W/run/report.md"
    find "$W/run" -type f -size +45M -exec gzip {} +
    (cd "$W/run" && find . -type f ! -name SHA256SUMS -print0 | sort -z | xargs -0 sha256sum > SHA256SUMS)
    if [ -n "$dry" ]; then outcome="DRY: $outcome (three short cells, not evidence)"; fi
