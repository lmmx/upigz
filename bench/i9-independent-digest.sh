#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
d=research/perf_interface
sha256sum Justfile .just/{i9-independent,submit}.just bench/{i9-independent-digest,await-submit,run-queue,submit,bundle}.sh \
    "$d"/v5/checks/clock_effect.c "$d"/independent_i9/{README.md,recipe.py,probe.c,test_recipe.py} |
    sha256sum | cut -d' ' -f1
