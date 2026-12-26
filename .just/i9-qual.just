# The i9 qualification screen (docs/journal/2026-12-26-i9-qual-screen-registration.md, frozen
# before any run): Phase 1 of research/QUALIFICATION-PLAN.md. It prepares this machine's inputs,
# then runs the reviewed research/qualification/run_screen.sh unchanged, on the candidate frozen
# in bench/i9-qual.frozen. One attempt. Track B (streaming) and Track A (fresh output) are timed,
# judged and reported apart.
# It runs unattended, from bench/workstation-queue.txt and a ready/bench-i9-qual-screen tag.
# Needs perf with kernel.perf_event_paranoid at 2 or less, and gzip. The four corpora are fetched
# from the bench-data branch, checked and cached in target/i9-qual/corpus/ (bench/qual_corpus.py).
# The whole recipe, builds and corpora included, has one 1800 s budget.
# A DRY value checks the recipe itself, never evidence: four rounds, no counters where perf is
# missing, and any machine. `1` takes all four corpora, `wd` the two Wikidata slices only:
#   just bench-i9-qual-screen 1
bench-i9-qual-screen DRY="":
    #!/usr/bin/env bash
    set -euo pipefail
    start=$(date +%s); budget=1800
    B=$PWD/target/i9-qual
    C=$B/corpus
    W=$B/$(date -u +%Y%m%dT%H%M%SZ)
    mkdir -p "$C"
    mkdir "$W" || { echo "bench-i9-qual-screen: $W already exists; not reusing an attempt's directory"; exit 1; }
    exec > >(tee -a "$W/console.log") 2>&1
    outcome="INCOMPLETE: stopped before the run finished (see console.log)"
    finish() {
      status=$?
      echo "$outcome" > "$W/outcome.txt"
      echo "bench-i9-qual-screen: OUTCOME: $outcome"
      bash bench/bundle.sh "$W"
      case "$outcome" in
        "VALID: "*|"DRY: "*) exit 0 ;;
        *) [ "$status" -ne 0 ] && exit "$status"; exit 1 ;;
      esac
    }
    trap finish EXIT
    fail() { outcome="REFUSED: $*"; echo "bench-i9-qual-screen: $*"; exit 1; }
    left() { echo $((start + budget - $(date +%s))); }
    # a preparation step, inside the same budget
    prep() {
      local what=$1 s; shift; s=$(left)
      [ "$s" -gt 0 ] || fail "the $budget s budget ran out before: $what"
      timeout "$s" "$@" || { [ $? = 124 ] && fail "the $budget s budget ran out during: $what"; fail "$what failed"; }
    }
    rounds=12; chunks=wd-256:1024,wd-64:1024,binary:256,source:64; perf=1; dry="{{DRY}}"
    corpora=(source binary wd-256 wd-64)
    if [ -n "$dry" ]; then
      rounds=4
      case "$dry" in
        1) ;;
        wd) corpora=(wd-256 wd-64); chunks=wd-256:1024,wd-64:1024 ;;
        *) fail "DRY is 1 or wd, not $dry" ;;
      esac
      echo "bench-i9-qual-screen: DRY RUN: four rounds, ${corpora[*]}; not evidence" | tee "$W/DRY-RUN.txt"
    fi

    # 1. the frozen candidate: everything built or run here is byte for byte the reviewed commit's.
    # src/main.rs, which the harness doesn't compile, is that commit's after `cargo fmt`, by digest
    frozen=bench/i9-qual.frozen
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
      [ "$(cat .just/i9-qual.just bench/i9_qual_verdict.py bench/qual_corpus.py docs/journal/2026-12-26-i9-qual-screen-registration.md | sha256sum | cut -d' ' -f1)" = "$recipe" ] \
        || fail "this recipe, its two scripts or its registration is not the reviewed one ($frozen)"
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
    for t in git python3 gzip timeout cargo; do command -v "$t" >/dev/null || fail "$t is not installed"; done
    events=cycles,instructions,cache-misses,dTLB-load-misses,page-faults
    if ! perf stat -d -e "$events" -o "$W/perf-check.txt" -- python3 -c 'sum(range(10**7))' || grep -q "<not supported>\|<not counted>" <(grep -E 'cycles|instructions' "$W/perf-check.txt"); then
      [ -n "$dry" ] || fail "perf can't count cycles and instructions here (perf-check.txt)"
      perf=0; echo "bench-i9-qual-screen: no counters on this machine (dry run only)"
    fi
    if [ -z "$dry" ]; then
      grep -q "i9-10900K" /proc/cpuinfo || fail "this is not the i9-10900K"
    fi

    # 3. the corpora, each checked compressed and decoded; the two that can't be rebuilt come first
    prep "getting the corpora (bench/qual_corpus.py)" python3 -I bench/qual_corpus.py fetch "$C" "${corpora[@]}"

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

    # 5. the reviewed screen, with what is left of the budget. SKIP_TOOLS: its preflight would ask
    # for rapidgzip, igzip and libdeflate-gunzip, which the screen never runs; perf is checked above
    s=$(left)
    [ "$s" -gt 0 ] || fail "the $budget s budget ran out before the screen"
    echo "bench-i9-qual-screen: preparation took $((budget - s)) s; the screen has $s s"
    set +e
    OUT_DIR=$W/screen CORPORA_DIR=$C BIN=$W/bin/upigz_qual CORPUS_CHUNKS=$chunks \
      THREADS=1,4,10,20 ROUNDS=$rounds ALLOC_MODES=calloc_4k,madv_hugepage,map_hugetlb \
      ALLOW_SKIP_HUGETLB=1 USE_PERF=$perf SKIP_TOOLS=1 MAX_SECONDS=$s \
      ARMS=m3a_lin_composed,m3a_lin_composed_aa1,m3a_lin_composed_aa2,m1_lin_composed,m0_branchless_composed,m0_master \
      bash research/qualification/run_screen.sh
    rc=$?
    set -e
    echo "bench-i9-qual-screen: run_screen.sh exited $rc after $((budget - $(left))) s in all"
    # sealed (SHA256SUMS) means both tracks are complete and exact; the A/A gate then decides validity
    if [ -s "$W/screen/SHA256SUMS" ]; then
      (cd "$W/screen" && sha256sum -c --quiet SHA256SUMS) || fail "the screen's files do not match its SHA256SUMS"
      outcome=$(python3 -I bench/i9_qual_verdict.py "$W/screen/summary_track_b.json" "$W/screen/summary_track_a.json")
    elif [ "$rc" = 124 ]; then
      outcome="INVALID: the $budget s budget ran out; partial results only"
    else
      outcome="INVALID: the screen stopped with exit $rc (see console.log and screen/)"
    fi
    if [ -n "$dry" ]; then outcome="DRY: $outcome (four rounds, ${corpora[*]}, not evidence)"; fi
