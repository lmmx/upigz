# Prospective physical i9 qualification of the 0.1.2 write-coalescing candidate against exact
# released upigz 0.1.1 (docs/journal/2026-12-30-i9-qual-0.1.2/registration.md).
# `just bench-i9-qual-0-1-2 1` builds both binaries and runs all 56 byte-exact checks without timing.
bench-i9-qual-0-1-2 DRY="":
    #!/usr/bin/env bash
    set -euo pipefail
    export LC_ALL=C
    base=target/i9-qual-0-1-2
    work=$base/$(date -u +%Y%m%dT%H%M%SZ)
    mkdir -p "$base"
    mkdir "$work"
    exec > >(tee -a "$work/console.log") 2>&1
    finish() {
      rc=$?
      outcome=REFUSED
      if [[ -e "$work/samples.jsonl" ]]; then outcome=INVALID; fi
      if [[ -e "$work/report.json" ]]; then
        outcome=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["verdict"])' "$work/report.json" 2>/dev/null) || outcome=INVALID
      fi
      if [[ -e "$work/DRY-RUN.txt" ]]; then outcome="DRY: exit $rc (not evidence)"; fi
      echo "$outcome" >"$work/outcome.txt"
      echo "$outcome"
      bash bench/bundle.sh "$work"
      exit "$rc"
    }
    trap finish EXIT
    case "{{DRY}}" in
      "") flags=() ;;
      1) flags=(--dry); echo "Not evidence" >"$work/DRY-RUN.txt" ;;
      *) exit 2 ;;
    esac
    timeout 2100 python3 -I bench/qual_0_1_2/run.py "$work" "${flags[@]}"
