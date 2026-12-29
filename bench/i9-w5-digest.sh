#!/usr/bin/env bash
# The digest of everything that decides how bench-i9-w5 measures and judges, names included: W5's
# plan, timed process and rule, the machinery of bench/physical they stand on, the recipe, the
# corpus fetchers and the registration. (What is measured is pinned apart, in bench/i9-w5.frozen.)
# The frozen file holds the reviewed value, and the recipe refuses to run on another.
set -euo pipefail
cd "$(dirname "$0")/.."
git ls-files -z -- bench/physical bench/physical_w5 .just/i9-w5.just bench/i9-w5-digest.sh bench/bundle.sh \
  bench/qual_corpus.py bench/ci_corpus.py docs/journal/2026-12-27-i9-w5-registration.md |
  LC_ALL=C sort -z | xargs -0 sha256sum | sha256sum | cut -d' ' -f1
