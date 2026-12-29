# Separate M3a fresh-output guard (docs/journal/2026-12-29-m3a-fresh-qualification.md). One attempt. DRY=1 checks the machinery only.
bench-i9-m3a-fresh DRY="":
    #!/usr/bin/env bash
    set -euo pipefail
    start=$(python3 -I -c 'import time; print(time.monotonic())')
    entry=bench/physical_fresh/qualification.py
    case {{quote(DRY)}} in
        1) flags=(--dry) ;;
        "")
            flags=()
            if grep -q '"status": "held"' bench/i9-m3a-fresh.frozen; then
                echo 'HOLD. No physical release or dispatch.' >&2
                exit 2
            fi
            ;;
        *) echo "DRY is 1 or empty" >&2; exit 2 ;;
    esac
    base=target/i9-m3a-fresh
    mkdir -p "$base"
    out="$base/$(date -u +%Y%m%dT%H%M%SZ)"
    mkdir "$out"
    finish() {
        status=$?
        trap - EXIT
        echo "$status" > "$out/exit-status.txt"
        if [[ "$status" != 0 || ! -s "$out/outcome.txt" || ! -s "$out/scored.json" ]]; then
            echo "INCOMPLETE. No result. See console.log." > "$out/outcome.txt"
            status=1
        elif grep -q '^INVALID' "$out/outcome.txt"; then
            # The scorer completed but the measurements are invalid.
            status=1
        fi
        if [[ ! -s "$out/toolchain.txt" ]]; then
            (rustc -vV; cargo -V) > "$out/toolchain.txt" 2>&1 || true
        fi
        python3 -I "$entry" seal "$out" || status=1
        bash bench/bundle.sh "$out" || status=1
        exit "$status"
    }
    trap finish EXIT
    # Close the console before checksumming it. The deadline includes preparation.
    left=$(python3 -I -c 'import sys,time; print(max(.001,3600+float(sys.argv[1])-time.monotonic()))' "$start")
    timeout --kill-after=5 "$left" python3 -I -u "$entry" attempt "$out" --start "$start" "${flags[@]}" 2>&1 | tee "$out/console.log"
