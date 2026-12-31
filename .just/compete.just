# Published upigz 0.1.3 beside the gzip decoders that 0.1.0 met on the i9, at every worker count from 1 to 20: one registered attempt.
# docs/journal/2026-12-31-compete-0.1.3/registration.md. `just bench-i9-compete-0-1-3 1` checks everything and times nothing.
bench-i9-compete-0-1-3 DRY="":
    #!/usr/bin/env bash
    set -euo pipefail
    export LC_ALL=C
    base=target/i9-compete-0-1-3
    work=$base/$(date -u +%Y%m%dT%H%M%SZ)
    mkdir -p "$base"
    mkdir "$work"
    exec > >(tee -a "$work/console.log") 2>&1
    finish() {
      rc=$?
      outcome=REFUSED
      if compgen -G "$work/*-*.jsonl" >/dev/null; then outcome=INVALID; fi
      if [[ $rc == 0 && -e "$work/cells.json" ]]; then outcome="COMPLETE $(tr -d '\n' <"$work/cells.json")"; fi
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
    timeout 21600 python3 -I bench/compete/i9.py "$work" "${flags[@]}"

# Untimed: fetch that comparison's three input files into the cache, checked against their digests, before the run needs them. It takes the machine lock, so it never shares the workstation with a timed run.
i9-compete-inputs:
    #!/usr/bin/env bash
    set -euo pipefail
    lock=${XDG_STATE_HOME:-$HOME/.local/state}/workstation/queue.lock
    mkdir -p "${lock%/*}"
    exec 9>>"$lock"
    flock -n 9 || { echo "a workstation run holds $lock: try again when it ends"; exit 1; }
    python3 -I bench/compete/i9.py --inputs
