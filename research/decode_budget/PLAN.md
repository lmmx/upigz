# Useful parallel decode on 0.1.4

31 December 2026, before candidate data. [Channel decision and queue request](https://github.com/lmmx/upigz/pull/2#issuecomment-8259439664). Reassess by 17:49 UTC.

Use the published crate at `60b9bd0daeb3bf150b7c112d695e2f9827177b10`, source tree `42c039410346dfc212b951bae6ebfaad0919d281`, SHA-256 of the package `3cd7e839685e195d6ec2f31073d9511a1b0611f4f63b76ebf412e81fa5279107`. Source and lockfile agree with the tag. The release driver calls ordinary `Decoder::decode_to` with stdout redirected to /dev/null, cold decoder, one process per call, 20 threads. Use the exact [two input and decoded hashes](../../bench/qual_0_1_4_v2/protocol.py). No changes to scheduling, stream delivery, input, history, CRC, chunking, allocation or the single-worker direct path.

## Physical anchor

`physical.py` checked the three archives, manifests, machine and health, outputs and exact scorer replays. See [readback](evidence/physical.json). Attempt 1 remains VALID FAIL, v2 VALID PASS and History VALID. The v2 candidate preceded the portable atomics repair and doc fixes. Its call-window CPU and RSS are evidence for the mechanism. The public 0.1.4 package is the comparison arm.

* History 20T gives 268,385,295 / 9.354219100 = 28,691,363 ns. Need at most 26,838,529.5 ns, a saving of 1.852833 ms (6.458%). 16T is only 0.125 ms behind 20T.
* v2 20T took 28.599 ms and averaged 451.53 CPU-ms, 15.78 CPUs active, 67.96 MiB median peak. At unchanged occupancy the History gap corresponds to 29.25 CPU-ms. The same CPU saving could be hidden in a wait for an earlier chunk or an output slot. At 10T the respective v2 figures are 32.060 ms, 300.38 CPU-ms, 9.36 CPUs, 59.38 MiB.
* The receipts give no timestamps inside a chunk. Stage exposure below is an estimate. Neither multiplying the time of one core by 1/20 nor adding isolated savings measures the critical path.

## Counts and service demand

`ledger.sh` runs the existing resource counter on each exact gzip against a full decoded reference. Use only the stream-invariant and match counts and the ring traffic for the unchanged kernel. The old model's scheduling, output zeroing and cap fields belong to 0.1.0. All fourteen storage witnesses passed. The 0.1.4 [stage probe](stages.rs) verifies every chunk against that reference through both replays, including CRC, ISIZE, outgoing window, chunk boundaries, and the absence of recovery. Then it measures service separately on an EPYC 9V74 VM (4 CPU quota). Timings are diagnostic. Head service uses a sink and CRC alone re-reads hot bytes, neither enters an end-to-end score.

Wikidata has 153 chunks, 7,632 dynamic blocks, 22,325,282 literals and 9,672,603 matches covering 246,060,013 bytes. No false starts. The two token lanes carry 61,016,146 bytes one way. The symbolic ring rewinds 4,034 times (529 MB read plus write total). Of 4,980,736 resolved symbols 2,192,352 are markers. Median of five summed isolated rounds in ms was 241.45 for Pass 1, 4.55 for ordered handoff, 80.36 for replay including CRC, 85.40 for striped replay instead, 5.32 for a separate CRC probe, 0.06 for combine. The finder cost 14.68 ms on one core before parallelism. Silesia has 260 chunks and 17,971,223 matches, of which 12,771,979 have length 3–8.

## Prospective prices

`price.py` replays per-chunk medians with the 0.1.4 worker count, bounded token and output slots (24 and 6 at 20T, 14 and 5 at 10T), ordered commits holding the lock, worker replay priority and in-order release. Use 83/91/96% of v2 call CPU as the service budget, vary relative replay price 0.9/1/1.2 and who wins head ties. Charge the full residual of the observed History wall to untouched costs including finder, startup, faults and stalls. These scenarios are sensitivity checks, with no claim to identify exact i9 stage costs. A different event order can change the critical worker. The [ranges](evidence/sensitivity.json) are extrema across assumptions, not confidence intervals.

| Intervention | 20T wall saved, ms (range) | 10T median, ms |
|---|---:|---:|
| 10% shorter Pass 1 | 1.46 (0.64–1.94) | 1.97 |
| Half the handoff | 0.39 (0.23–0.62) | 0.30 |
| 20% shorter replay | 1.16 (0.91–1.91) | 1.40 |
| Price of all isolated CRC time, diagnostic only | 0.57 (0.30–0.88) | 0.51 |
| 8% shorter Pass 1 and 15% shorter replay | 2.21 (1.88–2.75) | 2.57 |
| Both plus half the handoff | 2.63 (2.19–3.15) | 2.94 |

1. **Match copies in both passes.** Replace the split-history/overlap decision tree with forward, fixed-width groups. At distance at least 16 in Pass 1 or 32 in replay, a group of that width can always read prior output. Repeat in order, including overlap. 96.1% and 91.8% of matches qualify respectively. Remove the branch at 16 in Pass 1 with a second fixed group if its extra traffic pays. Target the paired price above. Charge overcopy, checks, long tails and the higher density of short Silesia matches.
2. **Window selection.** A masked, in-range index and select can replace per-symbol unpredictable branches without a larger summary. Test independently for a 50% service reduction. It has to earn its place beside another change.
3. **Pass 1 token emission.** If copies alone fall short, hoist literal/command cursor bookkeeping to stripe boundaries, or simplify the dependency chain from decoded fields to the token. Break-even alone is roughly 15% of Pass 1. No new reservation, full-output scratch or changed replay contract. Defer a second entropy pass and demand-chasing schemes given persistent markers and a 61 MB compact stream.

For each meaningful step, verify bytes before timing, then screen matched ordinary public calls, alternating order, in the release and JCC-control layouts. Use separate process peak RSS. Check both corpora, fresh output and 10T on survivors. Require the kernel effect to survive layout and the larger test. Reject unsupported 20T projections, noise, error changes and disproportionate losses. VM timing on oversubscribed threads cannot qualify. Only a reviewed frozen physical attempt may support integration.
