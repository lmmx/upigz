#!/usr/bin/env bash
# Digest of everything that decides how bench-i9-pay-once measures and judges: the adapter, its
# timed process, plan, recipe, corpus makers, and frozen protocol/budget. (Measured crates and
# toolchain are pinned separately in bench/i9-pay-once.frozen.)
set -euo pipefail
cd "$(dirname "$0")/.."
git ls-files -z -- bench/physical bench/physical_w5 bench/physical_pay_once \
  docs/journal/2026-12-28-i9-pay-once-registration.md Justfile docs/reviews/pay-once-87acb042/source-probe.jsonl .just/i9-pay-once.just bench/i9-pay-once-digest.sh bench/bundle.sh \
  bench/qual_corpus.py bench/ci_corpus.py bench/pay_once_corpus.py \
  research/fresh_output_pay_once/qualification/QUALIFICATION_PROTOCOL.md \
  research/fresh_output_pay_once/qualification/plan_frozen.json |
  LC_ALL=C sort -z | xargs -0 sha256sum | sha256sum | cut -d' ' -f1
