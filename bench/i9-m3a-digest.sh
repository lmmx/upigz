#!/usr/bin/env bash
# The digest of everything that decides how bench-i9-m3a measures and judges, names included: its
# plan, timed process and rule, the machinery of W5 and bench/physical they stand on, the recipe, the
# corpus makers and the registration. (What is measured is pinned apart, in bench/i9-m3a.frozen.)
# The frozen file holds the reviewed value, and the recipe refuses to run on another.
set -euo pipefail
cd "$(dirname "$0")/.."
git ls-files -z -- bench/physical bench/physical_w5 bench/physical_m3a .just/i9-m3a.just bench/i9-m3a-digest.sh \
  bench/bundle.sh bench/qual_corpus.py bench/ci_corpus.py bench/m3a_corpus.py research/w5_candidate/scripts/w5_corpus.py \
  docs/journal/2026-12-27-i9-m3a-repaired-registration.md |
  LC_ALL=C sort -z | xargs -0 sha256sum | sha256sum | cut -d' ' -f1
