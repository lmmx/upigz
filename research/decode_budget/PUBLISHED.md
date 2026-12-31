# Published upigz 0.1.5

[Release](https://github.com/lmmx/upigz/releases/tag/v0.1.5) · [crates.io](https://crates.io/crates/upigz/0.1.5) · [PyPI](https://pypi.org/project/upigz/0.1.5/) · [docs.rs](https://docs.rs/upigz/0.1.5/upigz/) · [both qualification verdicts](RECEIPTS.md)

The [reviewed PR](https://github.com/lmmx/upigz/pull/93) merged on 31 December 2026 at 18:59 UTC. Tags `v0.1.5` and `py-0.1.5` resolve to `82faf6d60cc887c1d3dec695ffca30dd523f5ca1`. Its `src` tree is exactly `e41cd979e57fbaff517f6beaa05e81945743b290`, the qualified decoder. The Cargo manifests and lockfiles changed only in the package version. The [release decision](https://github.com/lmmx/upigz/blob/82faf6d60cc887c1d3dec695ffca30dd523f5ca1/docs/journal/2026-12-31-v0.1.5-release.md) includes both the failed first attempt and the successful recheck. The latter measured **10.5848462495 GB/s** (95% interval 10.5057770679–10.6645105261) in the paired comparison. No release exception was used.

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
