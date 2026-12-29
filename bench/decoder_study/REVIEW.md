# Independent review and handoff • 2026-12-29

**Approved as an executable comparison, no workstation authorization implied.** Reviewed Git object `f3074c1e5d76263daed1881b44e59b620bf832be`. The SHA-256 of [freeze.sha256](freeze.sha256) is `3551b45cfbf86cd185f784b2c1f8513ef6e9595631c2a18cfa1daa1012d1bbd2`. That JSON map binds the protocol, plan, code, source pins, input identities, tests and analysis. The executable hashes in the run are build receipts for the particular host. Later documentation and local observations do not change the freeze.

## Adapter review

A separate reviewer checked the native and Rust adapters, private ISA-L ABI, launched commands and pinned crate paths. At 0c7b8f4 they exercised 47 distinct local command/mode/budget combinations on a deterministic 2 MiB dynamic member, then independent CRC and ISIZE flips, one- and eight-byte trailer cuts and a half-file cut. All 282 probes produced exact bytes or ordinary rejection as applicable. An extra empty member was accepted by some external tools. Independent envelope checks rejected that case, junk and truncation even with corresponding compressed pins. Validation also sampled confinement to the requested CPUs. P1 streaming can have two tasks and P4 can exceed four. Sampling does not prove a maximum.

Final source review covered `child.rs` (7582db4a) and `native.cpp` (43d773f9), including M1 and the W5 and W3 direct routes added after those independent probes. The additional paths received source review and the author's expanded preflight. The P1 W3 direct stream would buffer the member and is excluded. W5 direct streams through a 192 KiB ring. M1 also needs window metadata per chunk. Warm rapidgzip reconstructs its reader. The measured streams count output with a later byte check. Whole-child RSS has a launcher floor. These constraints are carried into interpretation.

## Design and replay review

A different independent reviewer inspected cb8b7b2 and withheld approval on two points.

1. The original six cycles gave poor A/A precision. Resampling the historic second passes motivated 24 primary cycles. The reviewer independently checked the revised 40 panels and 2,226 i9 processes, 336 in the primary, plus 282 positives and 324 damage probes. They verified each reversal, the identical duplicate command and the interval calculation. [budget.py](budget.py) reproduces the planning illustration. **Editorial clarification** — the sentence “Six cycles give limited precision” in the frozen text refers to an earlier draft. The secondary panels and VM use **six rounds, three cycles**. The primary uses **48 rounds, 24 cycles**. The frozen code, df and schedule agree.
2. A synthetically re-sealed bundle could initially omit the commit, report a one-CPU quota, pass a missing file as a decoder rejection or contain impossible CPU time. The collector and scorer now enforce the applicable host and resource checks, mutation digests and expected decoder diagnostics. This protects replay against mistakes, without claiming tamper-proof host attestation.

The reviewer approved f3074c1 after rechecking the four committed tests and 14 independent synthetic bundle mutations. Bad revision, hardware, hypervisor, nested quota, unrelated I/O failure, mutation digest, impossible CPU use, temperature and throttling were rejected. Unstable clocks, outside load and primary A/A withheld the decision. A secondary A/A failure remained local to that comparison. The authorization guard was tested with collection and directory creation mocked. No physical invocation was used.

## Owner-only handoff

This is a manual recipe. There is no queue entry, signal, publication or approval request from this work. Before any physical attempt, the coordinator should record the exact question, decision rule and freeze through the repository's pre-data process. The workstation owner decides whether and when to run it and hands back the bundle. This review does not authorize adoption or any use of the workstation.

Use a clean checkout at the reviewed object. From `bench/decoder_study`, complete the [build and data preparation](README.md#building-the-comparison), then check the frozen identity and run the offline tests. Keep the machine otherwise idle. The i9 needs all 20 logical CPUs, coretemp, cpufreq and throttle counts. Allow a 45-minute collection window after building. No auto-retry. Only after separate authorization, the owner can use this shell block from the same directory.

```bash
set -euo pipefail
test "$(git rev-parse HEAD)" = f3074c1e5d76263daed1881b44e59b620bf832be
freeze=3551b45cfbf86cd185f784b2c1f8513ef6e9595631c2a18cfa1daa1012d1bbd2
echo "$freeze  freeze.sha256" | sha256sum -c -
sha256sum -c target/build.sha256
python3 -m unittest -v test_study.py
dir="target/i9-decoder/$(date -u +%Y%m%dT%H%M%SZ)"
test ! -e "$dir"
mkdir -p "$dir"
trap 'bash ../bundle.sh "$dir" && sha256sum "$dir.tar.gz"' EXIT
UPIGZ_AUTHORIZED_I9="$freeze" python3 -u study.py i9 "$dir/run" 2>&1 | tee "$dir/console.log"
head -3 "$dir/run/report.md" | tail -1 > "$dir/outcome.txt"
```

The directory and tarball are local. Preserve them even if interrupted. A zero process exit means reporting finished. Read the decision in report.md, including INVALID quality or inconclusive outcomes. Before interpreting, verify the handoff digest, compare the manifest commit and freeze, and rerun `python3 report.py PATH/TO/run` on a copy at the same revision. An incomplete attempt has no score.
