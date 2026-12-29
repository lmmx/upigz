# The single-member competitor comparison on the i9 (docs/journal/2026-12-29-i9-decoder-study-registration.md).
# It runs the owner handoff of bench/decoder_study/REVIEW.md (branch bench/decoder-study) unattended, in a
# separate clone at exactly the reviewed commit. The study's protocol, matrix, gates, caps and scorer are its
# own: nothing here changes, repeats or overrides them.
# One attempt. Needs git, curl, tar, xz, gcc, g++ 12+, make, cargo and Python 3.11+. NASM and CMake are used
# from the machine, and prepared in the cache from pinned downloads when it has none (CMake through uv).
# A DRY value checks the recipe itself, never evidence: preparation and build in full, then the study's exact
# checks and damage probes on its 1 and 4 CPU cells. It takes no timing sample:
#   just bench-i9-decoder-study 1
bench-i9-decoder-study DRY="":
    #!/usr/bin/env bash
    set -euo pipefail
    study=f3074c1e5d76263daed1881b44e59b620bf832be
    freeze=3551b45cfbf86cd185f784b2c1f8513ef6e9595631c2a18cfa1daa1012d1bbd2
    stamp=$(date -u +%Y%m%dT%H%M%SZ)
    B=$PWD/target/i9-decoder-study
    W=$B/$stamp
    mkdir -p "$B"
    mkdir "$W" || { echo "bench-i9-decoder-study: $W already exists; not reusing an attempt's directory"; exit 1; }
    exec > >(tee -a "$W/console.log") 2>&1
    outcome="REFUSED: stopped during preparation, before the study started (see console.log)"
    finish() {
      status=$?
      echo "$outcome" > "$W/outcome.txt"
      echo "bench-i9-decoder-study: OUTCOME: $outcome"
      bash bench/bundle.sh "$W"
      case "$outcome" in
        "REPORTED: "*|"DRY: "*) exit 0 ;;
        *) [ "$status" -ne 0 ] && exit "$status"; exit 1 ;;
      esac
    }
    trap finish EXIT
    fail() { outcome="REFUSED: $*"; echo "bench-i9-decoder-study: $*"; exit 1; }
    dry="{{DRY}}"
    case "$dry" in ""|1) ;; *) fail "DRY is 1 or nothing, not $dry" ;; esac

    # 1. the checkout and the machine: what is missing is said before anything is built
    [ -z "$(git status --porcelain)" ] || fail "the checkout has uncommitted changes"
    overrides=$(env | cut -d= -f1 | grep -E '^(CARGO_|RUST)' | grep -vxE 'CARGO_HOME|RUSTUP_HOME|RUST_BACKTRACE|RUST_LOG|CARGO_(HTTP|NET|TERM)_[A-Z_]+' || true)
    [ -z "$overrides" ] || fail "unset these, so the builds run the registered way: $(echo $overrides)"
    for t in git curl tar xz gcc g++ make ar cargo python3 lscpu timeout; do command -v "$t" >/dev/null || fail "$t is not installed"; done
    # Python: the first that can do what the study does. A build of 3.12 without os.memfd_create ended the
    # first attempt before a decode (docs/journal/2026-12-29-i9-decoder-study-result.md)
    can='import hashlib, os, resource, select, sys; assert sys.version_info >= (3, 11); os.close(os.memfd_create("x")); os.close(os.pidfd_open(os.getpid())); os.posix_spawn, os.wait4, os.waitstatus_to_exitcode, os.sched_setaffinity, hashlib.file_digest'
    py=
    for p in "$(command -v python3)" /usr/bin/python3; do
      if "$p" -c "$can" 2>>"$W/python.txt"; then py=$p; break; else echo "$p can't run the study" | tee -a "$W/python.txt"; fi
    done
    [ -n "$py" ] || fail "no python3 here has what the study needs (python.txt)"
    mkdir "$W/python"
    printf '#!/bin/sh\nexec "%s" "$@"\n' "$py" > "$W/python/python3"
    chmod +x "$W/python/python3"
    export PATH=$W/python:$PATH
    [ "$(command -v python3)" = "$W/python/python3" ] || fail "could not select $py"
    [ "$(g++ -dumpversion | cut -d. -f1)" -ge 12 ] || fail "g++ is older than 12"
    printf 'head %s\nstudy %s\nfreeze %s\n' "$(git rev-parse HEAD)" "$study" "$freeze" > "$W/commits.txt"
    lscpu > "$W/lscpu.txt"
    { uname -a; free -m; uptime; cat /sys/kernel/mm/transparent_hugepage/enabled; } > "$W/machine.txt"

    # 2. the reviewed commit, in its own clone in the cache, and the frozen identity
    cache=${XDG_CACHE_HOME:-}; [[ $cache == /* ]] || cache=$HOME/.cache
    cache=$cache/upigz/decoder-study
    mkdir -p "$cache"
    for c in "$study" d669270d4873a3ba7db249c6c55794c9358200c3 9a76bfdeeed84de68fa05a8dd64de30a084acd74 e4875289d69f1dace3f9d8d820a028c2993c0756; do
      git cat-file -e "$c^{commit}" 2>/dev/null || timeout 1800 git fetch -q origin "$c" || fail "could not fetch $c"
    done
    clone=$cache/$stamp
    git clone -q --shared --no-checkout . "$clone" || fail "could not make the study's clone"
    git -C "$clone" remote set-url origin "$(git remote get-url origin)"
    git -C "$clone" checkout -q --detach "$study" || fail "could not check out $study"
    S=$clone/bench/decoder_study
    [ "$(git -C "$clone" rev-parse HEAD)" = "$study" ] || fail "the clone is not at $study"
    echo "$freeze  $S/freeze.sha256" | sha256sum -c - || fail "the study's freeze is not the reviewed one"
    (cd "$S" && python3 -c 'import study; study.freeze_check()') || fail "the study's files differ from its freeze"
    # (the study's own host and sensor gates, asked before the build as well as after it)
    [ -n "$dry" ] || (cd "$S" && python3 -c 'import host; host.host("i9"); print(host.sensors("i9"))') || fail "the study's host or sensor gate refuses this machine"

    # 3. NASM and CMake: the machine's, else pinned ones in the cache
    if ! command -v nasm >/dev/null; then
      n=$cache/nasm-2.16.03
      if ! [ -x "$n/bin/nasm" ]; then
        t=$(mktemp -d "$cache/nasm.XXXXXX")
        curl -fsSL --retry 3 https://www.nasm.us/pub/nasm/releasebuilds/2.16.03/nasm-2.16.03.tar.xz -o "$t/nasm.tar.xz" || fail "could not download NASM"
        echo "1412a1c760bbd05db026b6c0d1657affd6631cd0a63cddb6f73cc6d4aa616148  $t/nasm.tar.xz" | sha256sum -c - || fail "NASM is not the pinned source"
        tar xf "$t/nasm.tar.xz" -C "$t"
        (cd "$t/nasm-2.16.03" && ./configure --prefix="$n" && make -j4 nasm && mkdir -p "$n/bin" && cp nasm "$n/bin/nasm") > "$W/nasm-build.txt" 2>&1 || fail "NASM did not build (nasm-build.txt)"
        rm -rf "$t"
      fi
      export PATH=$n/bin:$PATH
    fi
    if ! command -v cmake >/dev/null; then
      command -v uv >/dev/null || fail "cmake is not installed, nor uv to prepare it"
      m=$cache/cmake-4.5.2
      echo "cmake==4.5.2 --hash=sha256:5e0d6b0a0e2a1feef1d9e6d5b902cc50778adffd5f1b0117981a50da08cb01cb" > "$W/cmake-requirement.txt"
      [ -x "$m/bin/cmake" ] || { UV_CACHE_DIR=$cache/uv uv venv -q "$m" && UV_CACHE_DIR=$cache/uv uv pip install -q --python "$m/bin/python" --require-hashes --only-binary :all: -r "$W/cmake-requirement.txt"; } || fail "could not prepare CMake"
      mkdir -p "$cache/cmake-bin" && ln -sfn "$m/bin/cmake" "$cache/cmake-bin/cmake"
      export PATH=$cache/cmake-bin:$PATH
    fi
    { nasm -v; cmake --version | head -1; g++ --version | head -1; python3 --version; echo "python3 is $py"; } | tee "$W/tools.txt"
    nv=$(nasm -v | sed -E 's/^NASM version ([0-9]+)\.([0-9]+).*/\1 \2/')
    [ "$(awk '{print $1 * 1000 + $2}' <<<"$nv")" -ge 2016 ] || fail "NASM is older than 2.16"

    # 4. the handoff's preparation: inputs, build, build receipt, the study's own tests
    cd "$S"
    timeout 1800 python3 inputs.py fetch || fail "the study's inputs could not be prepared"
    timeout 3600 ./build.sh > "$W/build.txt" 2>&1 || { tail -40 "$W/build.txt"; fail "the study's build failed (build.txt)"; }
    sha256sum -c target/build.sha256 || fail "the build does not match its receipt"
    cp target/build.sha256 "$W/build.sha256"
    python3 -m unittest -v test_study.py || fail "the study's own tests failed"
    awk '/target\/bin\/(upigz-study|parallel|rapidgzip|serial)$/' target/build.sha256 | tee "$W/inputs.txt"

    if [ -n "$dry" ]; then
      cd - >/dev/null
      python3 bench/decoder_study_dry.py local "$S" "$W" || fail "the dry checks failed"
      outcome="DRY: the study built, and its exact checks and damage probes passed at 1 and 4 CPUs (no timing sample)"
      exit 0
    fi

    # 5. real decodes before the attempt: every heldout-docs cell of the i9 grid and every damage probe,
    # through the study's own functions, no timing kept. A fault in the machinery refuses here
    cd - >/dev/null
    timeout 900 python3 bench/decoder_study_dry.py i9 "$S" "$W" || fail "the study's decodes don't run on this machine"

    # 6. the one attempt, as the handoff gives it. Two idle minutes first let the build's heat go.
    # The study's own cap is 45 minutes; the outer limit only frees the machine lock if it hangs.
    sleep 120
    outcome="INVALID or incomplete: the study stopped without a score, attempt spent (see console.log)"
    rc=0
    (cd "$S" && UPIGZ_AUTHORIZED_I9="$freeze" timeout 3600 python3 -u study.py i9 "$W/run") || rc=$?
    if [ -s "$W/run/INVALID.json" ]; then
      outcome="INVALID: $(python3 -c 'import json, sys; print(" ".join(json.load(open(sys.argv[1]))["error"].split())[:300])' "$W/run/INVALID.json"); no score, attempt spent"
    elif [ "$rc" = 0 ] && [ -s "$W/run/report.md" ]; then
      outcome="REPORTED: $(sed -n 3p "$W/run/report.md")"
      cat "$W/run/report.md"
    fi
    exit "$rc"
