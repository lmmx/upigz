# First screen, 31 December 2026

All measurements in this directory are diagnostic except the replays of existing physical runs. VM with four CPUs of quota, runner and children confined to CPUs 0–3 to avoid quota bursts. Cold processes, pinned Rust 1.99.1, unmodified [History API driver](../../bench/scaling/driver.rs) and [qualification launcher](../../bench/qual_0_1_4_v2/launch.c). Compare the whole output with the digest-verified decoded file for every arm and cell before timing, then write to /dev/null. The grouped random order is mirrored for each pair. Each log ratio gets averaged with its mirror before the 95% Student interval. CPU time is for the process lifetime only. RSS covers the whole process. High variance at oversubscribed counts makes these screens unsuitable for adoption.

In [D](evidence/copies.jsonl) and [J](evidence/copyJ.jsonl) the first formulation used variable-index forward copies. A masks the speculative load in the handoff, B copies two 16-element vectors in Pass 1 and C one 32-byte vector in replay per turn. On 20T D the A, B, C, BC and ABC wall ratios were 0.979, 0.982, 0.962, 1.010 and 0.958, all intervals spanning one. BC and ABC on J gave 1.021 and 0.979. Reject the variable-index pair. A on its own has little wall evidence but the service time in the combined build was 1.70 vs 4.55 ms and 2.98 vs 12.14 ms for Wikidata and Silesia respectively.

The next formulation restricts both copy loops to one fixed span at the match boundary. This removes per-vector range checks in the generated wide path. No extra buffer, predicated marker select as in A. [Paired data](evidence/span.jsonl) gave the following ratios with both layouts.

| Threads | Ordinary D | JCC control J |
|---:|---:|---:|
| 4 | 0.901 [0.860, 0.943] | 0.891 [0.826, 0.962] |
| 20 | 0.928 [0.887, 0.971] | 0.974 [0.923, 1.027] |

Sustained direction at 4T but insufficient assurance at 20T. Keep this as an ablation. Next test the bookkeeping at the rewind boundary and the trade between more overcopy and fewer length decisions, checking the 288-element bound even on a 258-symbol match. Require matched D and J evidence and all guards before proposing a physical run.
