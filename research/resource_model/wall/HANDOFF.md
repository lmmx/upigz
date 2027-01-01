# Draft for independent physical review

No dispatch, ready tag, reservation or queue edit accompanies this branch. The direct-decoder and thread-start qualifications take precedence. This draft concerns 0.1.5 alone. It has never run on the i9. Review and register a separate research recipe under the workstation rules before any physical timing.

## Review target

* Pin the branch commit containing this document, the freeze d9984e9296b9712b43783be8d76fcab7b9b09484 and forecast SHA-256 1b458d276b38e9f43d2d244b5e9c8ba527c86de76301e42fc1ce008a21af2099. Record the recipe head, command, complete toolchain and linker versions, lscpu, kernel, THP setting, build logs, binary digests, checks, samples and health log. Keep the immutable receipt and digest with the independent review. No production or adoption gate follows from this test.
* Use the published crate with Cargo.lock and system allocator. See README for build and corpus commands. Use the ordinary layout at each target (generic, native and v3). No JCC perturbation, trace binary, pipe, drop timing or explicit chunk size. Native must be compiled **on the i9**. An EPYC-native executable is inappropriate. Compare the generated work file byte-for-byte before timing.
* Use the shared i9-10900K protocol's placement and health requirements. The draft imports its machine check, requires the same compiler, tests full bytes before timing every split, records per-launch telemetry and rejects governor changes, throttle increments, missing sensors, quota or 90 °C. Keep a failed run. Stop for a changed binary, missing row, wrong hash, nonzero exit or output mismatch. An independent reviewer should verify archive/build identity and any registered external controls, including A/A, before accepting results. This draft has no duplicate-binary A/A or submission logic.
* For **the frozen transfer test**, run the seven TEST files once as a study. There are 315 byte checks and 3,150 timed launches. Reuse the five seeded mirrored blocks, one launch per cell per half, geometric means and paired intervals from PLAN.md. Freeze nothing further after seeing even one observation. Score all cells including the high-expansion and concatenated cases, plus separate generic, native and v3 results. The primary comparison is absolute mean relative error versus the v3 wd-256 bytes rate and simple scaling. Treat the latter two as v3 reference baselines for every build. The only calibrated physical build is v3. Report high-worker bias, measured directions and unresolved counts. Physical prediction coverage remains unknown. No VM interval transfer.
* **Separate calibration option** for a later model revision. Collect only TRAIN (450 checks, 4,500 timings) with the same matrix. Never feed physical TEST into a fit. Replace the VM shape prices only after checking rank, fit stability across whole-file deletions and perturbation from any separate diagnostic. Use a new freeze and new untouched files for prospective claims if TEST has been opened. Include wd-256 and Silesia at all five counts under the same build and API boundaries in a separate registered anchor study if new build scaling is required. Existing timing for both corpora makes those repeat checks retrospective. No prior for per-helper startup, isolated page faults, spill, syscall latency or SMT per stage is validated on the i9.
* Required follow-up for attribution. Pair verified unmodified and instrumented binaries on calibration inputs. Compare per-stage counts using counters.py, keep probe perturbation visible and never substitute traced elapsed time for the unmodified target. For isolation vary worker count at **fixed** chunk size as a separate diagnostic. Automatic 4→10 changes both placement and partition. Compare terminal null delivery to a matched in-memory sink, and record spill copy volume, output high-water reuse and helper starts before fitting their separate prices.

The following are payload commands for a future registered wrapper, from this directory. They have no scheduling or approval semantics. Use fresh destinations. Only the selected study would run. The calibration receipt is intentionally outside the frozen transfer scorer.

```sh
python3 physical.py "$S" "$S/physical.jsonl" --registered-study physical
python3 score.py --physical "$S/physical.jsonl" > "$S/scored.json"
# Separate option
python3 physical.py "$S" "$S/calibration.jsonl" --registered-study calibration
```

The physical and calibration logs need their same-name .health siblings. Recheck with the exact source and externally verified manifest. In the scored JSON, prospective_i9 is populated only for the physical TEST path. Use physical.py for the health-gated receipt. The lower-level VM runner alone lacks these records.

## Reuse B1 receipts before requesting more data

The producer at [2ce5af9](https://github.com/lmmx/upigz/tree/2ce5af9711542ce1b470580b0a7497f1277223c4/research/stage_probe) exposes **stage diagnostics** rather than DEFLATE semantic totals. Its published matrix covers wd-256 only, v3, nine counts and three contracts. Preserve its own registration. Do not repeat those measurements as part of B2. Its stock API driver has extra clock boundaries and CLI includes the launch boundary. Only compare stock with the 0.1.5 published curve as a diagnostic of run and caller effects.

After independent review, run B1's exporter from its verified checkout on the receipt. It checks the manifest, source, build, health and raw traces. Supply that output, never an unverified summary, to this consumer.

```sh
python3 "$B1/research/stage_probe/export.py" "$RECEIPT" > "$S/stages.json"
python3 stage_bridge.py < "$S/stages.json" > "$S/diagnostic.json"
```

The consumer verifies scope and A/A bands for all nine worker counts, then joins the 15 stock timing cells with frozen v3 predictions and published time. It keeps detailed clock perturbation, exclusive stages, mixed wall buckets, gaps, sham contrasts and placement contrasts separate. No automatic repricing. A failed A/A or dry receipt is ineligible. Missing PMU and scheduler coverage stays missing. Perturbation outside B1's ±5% interval rule permits sensitivity analysis alone.

Use pass1 against token work, commit/window against the ordered gate, and replay plus nested checksum against replay service. Keep placement, delivery, idle, lock and CPU residuals visible. Stage CPU or concurrent spans cannot be added to wall time. Do not add overlapping stall events or infer a benefit from a fixed miss latency. A sham contrast challenges our exposure ranking only after checking monotonicity and dose precision. Added delays need not predict equal savings from removing work.

The adapter was exercised with the producer's real 346-arm design and **synthetic** observations (scheduler unavailable, incomplete PMU). It yielded 15 control comparisons, 34 dose and 6 placement contrasts. No B1 hardware values were available or used for model fitting.
