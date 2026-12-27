#!/usr/bin/env bash
# The digest of everything that decides how bench-i9-physical measures and judges, names included:
# the machinery, its registered plan, the recipe, the corpus fetcher and the registration.
# bench/i9-physical.frozen holds the reviewed value, and the recipe refuses to run on another.
set -euo pipefail
cd "$(dirname "$0")/.."
git ls-files -z -- bench/physical .just/i9-physical.just bench/i9-physical-digest.sh bench/bundle.sh \
  bench/qual_corpus.py bench/ci_corpus.py docs/journal/2026-12-27-i9-physical-registration.md |
  LC_ALL=C sort -z | xargs -0 sha256sum | sha256sum | cut -d' ' -f1
