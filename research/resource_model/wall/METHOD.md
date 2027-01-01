# Trace, price and wall-time audit

## Lineage

[The audit](audit.json) records every registered price's value and units, machine, calibration release, validation SHA, dependencies, changed paths, original status and disposition. It replays all six scaling bundles, the 0.1.5 candidate's two qualification bundles and the published competition. See [series.json](../../../bench/scaling/series.json) for immutable crate and bundle hashes. The original registry remains historical.

| Published | Crate VCS | src tree | Timing consequence |
|---|---|---|---|
| 0.1.0 | 51a7492 | 1ed2a90b | py-0.1.0 at fb52183 and the old model's cb1310f have the same src. The old two-pass single-worker path is gone. |
| 0.1.1 | 365763e | e190cd34 | Direct bypass, output reuse, less header work. The writes study priced this release's small writes on its VM. |
| 0.1.2 | 6a04bee | a3da1538 | Coalescing changed the write schedule. Historical fresh pricing still includes serial placement. |
| 0.1.3 | 5da1c63 | 169468c6 | Demand-zero fresh allocation and parallel direct placement. The old serial full-vector copy, zero fill and simple core ceiling are inapplicable. |
| 0.1.4 | 60b9bd0 | 42c03941 | Stream split pools, direct single stretches, caller head replay. Only the second storage candidate shipped. |
| 0.1.5 | 82faf6d | e41cd979 | Matches candidate d529610 src, version bump in manifests. Compared with 0.1.4 only tokens, replay and tests changed under src. Preserve first VALID: FAIL and recheck VALID: PASS. |

The crate fetched for all new timings was SHA-256 `31a7f4f494d673e5a6b0ca7563d20b3a593e182e91ab995290a008ab4b211197`. The VCS record, raw source files and Cargo.lock were checked. Rust 1.99.1, locked release, ordinary layout, system allocator. [Build script](build.sh) uses no target flags for generic, target-cpu=native for the VM host and target-cpu=x86-64-v3 for v3, including the scaling driver. No JCC, generic wheel or i9-native evidence is pooled into this fit. The VM receipts contain the six executable hashes. Only the scaling driver and published command are timed. The preflight compares the complete output bytes against the generator or independent GNU gzip output in every cell. No production changes, API error-path changes or adversarial-input claims.

## Currency and admissibility

* Of 46 prices, 16 are invalidated, eight stale, six provisional and 16 registry-current. Changed source paths invalidate direct, pass, replay, finder, carry and buffer prices even when a semantic count survives. A registered assumption cannot become a measured coefficient through unchanged paths.
* Six current aggregate v3 wd-256 anchors are diagnostic. Streaming 10-worker wall time times ten includes waiting. CLI less stream and fresh less stream include different bodies and noise. The older revalidated direct rate is specific to its paired 1T result. Recompute from the latest curve instead of adding these to a stage account.
* The nine remaining current prices are old VM machine properties (fault multiplier and drop, two memmoves, three write rates, pipe copy and small CRC). Affinity, reader backpressure, cache residency, allocator history and CPU differ. None transfers here. Drop falls outside the API clock. Prior v3 recipes do not establish binary identity. The unregistered 0.1.0 priors and 0.1.3 stream fit are also quarantined in audit.json, including imposed floors and the negative-design serial replay term.
* [history.json](history.json) inventories every top-level and chunk column in the 24, 78, 384 and 770 historical model rows. Each file is associated with its **baseline** src. Alternative strategies inside are simulations. Preserve shape semantics only after input identification and recount. Keep storage witnesses, Cachegrind and syscall counts under their own build and release. None is time or a physical traffic measurement.

## Counts and the separate counter project

[The reader](counts.rs) uses the existing safe [trace](../src/model.rs) with no production patch. It compares full decoded bytes to independent references, records both default partitions when needed and discards the old schedule. The **ordered** row fields in work.json are:

```
stretch found out literals matches copied stored dynamic fixed raw_blocks sub goon
```

* Work per committed output satisfies out = literals + copied + stored. Literals exclude stored bytes and EOB. Copied is live match length. The old total_symbols includes one EOB per coded block. Commands may include literal-only runs. Subtable hits and continuations remain diagnostic. Dynamic, fixed and stored block totals are checked across partitions. The bare trace cannot certify current search effort, false starts, retries, surplus, OS calls or page faults.
* [audit.py](audit.py) compares 153 wd-256 and 260 Silesia chunk boundaries by output lengths and counts with the existing ledger and both mirrored candidate probes. The ship-m1/m2 diagnostic is a private candidate variant preceding final assertions, not a timed release binary. See [ablation provenance](../../decode_budget/ABLATION.md). The candidate's new ring surplus alone is 1,800,085,560 / 3,832,291,980 logical read-write bytes. Use **either** worker replay or striped replay per job. The old overshoot and zero-fill columns cannot price this loop.
* For several members, project the 1 MiB retry path. A cheap 256 KiB first search can detect another header. Its wasted work and speculative discard are unknown. Horizon partitioning is a model, with exact byte equality checked for this corpus. Using found starts as a proxy for finder intervals can undercount omitted starts. No price is claimed for that difference.
* The optional interface is `python3 counters.py < committed.jsonl`. Each row carries tree, gzip_sha256, decoded_sha256, build (generic/native/v3), contract (stream/fresh/cli), workers, chunk_policy ("default") and a committed object with the eight integers out through raw_blocks above. Keep attempts, allocation, head/worker split, finder work and stall fields separate. This checks agreement only. It cannot silently replace a freeze. No external instrumentation artifact was required. For B1 stage diagnostics use [the separate reader and handoff](HANDOFF.md#reuse-b1-receipts-before-requesting-more-data).

## Projection

All measured times are milliseconds. [model.py](model.py) fits positive effective costs on 150 training cells per build with coordinate search, Huber log-residual loss (knee 0.35) and a 0.08 squared log penalty toward the explicit START scales. Initialization and penalty are priors. Terms are correlated, especially stored traffic and helper overhead. The fitted prices in forecast.json are predictive aggregates. Primitive latencies remain unknown.

1. For each chunk, body = literal × L + match × M + output × U. Counts use millions. Direct 1T bypasses search. A lone stretch on more workers also uses direct service. The call intercept covers setup. Fresh adds a per-output allocation differential. There is no unconditional second output copy.
2. For a pipeline, demand = parallel × body + stored × stored_MB. Split 76.5% tokenisation, 0.6% ordered handoff, 22.9% replay including CRC. These are working shares from the Wikidata isolated candidate probe (201.02, 1.66 and 60.09 ms). They are **assumptions** for other shapes, machines and builds. Head service substitutes for worker replay. A separate CRC diagnostic is never charged again.
3. A completion heap launches pass 1, commits in order, schedules replay ahead of new work, and frees tokens on replay completion. Fresh uses t workers including caller and t+2 tokens. Stream uses up to t helpers, t+clamp(floor(2t/5),1,4) tokens and min(ceil(t/2),6,n−1) worker buffers, at least one. The caller wins an available head, otherwise drains ready outputs in order. Commit is a serial gate that can overlap workers. The model permits an independent gate lane, worker scheduling and tie order are approximations. Wall time per stretch is max(event finish, total service / capacity), plus exposed barriers. Add dependent stretches in order.
4. Best-fit stream buffers get 25% slack on replacement. A used-length high-water proxy charges first touch on growth and releases at delivery. The proxy resets between stretches. Head uses no full worker buffer. Null writes are folded into effective costs. Extra sink cost defaults to zero and can be stress-tested via sink_ms_mb. Real short writes, blocking and write-call counts remain unpriced. CLI adds a fitted launch intercept and compressed MB rate. Fresh uses final ISIZE bounded by 1032C plus 323. Parallel spill joins are serial after replay, priced by the allocation proxy. Exact reallocation, allocator slack, head cache benefit, direct growth and failed-hint fallback remain unknown.
5. VM pool + helper × estimated helpers absorbs fork, finder and contention per parallel stretch. It is neither clone latency nor i9 overhead. On the physical scenario use v3 scaling receipts. Divide measured 1T, 2T and 10T times by the modeled service at unit scale. Interpolate the parallel multiplier between 2 and 10 and keep it fixed above ten. Solve the 20T capacity floor within 10–20 and interpolate the marginal SMT gain. Effective 20T capacity is 11.06 for stream and 11.74 for fresh, including residual contention. Do not interpret these as measured hardware threads. CLI uses stream plus the mean four-anchor time difference scaled by compressed size. Physical launch and finder are folded into the factors. Short files and VM-native shape slopes on Intel are risky extrapolations.

The primary byte-price fit is geometric mean time per decoded MB. The affine baseline uses nonnegative least squares in time space. Both fit each worker count separately. The ideal baseline uses the one-worker rate capped at four VM or ten physical cores. No held-out elapsed time sets these prices. The VM uncertainty factors are empirical and conditional on the small training distribution.

## Earlier predictions, scored separately

The 0.1.3 fresh time error follows from inverting the original throughput cells. MAPE was 8.08% through ten and 14.68% overall with +13.09% overall time bias. For 0.1.5 the frozen 10/20 streaming ratios were 0.9355/0.9329 against 0.8731/0.8772 on attempt one. That is 6.75% ratio MAPE and about half the savings. Recheck ratios were 0.8710/0.8864. The earlier half-transfer choice suppressed the effect.

A **retrospective** full-transfer sensitivity reverses the probe's first-pass, commit and worker replay ratios using the frozen scheduler. It yields 0.8748/0.8671 on Wikidata but 0.9625/0.9560 on Silesia against 0.9356/0.8915. This diagnostic uses both later prices and known measurements. It cannot justify universal full transfer.

**RSS only.** The earlier unshipped candidate had 4.17% median APE. Replaying all eight v2 RSS cells gives 0.27% median and 0.41% mean. The six parallel cells give 0.372% median and 0.542% mean from the rounded committed values (narrative 0.38% and 0.54%). Neither enters a timing score.

## Reproduce with trusted local scratch

Use Python 3.12, GNU gzip and the pinned Rust compiler. From this directory, choose a fresh absolute S with space for the archives, raw files and three Cargo targets. Source data stay outside Git. Run the first command block once. The two qualification helpers fetch only corpus files.

```sh
export S=/absolute/path/to/fresh/scratch
mkdir -p "$S"
curl -fsSL https://static.crates.io/crates/upigz/upigz-0.1.5.crate -o "$S/upigz.crate"
bash build.sh "$S"
(cd ../../.. && python3 -c 'from bench.qual_0_1_5.run import fetch_corpus, Path; import os; [fetch_corpus(k, Path(os.environ["S"])) for k in ("wd-256", "silesia")]')
python3 inputs.py "$S" > "$S/work.json"
cmp work.json "$S/work.json"
curl -fsSL https://www.kernel.org/pub/software/scm/git/git-2.47.1.tar.gz -o "$S/git.gz"
curl -fsSL https://mattmahoney.net/dc/enwik8.zip -o "$S/enwik8.zip"
python3 archives.py prepare "$S" > "$S/archives.json"
cmp archives.json "$S/archives.json"
```

Project new input with an independently decoded reference. The existing safe model reads and decodes the whole file. Restrict this to trusted valid inputs that fit memory. It is an offline estimator, unsuitable for admission control or malformed input. The optional counter bridge cross-checks separately collected observations.

```sh
python3 project.py --trace "$S/counts" "$S/concat.gz" "$S/concat.raw" > "$S/projected.json"
python3 project.py --name concat > "$S/known.json"
```

These two JSON documents should compare equal after parsing. For the archived matrix, replaying uses no network or i9. To repeat the *measurement* on the original VM with unchanged binary hashes and machine metadata, use new output files. A rebuild with different paths or linker can give a different digest. It needs its own calibration and new freeze. Never replace this study's raw data.

```sh
python3 measure.py "$S" train "$S/new-training.jsonl"
python3 measure.py "$S" test "$S/new-test.jsonl"
python3 archives.py measure "$S" "$S/new-archives.jsonl"
```

A different VM can use train with its own receipts in a separate study copy. The frozen script checks the specific CPU quota. Retain that check for this replay. The physical procedure is in [HANDOFF.md](HANDOFF.md).
