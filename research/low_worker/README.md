# Low-Worker (`t = 1..4`) Decoder Study on `8010a06`

## Summary & Decision

Baseline: `research/direct-decode` at commit `8010a06f316e0f77e3f6c04eae04d3ae2899ada1`.
Research branch: `research/low-worker-decoder` (separate from `master`, `research/direct-decode`, PR #98, and `research/015-parallel-front`). No i9 submission, tag, or `bench/workstation-queue.txt` edit was made.

This study accounts for the remaining single-worker cost vs `libdeflate`, `ISA-L`, and `gzippy` and the `t = 1 -> 2..4` parallel-setup cliff, then implements and verifies a **Direct-Front Wave Hybrid** (`src/decode/{direct,stream,fresh}.rs`) plus a branchless Kraft-sum `precode_complete` (`src/decode/lut.rs`).

### Final Architectural Split (locked from A1-A3 ablations)

- **`src/decode/stream.rs` (`threads == 2`)**: Zero-copy direct-to-`sink` `pipeline_hybrid` with `(wave_m, wave_q) = (3, 2)`. The calling thread decodes 3 leading chunks directly (1-pass, 160 KiB L2-hot buffer, zero `TokenStream`/`RingLinear`/`outs` allocation) while 1 helper runs speculative Pass 1 on the next 2 chunks; committed speculative chunks replay and write in order (`out_cap = 1`). All `threads >= 3` remain on exact `8010a06` `pipeline`.
- **`src/decode/fresh.rs` (`threads in 2..=3`)**: Zero-copy direct-into-`rem` `pipeline_fresh_hybrid` using `decode_direct_stretch_slice` (exact `spill` overflow and CRC striping) with `(3, 2)` at `t = 2`, `(2, 3)` at `t = 3`, wave-1 `(1, t - 1)` ramp-up, multi-chunk tail splitting, and `Start`-before-`Replay` priority so wave `w - 1` replays absorb wave `w` stragglers. All `threads >= 4` remain on exact `8010a06` `pipeline_fresh`.
- **`src/decode/lut.rs`**: Branchless Kraft-sum `precode_complete` (`kraft == 128`, mathematically equivalent to `left == 0`).
- **Constraints preserved**: `#![forbid(unsafe_code)]`, zero new dependencies (`Cargo.toml` / `Cargo.lock` untouched), system allocator, no changes to `research/direct_decode/`, `bench/workstation-queue.txt`, or other branches.

### Headline `t = 2` Result (Final Matched ABBA, `8010a06` vs Candidate, 4 pairs)

| Corpus / Contract | Layout D wall ratio `[95% CI]` (gain) | D `cpu_r` / `rss_r` | Layout J wall ratio `[95% CI]` (gain) | J `cpu_r` / `rss_r` |
|---|---|---|---|---|
| `wd-256:stream:t2` | `0.9339 [0.7675, 1.1365]` (+7.08%) | `0.7448` / `0.9547` | `0.9254 [0.8233, 1.0402]` (+8.06%) | `0.7809` / `0.9537` |
| `silesia:stream:t2` | `0.8659 [0.8096, 0.9260]` (+15.49%) | `0.7459` / `0.9090` | `0.8559 [0.8268, 0.8860]` (+16.84%) | `0.7370` / `0.9090` |
| `wd-256:fresh:t2` | `1.2197 [0.5543, 2.6836]` (1 VM spike: 1292 ms) | `1.0372` / `1.0049` | `0.8708 [0.6544, 1.1588]` (+14.83%) | `0.7669` / `1.0053` |
| `silesia:fresh:t2` | `0.9014 [0.8595, 0.9453]` (+10.94%) | `0.8220` / `1.0053` | `0.8491 [0.7651, 0.9424]` (+17.77%) | `0.8041` / `1.0059` |
| `wd-256:cli:t2` | `0.8252 [0.7850, 0.8674]` (+21.19%) | `0.7214` / `0.9539` | `0.8818 [0.7994, 0.9727]` (+13.40%) | `0.7469` / `0.9540` |
| `silesia:cli:t2` | `0.8368 [0.7274, 0.9626]` (+19.50%) | `0.7218` / `0.8881` | `0.8283 [0.8014, 0.8561]` (+20.73%) | `0.7235` / `0.9079` |

Note on `wd-256:fresh:t2` (D): raw candidate walls were `[380.4, 506.0, 1292.2, 363.3]` ms vs baseline `[434.0, 436.1, 517.7, 416.7]` ms. In earlier A1 (`screen_a1_D.json`, 6 pairs), `wd-256:fresh:t2` measured `0.8848 [0.5931, 1.3200]` (+13.02%, `cpu_r=0.7650`).

**Qualification recommendation**: Candidate is ready for **review and physical i9-10900K qualification** (especially to resolve VM outlier noise on `wd-256:fresh:t2` and `wd-256:fresh:t3` before deciding whether `fresh` stays at `t = 2..=3` or tightens to `t = 2`).

---

## Environment & Non-Interference

- Host: remote Linux VM (Ubuntu 24.04), 4-vCPU Intel Xeon @ 2.00 GHz (Cascade Lake, Family 6 Model 85 Stepping 3), Rust `1.99.1`.
- Corpora (verified SHA-256 on every timed config before measurement):
  - `wd-256.gz` (`630328ac20fc17662911ea662e00a8ac94abddcdd7b1daf26dd37af2b8d6fd13`) -> raw `268,385,295` bytes (`5de4eebf486518c14592d6b3df4f289b26840e8b9fc2fbbc3d9e792b9efea868`)
  - `silesia.gz` (`61007abb11b2634791524523d2514c0702e0c03201534ba508ad249d12fcc4a5`) -> raw `211,957,760` bytes (`0b5ec70c8048321525f820bc1d76429840bd22ee2c7a116175253a0fec2c724d`)
- Build layouts:
  - `D`: `-C target-cpu=x86-64-v3`
  - `J`: `-C target-cpu=x86-64-v3 -C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=jcc+fused+jmp`
- Time box: start `2027-01-01T10:44Z`, 60-min reassessment `11:44Z`, hard stop `12:14Z`.

---

## 1. Cost Account on `8010a06`

### Single-Worker (`t = 1`) Cachegrind vs Rivals (`D` build, `evidence/cg_baseline.json`)

| Corpus / Contract | Decoder | `Ir` (M) | `Dr` (M) | `Dw` (M) | `D1m` (M) | `LLd` (M) | `Bc` (M) | `Bcm` (M) |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| `wd-256` `fresh` | `8010a06` | 1,375.0 | 147.5 | 97.5 | 11.90 | 4.82 | 150.8 | 14.28 |
| `wd-256` `fresh` | `libdeflate 1.25` | 1,172.1 | 129.7 | 78.9 | 13.76 | 9.02 | 112.0 | 13.06 |
| `wd-256` `stream` | `8010a06` | 1,556.4 | 227.3 | 164.6 | 14.54 | 0.63 | 224.2 | 14.30 |
| `wd-256` `stream` | `ISA-L` | 2,012.9 | 297.3 | 145.8 | 16.90 | 0.63 | 335.8 | 18.11 |
| `wd-256` `stream` | `gzippy` | 1,985.0 | 257.8 | 170.7 | 19.11 | 0.71 | 361.1 | 14.88 |
| `silesia` `fresh` | `8010a06` | 1,994.8 | 182.8 | 120.2 | 12.58 | 4.38 | 196.8 | 13.36 |
| `silesia` `fresh` | `libdeflate 1.25` | 1,758.2 | 163.6 | 103.3 | 17.13 | 7.69 | 170.2 | 12.57 |
| `silesia` `stream` | `8010a06` | 2,054.2 | 236.5 | 173.2 | 14.17 | 1.07 | 250.1 | 13.38 |
| `silesia` `stream` | `ISA-L` | 2,509.7 | 293.3 | 131.6 | 18.06 | 1.07 | 378.0 | 14.70 |
| `silesia` `stream` | `gzippy` | 2,610.5 | 340.4 | 149.3 | 20.44 | 1.26 | 403.1 | 13.07 |

Extended census on `wd-256` / `silesia`: `dst >= 32` is `91.79%` / `92.27%`, `dst >= 32 && len <= 64` is `82.48%` / `91.29%`, `len > 48` is `13.72%` / `2.68%`.

### Low-Worker Transition (`t = 1 -> 2..4`, `evidence/phase_probe_base.json`, `evidence/baseline_curve.json`)

At `t >= 2` (`s.len() > 2`), `8010a06` abandoned `direct.rs` completely and ran 100% of bytes through the two-pass speculative pipeline:
- `wd-256:stream` `t = 1 -> 2` Cachegrind: `1,556.4M -> 2,943.0M Ir` (`1.89x`), `3.79x Dr`, `3.38x Dw`, `2.57x D1m`. Pass 1 alone took `376.8 ms` (> direct 1T `333.5 ms`).
- `silesia:stream` `t = 1 -> 2` Cachegrind: `2,054.2M -> 4,445.4M Ir` (`2.16x`), `4.70x Dr`, `3.64x Dw`, `3.13x D1m`, `1.62x Bcm`. Upfront `finder` barrier took `17.8-36.2 ms` (`9.3%` of `t = 2` stream wall).
- On `silesia` (`D`), `8010a06` at `t = 2` was slower than `t = 1` on all three contracts (`stream` 392.4 vs 386.5 ms, `fresh` 598.7 vs 526.1 ms, `cli` 465.8 vs 432.7 ms).

---

## 2. Candidate Progression & Frozen Forecast vs Actuals

Forecast committed before any `src/` edit: [`FORECAST.md`](FORECAST.md) (`216c91b`).

| Track | Change | Outcome | Evidence |
|---|---|---|---|
| **B1a** (rejected, reverted) | `copy32 x 2`, routing `dst < 32` to cold `copy_match_short` | Cut `Ir`/`Dr`/`Dw`, but `Bcm` rose (`14.28 -> 14.40M` wd-256, `13.36 -> 14.09M` silesia) and `D1m` rose (`12.58 -> 12.79M` silesia). Wall ratio D: `0.997-1.030x`, J: `0.984-1.005x`. Reverted cleanly. | `evidence/screen_b1a_D.json`, `evidence/screen_b1a_J.json` |
| **A1** | Direct-Front Wave Hybrid (`threads in 2..=6`), `stream` `(3,2)/(2,3)/(1,3)` | Strong `t = 2` win (`+9.8%` to `+22.5%` wall, `-18%` to `-28%` CPU, `-4.5%` to `-9.3%` RSS); `t = 3` flat; `t = 4` regressed (`1.13-1.17x` wall) due to `(1,3)` wave-barrier idle waste. `t = 10, 20` untouched (`0.989-1.036x`). | `evidence/screen_a1_D.json` |
| **A2** | Kraft-sum `precode_complete` + larger waves `(4,3)/(3,4)/(2,6)` stream, `(4,3)/(3,4)/(3,6)` fresh | `t = 2` slightly worse on `wd-256:stream` (`+7.0%` D / `+4.4%` J vs A1 `+11.2%`); `silesia:fresh` strong across `t = 2..4` (`+10.0-14.2%`); `wd-256:stream` still regressed at `t = 3, 4` (`-7%` to `-10%`). | `evidence/screen_a2_D.json`, `evidence/screen_a2_J.json` |
| **A3** | `stream`: `FallibleVecWriter` + `Start`-before-`Replay`; `fresh`: `(1, t-1)` wave-1, tail split, `Start`-before-`Replay`, `(3,2)/(2,3)/(2,4)` | **`stream` A3 regressed sharply** (`rss_r = 1.47-1.77x`, wall `1.15-1.25x` on `wd-256`) due to multi-chunk buffered `Vec<u8>` page faults and starved `written`; **reverted to A1 zero-copy direct-to-`sink`**. **`fresh` A3 surged** (`silesia:fresh:t2` `+17.1%` D / `+21.0%` J, `wd-256:fresh:t2` `+14.8%` J, `rss_r <= 1.007x`). | `evidence/screen_a3_D.json`, `evidence/screen_a3_J.json` |
| **Final** | `stream`: `threads == 2`, zero-copy `(3,2)`; `fresh`: `threads in 2..=3`, A3 `(3,2)` / `(2,3)`; `lut`: Kraft-sum | Cleanly locked and verified across all quality, parity, error, writer, and `RLIMIT_AS` gates. | `evidence/final_low_D.json`, `evidence/final_low_J.json` |

### Forecast vs Actuals (Honest Check)

- **`wd-256:stream:t2` wall ratio**: forecast `0.80-0.88`, actual **`0.9339` (D) / `0.9254` (J)** (`+7.1%` / `+8.1%`; A1 hit `0.8992` D). Missed target band because the inter-wave replay/write barrier still idles Caller briefly while `q = 2` chunks replay.
- **`silesia:stream:t2` wall ratio**: forecast `0.68-0.78`, actual **`0.8659` (D) / `0.8559` (J)** (`+15.5%` / `+16.8%`; A1 hit `0.8164` D). Upfront `17.8-36.2 ms` Silesia finder barrier (Track A2b overlapped finder, deferred due to time box) explains most of the gap.
- **`fresh:t2` wall ratio**: forecast `0.66-0.88`, actual **`silesia` `0.9014` (D) / `0.8491` (J)** (`+10.9%` / `+17.8%`), **`wd-256` `0.8708` (J)** (`+14.8%`, D had a 1292 ms outlier spike).
- **Peak RSS ratio**: forecast `<= 1.01x`, actual **`0.888-0.955x` (`stream`/`cli` t=2)** and **`1.005-1.006x` (`fresh` t=2)** — met or beat.
- **Not achieved**: `t = 3` and `t = 4` `stream` acceleration (neither A1/A2 nor A3 beat `8010a06` `pipeline` on `wd-256`, so `stream >= 3` and `fresh >= 4` were cleanly left on `8010a06`), and **B1a** was rejected on `Bcm`/`D1m`.
- **Deferred at `12:08 UTC` time box**: post-lock `cand-D` Cachegrind (`cg_cand.json`), overlapped lazy wave finding (Track A2b), and post-lock `t = 10, 16, 20` ABBA re-run (`screen_a1_D.json` already showed untouched path neutral at `0.9893-1.0364x`, and the final dispatch gate strictly isolates `stream >= 3` and `fresh >= 4`).

---

## 3. Full Final Matched ABBA (`evidence/final_low_D.json`, `evidence/final_low_J.json`)

Mirrored ABBA (`pairs = 4`, exact SHA-256 checked before timing).

| Key | D base (ms) | D cand (ms) | D ratio `[95% CI]` | D `cpu_r` | D `rss_r` | J base (ms) | J cand (ms) | J ratio `[95% CI]` | J `cpu_r` | J `rss_r` |
|---|---:|---:|---|---:|---:|---:|---:|---|---:|---:|
| `wd-256:stream:t1` | 331.90 | 332.56 | `1.0107 [0.9367, 1.0907]` | 0.9992 | 1.0027 | 296.27 | 297.47 | `1.0112 [0.9683, 1.0561]` | 1.0084 | 1.0014 |
| `wd-256:stream:t2` | 293.29 | 274.66 | `0.9339 [0.7675, 1.1365]` | 0.7448 | 0.9547 | 256.10 | 238.10 | `0.9254 [0.8233, 1.0402]` | 0.7809 | 0.9537 |
| `wd-256:stream:t3` | 212.61 | 217.58 | `1.0140 [0.9445, 1.0886]` | 1.0106 | 1.0026 | 186.95 | 184.85 | `0.9880 [0.8489, 1.1499]` | 0.9915 | 0.9987 |
| `wd-256:stream:t4` | 165.60 | 176.99 | `1.0753 [0.9460, 1.2222]` | 1.0543 | 1.0011 | 153.98 | 149.72 | `0.9533 [0.8454, 1.0751]` | 0.9637 | 1.0002 |
| `wd-256:fresh:t1` | 512.58 | 527.28 | `1.0183 [0.9725, 1.0663]` | 1.0128 | 1.0004 | 499.94 | 506.66 | `1.0182 [0.9177, 1.1296]` | 1.0072 | 1.0002 |
| `wd-256:fresh:t2` | 435.04 | 443.21 | `1.2197 [0.5543, 2.6836]` | 1.0372 | 1.0049 | 448.29 | 411.10 | `0.8708 [0.6544, 1.1588]` | 0.7669 | 1.0053 |
| `wd-256:fresh:t3` | 343.13 | 366.85 | `1.2221 [0.8852, 1.6872]` | 1.0375 | 1.0023 | 256.89 | 280.00 | `1.0752 [0.8412, 1.3744]` | 0.9573 | 0.9998 |
| `wd-256:fresh:t4` | 233.07 | 238.12 | `0.9943 [0.8266, 1.1961]` | 0.9998 | 0.9996 | 208.39 | 232.45 | `1.0085 [0.7700, 1.3208]` | 1.0300 | 1.0012 |
| `silesia:stream:t1` | 396.16 | 388.77 | `0.9718 [0.8673, 1.0888]` | 0.9830 | 1.0019 | 348.80 | 342.35 | `0.9671 [0.8603, 1.0872]` | 0.9871 | 1.0006 |
| `silesia:stream:t2` | 428.88 | 368.87 | `0.8659 [0.8096, 0.9260]` | 0.7459 | 0.9090 | 366.69 | 317.97 | `0.8559 [0.8268, 0.8860]` | 0.7370 | 0.9090 |
| `silesia:stream:t3` | 311.39 | 296.27 | `0.9532 [0.8928, 1.0176]` | 0.9613 | 1.0017 | 273.39 | 268.61 | `0.9844 [0.9162, 1.0577]` | 0.9652 | 0.9994 |
| `silesia:stream:t4` | 247.65 | 257.51 | `1.0491 [0.8408, 1.3091]` | 1.0489 | 1.0007 | 229.64 | 223.24 | `0.9954 [0.8539, 1.1604]` | 0.9894 | 1.0011 |
| `silesia:fresh:t1` | 546.65 | 540.96 | `1.0015 [0.9049, 1.1084]` | 0.9940 | 1.0003 | 503.64 | 499.46 | `0.9945 [0.9007, 1.0981]` | 0.9969 | 1.0002 |
| `silesia:fresh:t2` | 530.07 | 483.51 | `0.9014 [0.8595, 0.9453]` | 0.8220 | 1.0053 | 472.53 | 400.92 | `0.8491 [0.7651, 0.9424]` | 0.8041 | 1.0059 |
| `silesia:fresh:t3` | 360.77 | 362.66 | `0.9990 [0.9351, 1.0673]` | 0.9066 | 0.9998 | 347.81 | 307.50 | `0.9807 [0.7960, 1.2082]` | 0.8745 | 0.9996 |
| `silesia:fresh:t4` | 292.84 | 277.40 | `0.9772 [0.8524, 1.1202]` | 0.9493 | 1.0011 | 238.49 | 235.57 | `0.9966 [0.8405, 1.1816]` | 1.0116 | 1.0001 |
| `wd-256:cli:t1` | 339.39 | 346.64 | `1.0323 [0.9825, 1.0846]` | 1.0307 | 1.0017 | 309.19 | 316.48 | `1.0036 [0.9319, 1.0808]` | 1.0128 | 1.0015 |
| `wd-256:cli:t2` | 357.64 | 292.80 | `0.8252 [0.7850, 0.8674]` | 0.7214 | 0.9539 | 295.59 | 251.32 | `0.8818 [0.7994, 0.9727]` | 0.7469 | 0.9540 |
| `wd-256:cli:t3` | 251.94 | 261.10 | `1.0250 [0.9819, 1.0700]` | 1.0406 | 1.0009 | 224.91 | 214.49 | `0.9764 [0.8601, 1.1084]` | 0.9938 | 1.0013 |
| `wd-256:cli:t4` | 226.61 | 229.30 | `1.0092 [0.9769, 1.0425]` | 1.0271 | 0.9970 | 186.11 | 194.94 | `1.0216 [0.7069, 1.4765]` | 1.0004 | 0.9997 |
| `silesia:cli:t1` | 598.64 | 609.37 | `1.0258 [0.9605, 1.0955]` | 1.0238 | 1.0015 | 398.67 | 405.14 | `1.0075 [0.9523, 1.0658]` | 1.0005 | 1.0013 |
| `silesia:cli:t2` | 594.07 | 510.84 | `0.8368 [0.7274, 0.9626]` | 0.7218 | 0.8881 | 436.55 | 362.46 | `0.8283 [0.8014, 0.8561]` | 0.7235 | 0.9079 |
| `silesia:cli:t3` | 418.11 | 414.51 | `0.9978 [0.8073, 1.2333]` | 1.0006 | 1.0006 | 351.66 | 337.95 | `0.9693 [0.8750, 1.0737]` | 0.9775 | 1.0026 |
| `silesia:cli:t4` | 319.53 | 329.96 | `1.0046 [0.9039, 1.1166]` | 0.9969 | 1.0002 | 290.99 | 289.73 | `0.9733 [0.9097, 1.0414]` | 1.0105 | 0.9994 |

### High-Thread Guard (`evidence/screen_a1_D.json`, untouched `pipeline`)

| Key | ratio `[95% CI]` | `cpu_r` | `rss_r` |
|---|---|---:|---:|
| `wd-256:stream:t10` | `0.9893 [0.9520, 1.0281]` | 0.9901 | 1.0033 |
| `wd-256:stream:t20` | `1.0195 [0.9846, 1.0557]` | 1.0241 | 1.0005 |
| `silesia:stream:t10` | `1.0303 [0.9694, 1.0949]` | 1.0223 | 0.9996 |
| `silesia:stream:t20` | `1.0364 [0.9589, 1.1203]` | 1.0392 | 1.0025 |

### VM Rival Reference at `t = 2` (`evidence/baseline_curve.json`, medians)

- `wd-256:stream:t2`: `cand-J` `238.1 ms` vs `gzippy` `389.9 ms`, `rapidgzip-rust` `393.1 ms`, `rapidgzip` `407.9 ms`.
- `silesia:stream:t2`: `cand-J` `318.0 ms` vs `rapidgzip` `368.0 ms`, `rapidgzip-rust` `441.7 ms`, `gzippy` `495.2 ms`.
- `silesia:fresh:t2`: `cand-J` `400.9 ms` vs `rapidgzip` `464.8 ms`, `gzippy` `654.7 ms`.
- `wd-256:cli:t2`: `cand-J` `251.3 ms` vs `gzippy` `378.1 ms`, `rapidgzip` `435.9 ms`.
- `silesia:cli:t2`: `cand-J` `362.5 ms` vs `rapidgzip` `377.2 ms`, `gzippy` `460.0 ms`.

---

## 4. Verification Matrix

| Gate | Command / Artifact | Result |
|---|---|---|
| Format | `cargo fmt --check` | PASS |
| Clippy | `cargo clippy --all-targets --offline -- -D warnings` | PASS (0 warnings) |
| Rustdoc | `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --offline` | PASS (0 warnings) |
| Unit / CLI / Parity | `cargo test --all-targets --offline` | PASS (35 lib, 7 cli, 22 parity) |
| Checked Parity | `cargo test --profile checked --test parity --offline -- --test-threads=2` | PASS (22/22) |
| Error Parity | `research/decode_budget/errors.py` (`UPIGZ_SEED=8129`, 3,000 cases, 22,896 invalid calls) -> `evidence/errors_parity.json` | PASS (`differences: []`, SHA-256 `0b5b6f279ac0d78da2bc14f2afe43959ee4b1ca3490886439da74a2af59c38a2`) |
| Writer Recovery | `writers_ext.rs` (`t = 1, 2, 3, 4, 10, 16, 20`, both corpora) -> `evidence/writers_check.txt` | PASS (84/84 scenarios) |
| `RLIMIT_AS = 128 MiB` | `ulimit -v 131072` (`t = 2, 3`, both corpora) -> `evidence/rlimit_check.txt` | PASS (`stream` exact SHA-256 exit 0; `fresh` clean `Err(Io(Kind(OutOfMemory)))`, no abort) |

---

## 5. Reproduction & Exact-Head i9-10900K Handoff (No Submission)

```bash
# Build both layouts (Layout D and Layout J) from this exact branch HEAD
export RUSTFLAGS="-C target-cpu=x86-64-v3"
cargo build --release --offline --locked --target-dir "$S/build-cand-D"
export RUSTFLAGS="-C target-cpu=x86-64-v3 -C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=jcc+fused+jmp"
cargo build --release --offline --locked --target-dir "$S/build-cand-J"

# Run full matched verification against 8010a06 (D and J, pairs=6)
python3 research/low_worker/bench_utils.py compare "$S/rivals/launch" "$S/corpus" \
  research/low_worker/evidence/final_low_D.json \
  "$S/bin/base-D" "$S/bin/cand-D" "$S/bin/base-cli-D" "$S/bin/cand-cli-D" 4 501 \
  wd-256:stream:t1 wd-256:stream:t2 wd-256:stream:t3 wd-256:stream:t4 \
  wd-256:fresh:t1 wd-256:fresh:t2 wd-256:fresh:t3 wd-256:fresh:t4 \
  silesia:stream:t1 silesia:stream:t2 silesia:stream:t3 silesia:stream:t4 \
  silesia:fresh:t1 silesia:fresh:t2 silesia:fresh:t3 silesia:fresh:t4 \
  wd-256:cli:t1 wd-256:cli:t2 wd-256:cli:t3 wd-256:cli:t4 \
  silesia:cli:t1 silesia:cli:t2 silesia:cli:t3 silesia:cli:t4
```

For physical i9-10900K qualification (only after review; do **not** queue automatically):
1. Build exact HEAD of `research/low-worker-decoder` and `8010a06` in both `D` and `J` on the i9-10900K.
2. Run mirrored ABBA (`pairs >= 6`) across `t = 1, 2, 3, 4, 10, 16, 20` on `wd-256` and `silesia` (`stream`, `fresh`, `cli`), plus `libdeflate`, `ISA-L`, `gzippy`, and `rapidgzip` reference points.
3. Explicitly inspect `wd-256:fresh:t2` and `wd-256:fresh:t3` without VM preemption: keep `fresh` at `threads in 2..=3` only if `t = 3` wins cleanly on both corpora; otherwise narrow `fresh` to `threads == 2` to match `stream`.
4. Follow-up candidates worth trying next (not included here): Track A2b overlapped lazy wave finding (to recover the `17.8-36.2 ms` Silesia upfront finder barrier at `t = 2`) and clean `B1b` (`copy32` keeping `16 <= dst < 32` inline).
