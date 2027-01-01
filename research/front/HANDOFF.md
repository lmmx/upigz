# Exact-head handoff

**Disposition on 1 January 2027 — negative, closed at 60 minutes.** Retain both implementations for inspection only. Neither is recommended for merging, workstation review, registration or physical execution. Any future contender needs fresh evidence, independent review of its exact head and a registered normal qualification before any i9 run.

## Source identity

| Role | Commit | Git tree at src |
|---|---|---|
| Published 0.1.5 | [82faf6d60cc887c1d3dec695ffca30dd523f5ca1](https://github.com/lmmx/upigz/tree/82faf6d60cc887c1d3dec695ffca30dd523f5ca1) | `e41cd979e57fbaff517f6beaa05e81945743b290` |
| Cursor, branch source | [332f94582a900d7c9b8258124e5525d2db51e9d5](https://github.com/lmmx/upigz/tree/332f94582a900d7c9b8258124e5525d2db51e9d5) | `99cc54da7b49f2056a6b6f3f058e735195349813` |
| Runway, raw label cand | [6c0ac33f586925d9012a4802794a25721fc17b98](https://github.com/lmmx/upigz/tree/6c0ac33f586925d9012a4802794a25721fc17b98) | `7fab834f0bc3727cea050fdb0577cda872b58567` |

The screening builds were Git archives of the two full heads and the verified published crate. The latter has SHA-256 `31a7f4f494d673e5a6b0ca7563d20b3a593e182e91ab995290a008ab4b211197`. [Build log and executable hashes](data/build.log) · [host and corpus](data/host.txt) · [individual Git blobs](data/scope.json).

Each measurement belongs to a complete source snapshot. The final cursor commit alone is an incremental change on runway. To inspect either full delta use `git diff v0.1.5 <commit> -- src tests`. Only [tokens.rs](../../src/decode/tokens.rs), [replay.rs](../../src/decode/replay.rs) and their two private test modules differ. The two finalists differ from one another only in tokens.rs. They share the replay optimization. None of the whole-process result can be assigned to the front end alone without a separate control. See [isolated pricing](PATH.md) and [controls](WORK.md).

## Evidence identity

The complete measured data are pinned at [cb60145daaf13ad9ba718de63a89de3e4d6aad83](https://github.com/lmmx/upigz/tree/cb60145daaf13ad9ba718de63a89de3e4d6aad83/research/front/data). The covering report and handoff on `research/015-parallel-front` retain that data tree and the cursor source. The data tree is `8e44e9244b600e8f22ca9c3ef09c28ae3b585f4f`. The [194-file manifest](SHA256SUMS) has SHA-256 `aa4e534b1f66cc7e9d316726428405588ffe508df9510c02b9883faf57bb01af`.

| Decision | Record |
|---|---|
| Starting point and stopping rule | [aff8295](RULE.md) |
| Initial price before prototypes | [d4b3161](FORECAST.md) |
| Development cuts | [first](FIRST.md) · [second](SECOND.md) · [all results](WORK.md) |
| Both sources and full process plan frozen | [0285bc080a82ebba44ebbadb3c8790347b448b76](https://github.com/lmmx/upigz/blob/0285bc080a82ebba44ebbadb3c8790347b448b76/research/front/SCREEN.md) |
| Timing outcome, all rows retained | [9d3e43e16bb6379063de6e58143feba14bc5347f](https://github.com/lmmx/upigz/blob/9d3e43e16bb6379063de6e58143feba14bc5347f/research/front/READBACK.md) |
| 60-minute assessment | [2845b04dca4a53fe92d0c488db58e0be76c1747e](https://github.com/lmmx/upigz/blob/2845b04dca4a53fe92d0c488db58e0be76c1747e/research/front/CHECKPOINT.md) |

## Boundaries checked

* The independent direct candidate [8010a06f316e0f77e3f6c04eae04d3ae2899ada1](https://github.com/lmmx/upigz/tree/8010a06f316e0f77e3f6c04eae04d3ae2899ada1) has the source of 6fd61ca35d8cc0e68f64bc3b33c62921c3dc6c66. Its only changed production file is direct.rs. This experiment uses the published blob `9169b68036b06944034595e213450888f144532c` throughout. Results here say nothing about qualification of that other head.
* [#98](https://github.com/lmmx/upigz/pull/98) advanced from ae566e455cc33c95a3b7826bc91875f8394ddbc8 to [10d80c736490589e12625d4c8a3f99ad8dca9638](https://github.com/lmmx/upigz/tree/10d80c736490589e12625d4c8a3f99ad8dca9638) during the study. Both source deltas are disjoint. Upstream advanced from 3ef810bc7281f93f2b152947dc9a44187fe03e63 to dc81e616086d3bffbe26ee3fe453d9fcd21707c9 with the same release source tree. [Executable separation checks](scope.py).
* No direct or shared-table edits, startup or allocator change, queue or chunk-size adjustment, huge-page intervention, change to Cargo files, qualification recipe, readiness marker or workstation interaction. All research support files live under this directory.

## Reproduce and verify

[Full instructions](METHOD.md) cover a fresh checkout, the extra input objects, raw collection and the offline audit. The audit was exercised in a separate single-branch clone downloaded from GitHub, with the documented dependencies fetched. After that preparation, run from repository root.

```sh
test "$(git rev-parse HEAD:src)" = 99cc54da7b49f2056a6b6f3f058e735195349813
test "$(git rev-parse HEAD:research/front/data)" = 8e44e9244b600e8f22ca9c3ef09c28ae3b585f4f
bash research/front/audit.sh
```

The checks establish consistency of the evidence. They leave the negative findings intact.
