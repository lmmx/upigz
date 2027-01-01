#!/bin/bash
# Offline readback of checked-in measurements.
set -eu
cd "$(dirname "$0")"
for stage in base isa repeat dep profiles short library packaged wide/registry wide/library wide/packaged wide/identical; do
    case "$stage" in
        wide/identical) reps=32 ;;
        isa) reps=10 ;;
        repeat|*library) reps=16 ;;
        *) reps=12 ;;
    esac
    echo "$stage"
    python3 report.py "${stage#wide/}" "evidence/$stage.csv" "$reps"
done
for f in phases short-phases; do
    echo "$f"
    python3 phase_report.py "evidence/$f.csv"
done
