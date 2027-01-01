#!/bin/bash
set -euo pipefail
: "${LAB:?}"
R=research/fresh
cp -r "$LAB/../upigz-0.1.5" "$LAB/flow"
python3 "$R/probe.py" "$LAB/flow"
python3 "$R/flow_probe.py" "$LAB/flow"
bash "$R/build.sh" "$LAB/flow" flow D
