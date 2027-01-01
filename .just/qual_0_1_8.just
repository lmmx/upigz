# The next release (pull requests 106, 107 and 110) against published 0.1.7 on the i9, and each change taken out in turn.
# docs/journal/2027-01-01-i9-qual-0.1.8/registration.md. `just bench-i9-qual-0-1-8 1` builds, checks every output and times nothing.
bench-i9-qual-0-1-8 DRY="":
    #!/usr/bin/env bash
    set -euo pipefail
    export LC_ALL=C
    base=target/i9-qual-0-1-8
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
    timeout 3600 python3 -I bench/qual_0_1_8/i9.py "$work" "${flags[@]}"
