# Local fresh-output experiments

See [PLAN.md](PLAN.md) and the chronological [log](LOG.md).
[The records](https://github.com/lmmx/upigz/tree/research/m3a-fresh-local-evidence)
are local diagnostics. They carry no physical verdict. In particular
`heldout-docs` is a selection workload here.

## Reproduce a round

Use a new absolute directory for each experiment. Run at the recorded
harness revision from the source checkout, with the pinned Rust toolchain,
cached dependencies and the five gzip files in `target/i9-qual/corpus`.
The corpus commands are `python3 -I bench/qual_corpus.py fetch target/i9-qual/corpus`
and `python3 -I research/w5_candidate/scripts/w5_corpus.py fetch target/i9-qual/corpus heldout-docs`.
The measured code is exported directly from its git commit. Neither the
control source nor the physical child in the checkout is edited.

```bash
L=bench/fresh_climb
taskset -c 0-3 python3 "$L/measure.py" /tmp/example-r3 9512db0 \
    --set screen --seed 2903 --pairs 20 --prev b0d56bc
python3 "$L/analyze.py" /tmp/example-r3
```

For the other rounds use `inputs.json`'s cand, seed, pairs and optional
prev. Use `--set target` for the three problem cells, `screen` for those
plus source and wd-64 at 20 threads, `guard` for the twelve fresh cells
or `validate` for the twelve cells with no extra decoders in the child.
The latter is the unmodified physical executable source. Extra arms for
exploration are whole earlier versions of the research crate linked in
the same binary. Each gets four characters on the command line. The
remaining controls are `base` (fb898e1), `ctrl` (qualified composed M3a
with the R192K ring) and `same` (a second invocation of the candidate).
The private build uses the same locked registry packages. All children
check the decoded length. Each arm must also agree with gzip's decoded
SHA-256 before measurement and the pinned output hash on every call.

Each sample is a fresh process. The API starts with padded input and
includes the output allocation and verification. Output hashing is
outside this timing. Release is timed after hashing. Rotate permutations
of all arms over complete cycles of pairs, run each permutation in both
directions and shuffle pairs across cells and layouts. The reported
ratio is the geometric mean of the within-pair time ratios. The unit of
a pooled interval is one mirrored pair averaged in log space over both
layouts. Each layout-specific interval uses only that layout. These
exploratory two-sided 95% Student intervals make no correction for
selection. Check the identical-copy estimates alongside every comparison.
No outlier deletion, prespin or i9 validity inference. The four bound
vCPUs oversubscribe both thread counts of interest. Per-process CPU
accounting is unreliable with short-lived workers.

## Separate diagnostics

- `phases.py NEW_DIR fb898e1 18` and `phases.py NEW_DIR b0d56bc 10`
  instrument the early versions. Use the harness at 23b543f.
- `overlap.py NEW_DIR 9512db0 16` (d9c968e) records interval intersections
  on different workers, including failed token work. It checks that
  every search ran exactly once. Pass just the directory to recompute.
  All these spans include preemption and logging effects.
- `screen_check.py NEW_DIR d4c07dd` compares every actual dynamic search
  in the five 20T cells to the original nibble finder in a disposable
  build. The entries in intervals.jsonl are [start bit, stop bit, new
  result, old result]. The largest u64 represents no hit.
- `extra.py NEW_INPUTS` prepares separate validation data using pinned W5
  corpus code and the previous 1,027-member construction. For ELF have
  origin/research/w5-bench-data locally. Then use `--inputs NEW_INPUTS`
  with `--set extra` or `--set small` on measure.py. Small omits the
  quadratic reference. Neither set enters a physical plan.
- R7's `--interaction --set screen --prev d4c07dd` adds `step` (R1)
  and `join` (R3). Run `interaction.py ROUND_DIR` for the four paired
  mechanisms. It verifies the main summary before computing the contrasts.
  Both the ordinary and aligned comparisons retain the original pair identities.
- `parity.py NEW_DIR SELECTED_REV NEW_INPUTS` uses the same two
  decoders throughout, the selection and fb898e1. Check all bytes
  against gzip and compare counts. Exercise both APIs including
  reused streaming scratch across thread counts. No prices.
- R9's `--set continuation --prev b6ef9ff` compares removing early
  continuation. It adds four-thread diagnostics on docs and binary
  at 1024 and 256 KiB respectively. These are local cases only.
- For the R6/R9 mechanism check use `overlap.py NEW_DIR REV 10` at
  this log's selection revision. Compare the longest start, over both
  the initial job and any extension on the same worker. This is still
  a trace containing waits and preemption. No speed ratio uses it.
- `bash bench/fresh_climb/verify.sh NEW_DIR` checks the selected checkout
  against the original physical machinery digest and corrected source,
  runs the root spectest and two release test suites, and checks for
  additional Clippy diagnostics. The archived logs exclude build trees.
- See LOG.md for the final comparison sizes and seeds. After `--set
  validate`, use `--set guard --recheck VALIDATION_DIR --pairs 80 --seed
  2994` for a separate diagnostic if called for. It selects all indicated
  cells from the completed summary and records that summary's SHA-256.
  Never pool this comparison with confirmation.
- R9b uses `--set binary --prev 9c6d4ec` with R6 as candidate and
  copy. This reverses their code placement roles relative to R9. All
  cases use 256 KiB. No new thread-count rule is fitted to these data.
