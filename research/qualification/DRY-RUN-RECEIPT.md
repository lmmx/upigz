# Qualification Dry-Run Receipt (`research/qualification/DRY-RUN-RECEIPT.md`)

> **WARNING — CLOUD VM FUNCTIONAL DRY RUN — NOT ACCEPTANCE EVIDENCE.**
> Executed on a 4-vCPU shared cloud VM (`USE_PERF=0`, `ROUNDS=4` → 3 measured rounds, `df=2`, `t_95=4.302653`) solely to verify end-to-end wiring, digest pinning, correctness gates, strict refusal paths, and bounded streaming memory. Do **not** cite these timings as bare-metal i9-10900K acceptance evidence (`RULES C5`).

## 1. Build & Proof Gates

| Check | Command | Result |
|---|---|---|
| Root control (default, no `libisal`) | `cargo build --release --locked` | **PASS**, `ldd` shows zero `libisal` linkage |
| Root control self-test | `target/release/upigz spectest 50` | **PASS** (`50 streams, 99 block starts checked, 56 < 32 KiB; no counterexample`) |
| Root control (opt-in `isal`) | `cargo build --release --locked --features isal --target-dir target/isal` | **PASS**, `ldd` links `libisal.so.2` |
| Candidate build | `cargo build --release --manifest-path research/integration_candidate/Cargo.toml` | **PASS**, **0 warnings** (`#![forbid(unsafe_code)]` on `src/lib.rs`) |
| Candidate tests | `cargo test --release --manifest-path research/integration_candidate/Cargo.toml` | **PASS**, **0 warnings** (`10/10` lib tests incl. `545/545` adversarial & tiny-window `256 KiB` tests + `1/1` SHA-256 FIPS 180-4 vector) |
| Clean smoke run | `python3 research/integration_candidate/bench_repro.py --smoke` | **PASS**, writes to tempdir by default (zero files written to `data/`) |
| Qualification refusal suite | `python3 research/qualification/test_qual.py` | **15/15 PASS** |
| Cost model suite | `python3 research/cost_model/test_model.py` | **17/17 PASS** |
| Lean 4 proof build | `lake build Upigz` (in `lean/`) | **PASS** (`9 jobs`, 0 warnings, 0 `sorry`) |

## 2. Bounded Compressed-Input Streaming (`zcat` on `wd-256.json.gz`)

`wd-256.json.gz` is `40,095,641 B` (`38.24 MiB`) compressed / `268,385,295 B` (`255.95 MiB`) raw (expected SHA-256 `5de4eebf486518c14592d6b3df4f289b26840e8b9fc2fbbc3d9e792b9efea868`).

| Configuration | SHA-256 | Wall (`ms`) | `wait4` `maxrss` | `minflt` |
|---|---|---:|---:|---:|
| `zcat wd-256.json.gz 4 1024 --window-kib 256` (actually `4 64 --window-kib 256`) | **OK** | `827.7` | `15,360 KiB` (`15.00 MiB`, `0.39×` gz, `0.06×` raw) | `5,245` |
| `zcat wd-256.json.gz 1 1024` (default window) | **OK** | `903.5` | `37,876 KiB` (`36.99 MiB`, `0.97×` gz, `0.14×` raw) | `24,697` |
| `zcat wd-256.json.gz 4 1024` (default window) | **OK** | `734.5` | `74,128 KiB` (`72.39 MiB`, `0.28×` raw) | `26,498` |

## 3. Live CLI Refusal Probes (`upigz_qual` & `upigz_integration_candidate`)

| Probe | Exit Code | stderr |
|---|---:|---|
| Tampered manifest (`gz_sha256 = "0"*64`) | `2` | `ERROR: corpus 'source' gz_sha256 mismatch: ...` |
| `--alloc-modes bogus` | `2` | `ERROR: invalid alloc_mode 'bogus'; allowed: calloc_4k, madv_hugepage, map_hugetlb` |
| Unprovisioned `map_hugetlb` (no `--allow-skip-hugetlb`, `HugePages_Free=0`) | `2` | `ERROR: REFUSED: map_hugetlb requested without --allow-skip-hugetlb, ... Never silently downgrading to 4K.` |
| Truncated gzip in `zcat` | `1` | `zcat stream failed: input overrun` (zero panic) |

## 4. End-to-End `run_screen.sh` Functional Dry Run (`/tmp/upigz-qual-dryrun`, not committed)

Command:

```bash
OUT_DIR=/tmp/upigz-qual-dryrun \
CORPORA_DIR=/home/antigravity/upigz-corpora \
BIN=target-cand/release/upigz_qual \
USE_PERF=0 THREADS="1,2,4" ROUNDS="4" \
CORPUS_CHUNKS="wd-64:1024,binary:256,source:64" \
ALLOC_MODES="calloc_4k,madv_hugepage" MAX_SECONDS="1800" \
  bash research/qualification/run_screen.sh
```

- **Pipeline execution:** Steps `[1/5]`..`[5/5]` completed cleanly within the single combined `1800s` budget:
  - `[1/5]` `preflight.py`: `ok: true`, `build_rs_isal_gate.status == "OK"`, `alloc_modes: {calloc_4k: OK, madv_hugepage: OK}`, pinned `corpus_manifest.json` written **before** timing.
  - `[2/5]` `upigz_qual verify`: `ADV_SUMMARY total=545 pass=545 fail=0 panic=0 known_gap=0`, `MANIFEST_VERIFY_SUMMARY corpora=3 status=PASS`.
  - `[3/5]` `bench-stream`: `9` cells (`3 corpora × 3 threads`, `status=0, exact=true`), `errors: []`.
  - `[4/5]` `bench-fresh`: `36` cells (`3 corpora × 3 threads × 2 alloc_modes × 2 metrics` — `call_ms` & `drop_inc_ms` separate, zero-copy direct write into `vec![0u8; raw_len]` / 2 MiB-aligned `mmap` + `madvise(MADV_HUGEPAGE)` with `madvise_rc=0`, `status=0, exact=true`), `errors: []`. Observed real THP backing (`anon_huge_kb=65536` on `wd-64`, `minflt` dropping from `17,990` to `812` and `drop_ms` from `1.94 ms` to `0.20 ms`, with the expected cloud-VM `sys_ms` spike).
  - `[5/5]` `analyze_qual.py` returned `rc=2` (`INVALID_AA_NOISE_GATE`) on both Track B and Track A because `n=3` measured rounds (`t_95=4.303`) on a noisy shared cloud VM cannot clear the frozen `[0.95, 1.05]` A/A CI gate — proving the strict A/A gate refuses noisy evidence rather than silently passing.
- **Exit code:** `DRY_RUN_RC=2` (sealed with `SHA256SUMS` because zero structural errors; non-zero exit propagated for A/A verdict).
- **Digest verification:** `(cd /tmp/upigz-qual-dryrun && sha256sum -c SHA256SUMS)` → **10/10 `OK`** (`SHA256SUMS` SHA-256: `001c824b84b920815954911c0489d4d3cd240e27af36d84711907c106c7ed77f`).

```text
9857cb5fdff11b95631500d1a64ac526f618289eccf02117e111180d287ac610  ./corpus_manifest.json
edf6b8cf2b656935393f169035be924ed134dd7007d285ae46712bfcae33a416  ./preflight.json
99f76cc0b771d790856ea4e34fc8895ebf6eac1af3d1dd377fe2eb1797c94ac7  ./screen_meta.json
aa4bf0508d187e8008f20656a434d4aa67e8ca2d9ebbeffc70b5a7dd680c6fa7  ./summary_track_a.json
cdc67826183c130aa08f298e5aa63935b5a885327d89bb2b482fc6504c979a94  ./summary_track_b.json
1b297f7ecc35576771d86c5a8e8aa0ee1705fef182752dd4498f9906f8cb4bc0  ./track_a_fresh.csv
ae525a7ad08f5467dac9425db14309580acc394bca907b9d8b84e680d1e3ef22  ./track_b_stream.csv
c1f6f43f59cc2558365d5c4e25ad2353e8752691ef14b0db789b51145e8c130e  ./perf_track_a.txt
c1f6f43f59cc2558365d5c4e25ad2353e8752691ef14b0db789b51145e8c130e  ./perf_track_b.txt
2c28737033b6fd1121142bb32ebb095524eb58af3f3fa4646f5bad0a0540f83e  ./verify.txt
```
