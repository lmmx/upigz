#!/usr/bin/env bash
# Source from the repository root. S is scratch, T and G are detached input worktrees.
: "${S:?absolute scratch path}" "${T:?decode-budget worktree}" "${G:?previous grouped worktree}"
export S T G
export R="$(git rev-parse --show-toplevel)/research/front"
export P="$T/research/decode_budget"
test "$(git -C "$T" rev-parse HEAD)" = 36319fbcd16c8531236ad18d2784dff86f743d81
test "$(git -C "$G" rev-parse HEAD)" = 04b9c748844755eecd8cfa618b90923755ff3eda
