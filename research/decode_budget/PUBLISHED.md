# Published upigz 0.1.5

[Release](https://github.com/lmmx/upigz/releases/tag/v0.1.5) · [crates.io](https://crates.io/crates/upigz/0.1.5) · [PyPI](https://pypi.org/project/upigz/0.1.5/) · [docs.rs](https://docs.rs/upigz/0.1.5/upigz/) · [both qualification verdicts](RECEIPTS.md)

The [reviewed PR](https://github.com/lmmx/upigz/pull/93) merged on 31 December 2026 at 18:59 UTC. Tags `v0.1.5` and `py-0.1.5` resolve to `82faf6d60cc887c1d3dec695ffca30dd523f5ca1`. Its `src` tree is exactly `e41cd979e57fbaff517f6beaa05e81945743b290`, the qualified decoder. The Cargo manifests and lockfiles changed only in the package version. The [release decision](https://github.com/lmmx/upigz/blob/82faf6d60cc887c1d3dec695ffca30dd523f5ca1/docs/journal/2026-12-31-v0.1.5-release.md) includes both the failed first attempt and the successful recheck. The latter measured **10.5848462495 GB/s** (95% interval 10.5057770679–10.6645105261) in the paired comparison. No release exception was used.

## Official release measurement

**10.644818689823008 GB/s** (95% interval **10.61760690033933–10.672100220209119**) through the ordinary bounded `Decoder::decode_to` call at 20 threads. The [workstation receipt](https://github.com/lmmx/upigz/pull/2#issuecomment-8265109129) is **VALID**, submitted 31 December 2026 at 20:49 UTC. The target is 10.00 decimal GB/s. All 20 logical processors on the physical i9-10900K were available with no quota. The 16T estimate is slightly higher and the intervals overlap. The specified comparison is 20T in both versions.

| Wikidata | Published 0.1.4 GB/s | Published 0.1.5 GB/s | 0.1.4 ms | 0.1.5 ms |
|---|---:|---:|---:|---:|
| Stream 10T | 8.39495 | 9.54055 | 31.96986 | 28.13102 |
| Stream 16T | 9.31377 | 10.65470 | 28.81597 | 25.18938 |
| **Stream 20T** | **9.35422** | **10.64482** | **28.69136** | **25.21276** |
| Fresh output 20T | 8.46434 | 9.28365 | 31.70776 | 28.90945 |
| Whole command 20T | 5.85786 | 6.39142 | 45.81626 | 41.99149 |

The 20T stream wall time fell by 3.4785995 ms (12.1242%) across the two release runs, equivalent to 13.7970% more throughput. The budget was 1.8528334 ms. These points come from separate runs. The [two paired qualification attempts](RECEIPTS.md) establish an 11–12% reduction in the call's wall time against a baseline timed in the same rounds. The old and new [History](https://lmmx.github.io/upigz/benchmarks/history/) curves above do not supply a paired confidence interval.

- Input is the exact 40,095,641-byte `wd-256` gzip with SHA-256 `630328ac20fc17662911ea662e00a8ac94abddcdd7b1daf26dd37af2b8d6fd13`. Throughput counts 268,385,295 decoded bytes. The output digest is below. For each worker count, streaming has 448 timed calls in 224 mirrored pairs, with an additional check on 56 consecutive batches. CLI and fresh have 224 and 112 calls respectively.
- [Frozen recipe](https://github.com/lmmx/upigz/blob/bc22f3622fc168cf8e7f092427e03078575892bc/bench/i9-release-0.1.5-v2.frozen) · [published-crate archive](https://github.com/lmmx/upigz/blob/509f83c0db0d60f2dc3ce58edef5df95eaf90d29/i9-release-0-1-5-v2/20261231T203633Z.tar.gz) · SHA-256 `21c9ea0877a3c813dae7d980a813c2040f530512a6d86c239281cca08a99cc77`. All 13 frozen files matched. Both versions used identical compiler flags, drivers, workload, scoring and validity rules.
- On 0.1.5, 32 of 32 output checks passed. All 8,209 health records were valid (44–78 °C, stable governor and throttle counters). All 8,208 time rows reproduced the report. A/A intervals at 10T were 0.99113–1.00337 streaming, 0.99375–1.00779 for the command and 0.98737–1.00965 fresh.
- [Both complete readbacks](evidence/release-history.json) cover all 27 points per version. The [verifier](history_check.py) checks the official scorer and separately derives the intervals from raw rounds. With the release tags and evidence branch fetched and an unused worktree path:

```sh
git worktree add --detach "$S/scaling" bc22f3622fc168cf8e7f092427e03078575892bc
P=research/decode_budget
python3 "$P/history_check.py" "$S/scaling" | cmp - "$P/evidence/release-history.json"
```

## Registry checks

- [Rust publication](https://github.com/lmmx/upigz/actions/runs/53021817185). Downloaded crate SHA-256 `31a7f4f494d673e5a6b0ca7563d20b3a593e182e91ab995290a008ab4b211197`. Every one of its 23 files matched a clean package from the merge. Compared to the final PR package, only Cargo's commit metadata changed. In a directory outside the project the downloaded crate passed 28 unit, 7 command, 22 parity and 2 documentation tests and installed successfully.
- [Python publication](https://github.com/lmmx/upigz/actions/runs/53022198407). All five wheels and the source distribution matched the registry's file sizes and digests. Every wheel's metadata, RECORD, executable and native architecture were checked. All 22 tracked files in the source distribution matched the release commit. Only the Linux x86-64 wheel was installed and run in this check.
- The two installed programs both reported 0.1.5. Each decoded the unmodified files with `-p 20`, yielding the bytes below. No benchmark numbers were taken from these installation checks. The physical speed measurements use the registered x86-64-v3 build.

| Input | Decoded bytes | SHA-256 of decoded bytes |
|---|---:|---|
| wd-256 | 268,385,295 | `5de4eebf486518c14592d6b3df4f289b26840e8b9fc2fbbc3d9e792b9efea868` |
| silesia | 211,957,760 | `0b5ec70c8048321525f820bc1d76429840bd22ee2c7a116175253a0fec2c724d` |

[File digests](evidence/distributions.json) · [offline comparison](distribution_check.py)

To repeat the file checks, fetch both release tags in this clone. Save the [crate metadata](https://crates.io/api/v1/crates/upigz/0.1.5) as `crates.json`, the [Python metadata](https://pypi.org/pypi/upigz/0.1.5/json) as `pypi.json`, the [crate](https://static.crates.io/crates/upigz/upigz-0.1.5.crate) and all six files listed in the latter response in one directory. Set `DIST` to its absolute path. The pinned Rust toolchain and cached dependencies are required to repackage the release.

```sh
P=research/decode_budget
CARGO_NET_OFFLINE=true python3 "$P/distribution_check.py" "$DIST" | cmp - "$P/evidence/distributions.json"
```
