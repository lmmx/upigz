# Where does the W6 chunk choice reverse?

This is a **post-freeze diagnostic** on the analysis VM. The two
mistakes on `test5-noise` are already known. The prices, calls, scores,
confidence intervals and study denominators remain as published.
No diagnostic wall, counter or intervention will set a price. No
workstation job or queue modification is involved.

## Before collecting

Use the [collector](chunk_probe.py) on all five existing four-thread
streaming W6 comparisons of 256 KiB against 1 MiB. The sixth input,
`test5-repeats`, takes the direct single-thread bypass at 1 MiB. It has
no matching W6 pair. Use the same two builds as the six-input study
as controls. Build two more with the same flags and source revision
in a temporary directory, changing only the **driver**. Save fields of
the existing W6 RunStats after each timed call and print them after
the hashed call. Add no clocks inside the decoder. Publishing the
counters changes the compiled program. Check the effect on both
absolute time and the ratio before interpreting the phase breakdown.

Use three additional seeds (15227, 17239, 21757) to make four stored
inputs each. No new forecasts or scored positions use these inputs.

* **Ordinary** uses 6 MiB of pseudorandom data with the original
  level-zero compressor. This tests the repeatability of the direction.
* The other three have identical output per seed, 960 bytes shorter,
  192 stored blocks and 96 stripes of 65,536 compressed bytes each.
  Two five-byte block headers per stripe leave 65,526 payload bytes.
  Use lengths 32,763 and 32,763 for an ordinary stripe, or 32,768
  and 32,758 for a stripe triggering direct output. The first block
  in each stripe starts at the same compressed offset in all three
  versions. This preserves chunk boundaries and both input and output
  sizes. Check the 24/6 chunk counts and exact output identities.
* **Immediate** uses a trigger in every stripe. **Delayed** uses it
  only at index 2 modulo 4. **Tokens** has no trigger. The
  [stored-block path](https://github.com/lmmx/upigz/blob/15649f7fc58b0f9084284c0b9db5b4b7fe17ee64/research/w6_retained/src/tokens.rs#L797-L818)
  recognizes a full 32 KiB history overwrite. After direct chunk
  zero (C0), expected prefix bytes per chunk are 0, 131,052 and
  the entire chunk respectively. The treatment changes both how
  much work is tokenized and the amount of direct output. It cannot
  distinguish every copy, allocator, CRC and synchronization cost.

Shuffle the 17 files and the eight size, layout and driver combinations
within each using seed 150187. Mirror each full block. Use 16 complete
blocks, eight independent block orders. Every timed process has two
warmups, three timed calls on shared scratch and one untimed hash.
Check SHA-256 in all 136 cells first and check length and short hash
every time. Keep all 2,176 timed processes, including any with quota
events. Record source, binaries, host, input and schedule digests.
Abort on any mismatch or incomplete run.

## Reading the results

For each layout and driver, take the ratio of medians R = time(1 MiB) /
time(256 KiB). R below one means smaller chunks lose. Report the change
in R between drivers. Examine the same ratio across encodings within
seed. Report paired intervals from 4,096 resamples of eight complete
block pairs, preserving both sizes, both drivers, all calls and all
encodings within each draw. Use the 2.5th and 97.5th percentiles, with
no multiple-testing correction. Distinguish resolved changes from
changes in central sign.

For the reporting build, partition each API wall into three elapsed
intervals. Use the decoder's own integer microseconds from entry to
publishing the plan (finder, including the initial scan and worker
start), its duration of the caller's direct C0, and the remainder
of the wall. The remainder includes setup, pipeline completion,
joins, verification and rounding. Workers can run during C0.
Use the [source boundaries](https://github.com/lmmx/upigz/blob/15649f7fc58b0f9084284c0b9db5b4b7fe17ee64/research/w6_retained/src/pipeline.rs#L1247-L1564).
Report medians and their nonadditivity separately. Subtract the
1 MiB value from 256 KiB in microseconds. Check where the sign and
magnitude change. Counts of condition-variable waits and wakes are
descriptive only. Use no process CPU readings to partition the wall.

Replay the original ten central forecasts from sealed prices. Capture
the plan publication and direct C0 completion times through references
to already scheduled jobs. Verify each full wall against the freeze
before comparing intervals. Use no fit, retiming or new decision rule.
