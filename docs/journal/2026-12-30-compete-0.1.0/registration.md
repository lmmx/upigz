# Registration: published upigz 0.1.0 beside current gzip decoders, on the i9-10900K

**30 December 2026. One descriptive attempt, frozen before its data.** On this machine, on one
ordinary gzip member with no index, how does the published crate compare with each current decoder,
contract by contract? The [inventory](inventory.md) says what each decoder is, and the
[VM comparison](README.md) chose who comes here.

It is a one-off. It is no release gate and no part of the release history, whose baseline stays
libdeflate 1.25. It changes no default, and nobody's code is changed to do better in it.

## What is compared

Three contracts, never mixed. Every row in them checks CRC-32 and the length.

1. **CLI end to end:** launch to exit, a cached named file in, stdout on /dev/null.
2. **Fresh whole output:** the library call that returns the whole output, input already in memory,
   the output's allocation inside the clock.
3. **Bounded streaming:** the library call that writes in order to /dev/null in bounded memory.

rapidgzip without `--verify` runs in the CLI rounds as a **separate table**. It accepts wrong bytes.

| File | Decoded | Requested workers | Rivals |
|---|---:|---|---|
| wd-256, the release fixture | 268 MB | 1, 4, 10, 20 | all below |
| Silesia, one tar, `gzip -6 -n` | 212 MB | 1, 4, 10, 20 | all below |
| wd-race, the queued race's file | 1.34 GB | 1, 10, 20 | rapidgzip, rapidgzip-rust, gzippy, libdeflate, ISA-L |

- **CLI:** rapidgzip, rapidgzip-rust, gzippy, gzfast `--marker-path`, riptide. At one worker only:
  libdeflate, igzip, GNU gzip, pigz, gzfast, rust-djinn, and pigz with its default helper threads.
- **Fresh:** rapidgzip, rapidgzip-rust, gzippy. At one worker: libdeflate, ISA-L, zlib-ng, zlib-rs,
  zune-inflate, rust-djinn.
- **Streaming:** rapidgzip, rapidgzip-rust, gzippy. At one worker: ISA-L, zlib-ng, zlib-rs.
- **Who is absent:** lean-zip. The roster rule [posted before the VM data](https://github.com/lmmx/upigz/pull/2#issuecomment-8222355483)
  asks for half of upigz's throughput somewhere, and it reached 0.17.
- **A serial decoder has one row.** It is never run in several processes to look parallel.
- **Requested workers are a request.** gzippy decodes serially when its cost model expects no
  gain: on the VM it used one CPU for Wikidata at 4 workers, and several at 6. rapidgzip-rust may
  choose its serial path. CPU time is reported beside every row to show what each did.

[i9.json](../../../bench/compete/i9.json) is the exact plan. The files are pinned in
[pins.json](../../../bench/compete/pins.json) by compressed and decoded SHA-256.

## The programs

They are the ones the VM comparison timed, byte for byte. [build.sh](../../../bench/compete/build.sh)
built them on Ubuntu 24.04, the i9's release, from unmodified pinned source for x86-64-v3 (GCC 13.3,
Rust 1.99.1). They are packed in `i9-bins.tar.xz`, with each digest in `i9.json`. Nothing is
compiled on the i9. ISA-L, zlib-ng, libdeflate, rapidgzip and gzippy still pick their kernels at run
time. For rapidgzip and gzippy, the x86-64-v3 build beat the one without `-march` on the VM, so it
is the one here, under the same posted rule.

## Schedule

In each step below, round 0 is a warm-up that isn't scored. Then come mirrored pairs of rounds: every
arm once in a SHA-256 order, then once in the reverse order. Each contract also runs upigz a second
time at 10 workers, as its A/A control. One decoder runs at a time, under the workstation lock.

| Step, for each file | Pairs | Batch |
|---|---:|---:|
| CLI, with rapidgzip unverified | 24 | 2 |
| Fresh | 8 | 1 |
| Streaming | 48 | 4 |

**Why these numbers.** The [release receipt](../2026-12-30-i9-release-0.1.0-v2/result.md) gives the
SD of a pair's log ratio between identical 10-worker arms: about 0.019 fresh, 0.049 CLI, 0.070
streaming. At those SDs a control passes in 99%, 100% and 99% of 4,000 simulated steps for CLI,
fresh and streaming, and the corrected intervals are about ±3–4%. Those SDs are from wd-256 only.

## Reading it

- **Ratio:** a rival's time over upigz's, in the same round, at the same requested workers. Above 1
  means upigz is faster.
- **Interval:** logs are averaged within each pair, then a 95% t interval over the pairs. It is
  Bonferroni-corrected over the rivals' rows in one file and contract. The same is computed over
  batch means, and the wider half-width is used.
- **Verdict:** upigz is **ahead** if the interval is above 1 and the mean at least 1.05; **behind** if
  it is below 1 and the mean at most 1/1.05; **level** if the interval is inside [1/1.05, 1.05];
  otherwise **unresolved**.
- **The control:** where a file and contract's A/A interval isn't inside [0.95, 1.05], its
  throughputs are shown and its verdicts withheld. The other cells stand. The VM comparison used the
  same rule. The release benchmark rejects its whole attempt instead, because one curve needs all of
  its points. These nine cells don't depend on each other.
- **No overall ranking.** A verdict is about one file, one contract and one worker count on this
  machine. "Fastest" may be said only of a set of rows in which every verdict is "ahead".
- **Best against best:** also reported, as description without a verdict: each decoder's highest
  throughput over its worker counts. A serial decoder is not at a disadvantage in the matched rows,
  but a user with 10 cores will ask.

## What stops it

- **Refused before timing:** another commit than the tag's, a hold, a dirty checkout, a changed
  frozen file or program, another machine, a CPU quota, wd-256 not exactly the registered file, or
  any arm whose output isn't exact at any worker count it will be timed at.
- **Silesia or wd-race can't be had exactly:** it is left out whole, before any timing, and the
  result says so. Nothing replaces it. (Wikimedia removes old dumps, and the queued race ahead of
  this one should leave its copy.)
- **The whole attempt is INVALID:** any decoder fails, writes to stderr or returns a wrong length
  while timed; an input changes; the governor changes; a throttle counter rises; a temperature
  reaches 90 °C; rows are missing or out of order; or it runs past 2 hours.
- **One attempt.** No rerun to improve a result, no extension, no trimming. Every outcome is kept.

## Cost, and what it decides (performance policy §4a)

**About 55 minutes of timing and 10 of checks,** from the VM's times.

1. **The decision.** What the 0.1.0 post may say about other decoders.
   - *Verdicts obtained:* the post states them, each with its contract, file and worker count,
     including where upigz is behind.
   - *Unresolved or withheld:* the post gives the throughputs and says the order isn't known.
   - *Invalid or refused:* the post makes no i9 comparison with these decoders.
2. **Why each condition matters.**
   - *Workers:* 1 is the kernel alone. 4 links to the VM. 10 is the cores. 20 is the default of most
     of these tools on this machine, and SMT helps marker decoding and resolution differently.
   - *Silesia:* its ratio is 3.1 against Wikidata's 6.7. It has more literals, shorter matches and
     more markers, and gzippy turns parallel sooner on it. On the VM, upigz's position differed.
   - *wd-race:* a parallel decoder's start-up, its ramp and its final serial step shrink with length.
     For a serial decoder length changes almost nothing (on the VM, within 16% of wd-256), so
     only libdeflate and ISA-L go.
3. **Why nothing cheaper will do.** The VM's controls failed in 8 of 9 cells, it has 4 virtual CPUs
   so it can't show 10 or 20 workers, and it has AVX-512, which the i9 lacks and several rivals use.
   The [queued race](../2026-11-22-i9-race-registration.md) has two rivals, an older rapidgzip and
   upigz's prototype. The release receipt has one rival, libdeflate 1.25.

## Order

It enters the shared queue behind what is registered there. It takes the machine lock that mibz2's
and the other repositories' runs take, and changes nothing of theirs. The recipe is
`bench-i9-compete-0-1-0`. The reviewed files are listed in
`bench/i9-compete-0.1.0.frozen`: `sha256sum -c bench/i9-compete-0.1.0.frozen`.
