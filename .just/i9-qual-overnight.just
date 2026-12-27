# The overnight i9 qualification (docs/journal/2026-12-27-i9-qual-overnight-registration.md, frozen
# before any of its data): the first screen's harness, arms, corpora and rules, with enough
# repetitions to pass or fail its A/A gate honestly. One attempt. It runs unattended, from
# bench/workstation-queue.txt and a ready/bench-i9-qual-overnight tag, in about three hours.
# Needs perf with kernel.perf_event_paranoid at 1 or less, and gzip. The corpora come from the
# bench-data branch (bench/qual_corpus.py). bench/i9_qual_overnight.py does the measuring.
# A DRY value checks the recipe itself, never evidence: six short epochs on any machine:
#   just bench-i9-qual-overnight 1
bench-i9-qual-overnight DRY="":
    #!/usr/bin/env bash
    set -euo pipefail
    start=$(date +%s); budget=21600
    B=$PWD/target/i9-qual-overnight
    C=$PWD/target/i9-qual/corpus
    W=$B/$(date -u +%Y%m%dT%H%M%SZ)
    mkdir -p "$B" "$C"
    mkdir "$W" || { echo "bench-i9-qual-overnight: $W already exists; not reusing an attempt's directory"; exit 1; }
    exec > >(tee -a "$W/console.log") 2>&1
    outcome="INCOMPLETE: stopped before the run finished (see console.log)"
    finish() {
      status=$?
      echo "$outcome" > "$W/outcome.txt"
      echo "bench-i9-qual-overnight: OUTCOME: $outcome"
      bash bench/bundle.sh "$W"
      case "$outcome" in
        "VALID: "*|"DRY: "*) exit 0 ;;
        *) [ "$status" -ne 0 ] && exit "$status"; exit 1 ;;
      esac
    }
    trap finish EXIT
    fail() { outcome="REFUSED: $*"; echo "bench-i9-qual-overnight: $*"; exit 1; }
    left() { echo $((start + budget - $(date +%s))); }
    # a preparation step, inside the same budget
    prep() {
      local what=$1 s; shift; s=$(left)
      [ "$s" -gt 0 ] || fail "the $budget s budget ran out before: $what"
      timeout "$s" "$@" || { [ $? = 124 ] && fail "the $budget s budget ran out during: $what"; fail "$what failed"; }
    }
    dry="{{DRY}}"
    case "$dry" in "") flags=() ;; 1) flags=(--dry) ;; *) fail "DRY is 1 or nothing, not $dry" ;; esac

    # 1. the frozen candidate: everything built or run here is byte for byte the reviewed commit's.
    # src/main.rs, which the harness doesn't compile, is that commit's after `cargo fmt`, by digest
    frozen=bench/i9-qual-overnight.frozen
    cand=$(awk '$1 == "candidate" {print $2}' "$frozen")
    recipe=$(awk '$1 == "recipe" {print $2}' "$frozen")
    main_rs=$(awk '$1 == "main.rs" {print $2}' "$frozen")
    measured=(src Cargo.toml Cargo.lock .cargo build.rs csrc rust-toolchain.toml
      research/integration_candidate research/qualification bench/ci_corpus.py bench/bundle.sh)
    [[ $cand =~ ^[0-9a-f]{40}$ ]] || fail "$frozen names no frozen candidate"
    git cat-file -e "$cand^{commit}" || fail "fetch the branch: the frozen candidate is missing"
    git diff --quiet "$cand" HEAD -- "${measured[@]}" ':(exclude)src/main.rs' || fail "HEAD's build or harness inputs differ from the frozen candidate $cand"
    [ "$(sha256sum < src/main.rs | cut -d' ' -f1)" = "$main_rs" ] || fail "src/main.rs is not the candidate's, formatted"
    if [ -z "$dry" ]; then
      [ "$(cat .just/i9-qual-overnight.just bench/i9_qual_overnight.py bench/i9_qual_verdict.py bench/qual_corpus.py docs/journal/2026-12-27-i9-qual-overnight-registration.md | sha256sum | cut -d' ' -f1)" = "$recipe" ] \
        || fail "this recipe, its scripts or its registration is not the reviewed one ($frozen)"
    fi
    [ -z "$(git status --porcelain --untracked-files=no)" ] || fail "the checkout has uncommitted changes"
    [ -z "$(git status --porcelain --untracked-files=all -- "${measured[@]}")" ] || fail "untracked files among the build and harness inputs"
    overrides=$(env | cut -d= -f1 | grep -E '^(CARGO_|RUST)' | grep -vxE 'CARGO_HOME|RUSTUP_HOME|RUST_BACKTRACE|RUST_LOG|CARGO_(HTTP|NET|TERM)_[A-Z_]+' || true)
    [ -z "$overrides" ] || fail "unset these, so the builds run the registered way: $(echo $overrides)"
    # the repository's own flag, set where no cargo config of the user's can replace it: a
    # target.*.rustflags there silently drops .cargo/config.toml's (the i9's last attempt lost it)
    export RUSTFLAGS="-C target-cpu=x86-64-v3"
    printf 'head %s\ncandidate %s\n' "$(git rev-parse HEAD)" "$cand" > "$W/commits.txt"

    # 2. the machine: what is missing is said before anything is built
    for t in git taskset python3 gzip timeout cargo; do command -v "$t" >/dev/null || fail "$t is not installed"; done
    events=cycles,instructions,cache-misses,dTLB-load-misses,page-faults,task-clock,context-switches,cpu-migrations
    if ! perf stat -x, -e "$events" -o "$W/perf-check.txt" -- python3 -c 'sum(range(10**7))' || grep -q "<not supported>\|<not counted>" <(grep -E 'cycles|instructions' "$W/perf-check.txt"); then
      [ -n "$dry" ] || fail "perf can't count cycles and instructions here (perf-check.txt)"
      flags+=(--no-perf); echo "bench-i9-qual-overnight: no counters on this machine (dry run only)"
    fi
    if [ -z "$dry" ]; then
      grep -q "i9-10900K" /proc/cpuinfo || fail "this is not the i9-10900K"
    fi

    # 3. the corpora, each checked compressed and decoded; the two that can't be rebuilt come first
    prep "getting the corpora (bench/qual_corpus.py)" python3 -I bench/qual_corpus.py fetch "$C"

    # 4. the harness, built afresh so that its compiler line is recorded, and checked
    rm -rf "$B/target-qual"
    prep "the harness build" cargo build -v --release --locked --manifest-path research/integration_candidate/Cargo.toml --target-dir "$B/target-qual" 2> >(tee "$W/build.txt" >&2)
    sleep 1
    line=$(grep -- '--crate-name upigz_qual ' "$W/build.txt" || true)
    for f in 'target-cpu=x86-64-v3' '-C lto' 'codegen-units=1' 'opt-level=3'; do
      [[ $line == *"$f"* ]] || fail "the harness was not compiled with $f (build.txt)"
    done
    mkdir "$W/bin"
    cp "$B/target-qual/release/upigz_qual" "$W/bin/upigz_qual"
    prep "the harness's own tests" python3 research/qualification/test_qual.py
    { sha256sum "$W/bin/upigz_qual"; (cd "$C" && sha256sum ./*.gz); } | tee "$W/inputs.txt"
    lscpu > "$W/lscpu.txt"
    { uname -a; free -m; uptime
      cat /sys/devices/system/cpu/cpu0/cpufreq/scaling_governor 2>/dev/null || echo "governor: unknown"
      cat /sys/kernel/mm/transparent_hugepage/enabled; grep -i hugepages_ /proc/meminfo; } > "$W/machine.txt"

    # 5. the epochs, with what is left of the budget, then the analysis of what they wrote
    s=$(left)
    [ "$s" -gt 0 ] || fail "the $budget s budget ran out before the first epoch"
    echo "bench-i9-qual-overnight: preparation took $((budget - s)) s; the epochs have $s s"
    outcome="INVALID: the run stopped before its last epoch (see console.log)"
    python3 -I bench/i9_qual_overnight.py run "$W/run" --bin "$W/bin/upigz_qual" --corpora "$C" --seconds "$s" "${flags[@]}"
    [ -z "$dry" ] || flags=(--dry)
    python3 -I bench/i9_qual_overnight.py analyse "$W/run" "${flags[@]}" || { outcome="INVALID: the analysis failed; the run's files are kept"; exit 1; }
    outcome=$(cat "$W/run/outcome.txt")
    cat "$W/run/report.md"
    (cd "$W/run" && find . -type f ! -name SHA256SUMS -print0 | sort -z | xargs -0 sha256sum > SHA256SUMS)
    if [ -n "$dry" ]; then outcome="DRY: $outcome (six short epochs, not evidence)"; fi
