#!/usr/bin/env bash
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
export S="${S:-/tmp}"
source research/front/env.sh
test -s "$R/SHA256SUMS"
python3 "$R/verify.py"
