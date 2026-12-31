# Final source review: upigz 0.1.4 candidate bf25ff2c

Candidate `bf25ff2c0b800e7b0f594be463e11eb6b3b84563`, `src` tree `b30a7ee370b4290164d0c2a1cbefcb8a0d1f7dcd` (checked).
Compared with published 0.1.3, `5da1c63d41af36b8a8ddac9334f08cb102606c7e`.

## Verdict: HOLD, for one portability defect

No fault was found in the decoded output, error detection, termination or memory. The hold is only
because the crate no longer compiles on 32-bit targets that have no 64-bit atomics, which 0.1.3
supports. The release criteria given for this review name a 32-bit break as blocking.

**Defect.** `src/decode/finder.rs:239`, `258`-`262`: `find_chunks` uses `std::sync::atomic::AtomicU64`,
which std does not provide on those targets.

**Reproduction** (Rust 1.80.0; both pass at 0.1.3):

    cargo +1.80.0 check --target powerpc-unknown-linux-gnu
    cargo +1.80.0 check --target armv5te-unknown-linux-gnueabi
    error[E0432]: unresolved import `std::sync::atomic::AtomicU64`

i686, armv7, wasm32-wasip1, x86_64 and Windows (gnu) type-check. No wheel target is affected.

**Smallest fix.** In `find_chunks`, make `found` a `Vec<Mutex<u64>>`: `Mutex::new(..)` for
`AtomicU64::new(..)`, `*x.lock().unwrap() = at` for the two stores, `*a.lock().unwrap()` for the load,
and `into_inner().unwrap()`. It is one lock per chunk found, as in 0.1.3, and outside the decode
kernels. Tried in a scratch copy: both targets above compile, and the full release test suite passes.

It changes `src/`, so the qualification record needs its normal handling. The alternative is a recorded
decision to drop these targets and say so in the changelog; nothing else here would then hold the release.

## Other findings (none blocks)

1. **Low. `src/decode/mod.rs:216` and `src/decode/stream.rs:744`.** When the system allows exactly one
   thread besides the caller, a multi-threaded decode sometimes fails with "no thread could be started".
   With RLIMIT_NPROC=2 as an unprivileged user: 60 of 360 runs failed, against 0 of 360 for 0.1.3. At
   limits of 3 and 4 both had 0 failures in 720 runs. The likely cause is that the finder's helper has
   left the scope but the kernel still counts it when the pipeline spawns its first worker. The error is
   clean, with no output lost or wrong. Joining the helper's handle would narrow it.
2. **Low, documentation. `src/lib.rs:34`.** "Holds up to `threads + 2` chunks" is no longer exact:
   from 10 threads up to `threads + 4` chunks can be held as tokens, with at most 6 output buffers.
3. **Low, documentation. `src/lib.rs:63`, `277`.** `Error::Io` now also reports a refused allocation from
   `decode_to` (`ErrorKind::OutOfMemory`); the text doesn't say so.
4. **Low, 32-bit only. `src/decode/direct.rs:1054`.** `chunk_written` is `usize`, so a single-chunk stretch
   of more than 4 GiB of output would end in a false CRC error. 0.1.3 had to hold that output in memory,
   so it could not decode it either.

## What was checked by reading

- **There is always a runnable party.** Let `w` be the next sequence number to write.
  - If `w` is ready, the caller writes it. If `w` is queued it is the front of `replays`, and the caller
    can take it whatever `outs_in_flight` is. If a worker has it, that worker is running.
  - If `w` isn't committed, nothing later is, so no output buffer is held; the front pending chunk is
    being decoded, or is done and drained by the next worker into `take`.
  - `commits` and `toks_in_flight` reach `tok_cap` only with one of those cases true.
  - This needs one worker, so it holds at threads = 1, 2, 3 and with one spawned worker of many. With
    none, the call returns `NO_THREAD`, as 0.1.3 does.
- **Wakeups.** Every completed job, write, head replay and fatal error notifies all. State changed inside
  `take` that could enable another thread (a commit, a discard followed by a commit, a continuation)
  also notifies. Taking a job enables nobody else.
- **Ready ring.** Workers take only `w..=w + out_cap`, and the ring has `out_cap + 1` slots, so live
  numbers never share one. `w` advances only after its slot is emptied.
- **Alarm.** Every panic path sets `fatal` and notifies. Sink calls hold no lock. The pools are moved out
  of the `Decoder` first, so a panic leaves it with empty ones.
- **Buffers.** Head replay's furthest write is 296 bytes past the flush point, in a 1,024-byte margin.
  Match and literal bounds are checked against the declared length. Distances are checked until 32 KiB
  exist. The direct stretch route keeps `hist_total` and `member_base` across rewinds, and `Carry` is new
  for each member, so history can't cross members.
- **`reload_from_phi`.** `phi` is the exact last window at the continuation bit, and the output length
  and pending literal run are carried, so a continuation on another worker is equivalent.
- **Allocation failure.** `OOM` becomes `fatal` on every route and maps to `Io(OutOfMemory)`. The
  per-stripe reserve covers the worst case for literals and commands between rewinds.
- **Reuse.** Stale tables, tokens, windows and output are all overwritten, or unreadable, before use.
- **`unsafe`:** none; the crate still forbids it. No public signature changed.

## What was run

4 CPUs, shared with another job, nothing timed. Rust 1.99.1 unless stated. All runs had watchdogs; none fired.

- **Test suite:** all passed in release, debug and the `checked` profile (debug assertions and overflow
  checks). The unit and parity tests also passed when run on 32-bit x86 (i686 musl, release).
- **Differential stress: 1,539,884 decodes, no wrong byte, no Ok/Err disagreement, no hang, no
  unexpected panic.** Seeds 11 (153,545) and 13 (635,225) in release; 12 (121,276) and 14 (629,838) in
  `checked`. Three of them ran at once, for 9 minutes each.
  - Inputs: a 53-file corpus from zlib and system gzip, each checked with `gzip -dc`: text, random,
    repetitive, far matches, stored, fixed, Huffman-only, RLE, sync- and full-flushed, BGZF-like, empty
    members, 500 small members, large concatenated members, 0 bytes to 60 MB. Also generated token
    streams with distances up to 32,768, stored blocks, two members, and distances before the member.
  - One `Decoder` was reused throughout each run, with random threads 1 to 20, chunk sizes from 1 byte
    to 1 MiB and automatic, `decode` and `decode_to`, and sinks that were plain, short-writing, slow,
    interrupted, failing (about 152,000) or panicking (about 76,000).
  - About a third of inputs were truncated or bit-flipped. For those, and for bad distances, the
    reference was 0.1.3 with the same settings; otherwise it was the original data.
- **Injected failures: 191,108 decodes** (seeds 5, 6, 7), with allocations of 2 KiB or more refused at
  random, alone and with a third or most thread starts also refused. 31,095 ended in `OutOfMemory`,
  8,369 in "no thread" and 14,057 in the sink's own error. The rest were exact. None aborted or was
  reported as corrupt.
- **Address-space limits:** 630 command runs per version, 6 to 380 MiB, 1 to 20 threads. Every success
  was exact. 0.1.4 succeeded in 461 and aborted in 6; 0.1.3 succeeded in 365 and aborted in 189. The
  aborts examined were in the standard library's thread start-up.
- **Peak resident memory:** nine files at 1, 2, 4, 10 and 20 threads, two chunk settings. 0.1.4 was at or
  below 0.1.3 in every case (60 MB of zeros: 9 MiB against 60).

## Differences a user would notice

- A file or member decoded as one chunk is now written in 128 KiB pieces as it goes, so writers get more, smaller calls. On damaged input
  the writer can receive output where 0.1.3 wrote nothing. It received more than 0.1.3 in 30,447
  stress decodes and less in 1,810; where both wrote, the bytes agreed. As in 0.1.3, output is valid
  only after `Ok`.
- The text of `Error::Invalid` can differ for damaged input, mostly "distance too far back" for
  "input overrun". The variant is the same.
- A refused allocation is mostly an `Io(OutOfMemory)` error where 0.1.3 aborted.
- After an error the `Decoder` keeps its trimmed buffers, where 0.1.3 dropped them.

## Not covered

- Running on Windows, macOS, aarch64 or a big-endian machine (Windows and 32-bit ARM: type-check only).
- An exhaustive model check of the locking: the argument above is by hand, with stress in support.
- Outputs over 4 GiB, more than 20 threads, and AVX2-targeted builds.
- Performance, the changelog, README, packaging and release workflow.

## The correction

Checked the staged release tree, `src` tree `42c039410346dfc212b951bae6ebfaad0919d281`. **Verdict now: PROCEED.**

- `src/` differs from the candidate only in where `AtomicU64` comes from (`src/decode/finder.rs`) and in three
  documentation lines of `src/lib.rs`. The two documentation findings are corrected.
- With `.cargo` removed and `RUSTFLAGS` unset, Rust 1.80.0 checks the library and command for
  `powerpc-unknown-linux-gnu` and `armv5te-unknown-linux-gnueabi`, and still for i686.
- The lock-backed `AtomicU64` was forced on x86-64: 26 unit and 22 parity tests pass in release. It is a plain
  store and load under a lock that nothing holds across other work, so it can't deadlock.
- Built at one path with the version set back to 0.1.3, the candidate's `upigz` and this tree's are the same
  file, for `x86-64-v3` (`8947c773…`) and for default x86-64 (`ee2b6e75…`).
- One journal statement needs correcting: the 95% intervals of the four ordinary 10-thread streaming and
  command cells include 1, but the aligned build's Silesia command cell doesn't (`0.9837 [0.9689, 0.9987]`).
