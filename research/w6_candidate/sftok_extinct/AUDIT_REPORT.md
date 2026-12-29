# Independent Post-Evaluation Audit #2 (`frozen_auditor`) — `research/w6-sftok-extinct`

**Read-only audit:** Zero files edited or created in the repository or workspace. All numbers below were independently recomputed directly from git state, the release binary, `disjoint_v2_overlap_audit.json`, `disjoint_v2_eval_results.json`, `disjoint_v2_eval_summary.txt`, `FROZEN_FORECAST_V2.md`, and raw `.cg` files under `scratch/cg_dv2/`.

---

## Executive Verdict Table

| # | Audit Item / Claim | Verdict | Key Verified Evidence |
|---|---|---|---|
| 1a | `CP2-Freeze` commit `e3b13fee075682ce87f54b06a7a1110b8e6be089` & `HEAD` match `FROZEN_FORECAST_V2.md` | **PASS** | `branch=research/w6-sftok-extinct`, `HEAD=e3b13fee075682ce87f54b06a7a1110b8e6be089`, `eval_results.freeze_sha` matches |
| 1b | `git diff e3b13fee075682ce87f54b06a7a1110b8e6be089 -- research/w6_candidate/src` is empty | **PASS** | `0` bytes output |
| 1c | Release binary SHA-256 == `54cecad7a15caf4d42ad0ab68416c0f3638af98511971e9534bc0abf4cbad44f` | **PASS** | Exact match via `sha256sum`, `FROZEN_FORECAST_V2.md`, and `disjoint_v2_eval_results.json` |
| 2a | Zero touches since `32339d6` to preserved paths (`sftok_graft/*`, `docs/journal/2026-12-27-w6-sftok-graft.md`, `{fresh_w6,swar_finder,dispatch,l2_copy,fast_tables}.rs`, root `src/`, `Cargo.toml`, `Justfile`, `bench/workstation-queue.txt`, `lean/`) | **PASS** | `18` changed tracked files in `32339d6..HEAD`, `0` forbidden hits; `5` untracked files all under `research/w6_candidate/sftok_extinct/` |
| 2b | `0` `unsafe` blocks/fns in `research/w6_candidate/src/` | **PASS** | Only `#![forbid(unsafe_code)]` attributes and comments appear on `grep -rn "unsafe"` |
| 3 | Overlap audit: 31 prior corpora indexed, 12 `disjoint-v2` candidates, 11 `CLEAN` (`0.000%` tar & `<0.50%` CDC), 1 `EXCLUDED_OVERLAP` (`dv2-llvm-elf-l9-12`, `4.158%` CDC) | **PASS** | `len(prior)=31`; 11 `CLEAN` have max tar overlap `0.000000%` and max CDC overlap **`0.000000%`**; excluded `dv2-llvm-elf-l9-12`: `tar=0.000000%`, `cdc=4.157732%` (`1363257/32788480`) |
| 4a | Parity `528/528` (`failures=0`), `notify_all==1` & `direct_c0==1` on all 10 single-member corpora | **PASS** | `11*4*2*6=528`, `failures=0`, `fail_list=[]`; `0` violations across `10*6=60` `t=4` runs (and `0` across `t=10` single-member runs); `dv2-multimember-10` has `members=notify_all=direct_c0=6` on all 6 arms |
| 4b | Independent recomputation of Rule 1–5 & verbatim verdicts (`sel` & `last`) | **PASS** | Exact match to `disjoint_v2_eval_results.json` and `disjoint_v2_eval_summary.txt`: `probe384k_sel=STOP` (R3 fail: `dv2-stored-8 +5.3646% > +3.0%`), `probe384k_last=CONDITIONAL` (R1 fail: `dv2-big-dyn-multiwave +2.5389%` vs `w5`) |
| 4c | Forensic `dv2-stored-8 t=4`: `sel +5.365%`, `all -5.29%` are `+2,097,312` / `-2,097,120` `__memset_avx2_unaligned_erms` (`2 MiB` pool zero-fill artifact, `rf_chunks=0`), `t=10` is `-0.01%` | **PASS** | Verified verbatim from raw `.cg` files; even baseline `w6_stream_ht` jumps `+2,097,216` between `LL20M` and `LL256K`! Non-`__memset` `t4 sel-w6` is only `+21,800` Ir (`+0.0552%`); `t10 sel` is `-0.0060%` |
| 4d | `dv2-perl-10 t=4` (`+2.945%` `sel`/`+2.944%` `last`): genuine late dynamic extinction (`w6 ext=2` vs `sel ext=1, rf_chunks=1`) | **PASS** | Verified from stats & `.cg` per-function diffs (`body_tokens_probe +5,380,012`, `body_tokens_ringfree +20,336,336` vs `body_direct_u8 -18,253,192`) |
| 4e | `dv2-big-dyn-multiwave`, `dv2-llvm-elf-16`, `fresh_ni`, `probe384k_all` Pass-2 serialization (`cv_waits: 8 -> 33`) | **PASS** | All verified exactly |
| 4f | Wall-time `load1 < 0.6` compliance | **PARTIAL** | `5/12` wall runs started at `load1 >= 0.60` after `max_wait_s=90`: `dv2-vim-10 t=4` (`0.71`), `dv2-man-10 t=4` (`0.60`), `dv2-perl-10 t=4` (`0.60`), `dv2-cmake-10 t=4` (`0.60`), `dv2-big-dyn-multiwave t=10` (`0.60`). Also `dv2-nmap-10` was omitted from `WALL_T4_SUBSET` (5/6 dynamic corpora timed). `dv2-big-dyn-multiwave t=4` was clean (`load1=0.57`). |
| 5a | Verdict soundness (distinguishing verbatim frozen verdict vs substantive engineering assessment) | **PASS (with mandatory distinction)** | Verbatim frozen verdict MUST remain **`STOP`** (`probe384k_sel`) / **`CONDITIONAL`** (`probe384k_last`) with zero silent refit; substantively, once the non-causal `2 MiB __memset` artifact is accounted for, `probe384k_sel` achieves R1–R5 (`dv2-stored-8` non-memset `+0.0552%` `t=4`, `-0.0060%` `t=10`) while still showing a real `+2.945%` late-extinction miss on `dv2-perl-10` |
| 5b | AI attribution compliance (`32339d6..HEAD`) & no new `ready/*` tags | **PASS** | `3 commit(s) in 32339d6..HEAD — clean: no AI attribution` (exit 0). Only pre-existing tag `ready/bench-i9-race` (`9b840c08de0b11a959e533c5fa09e1dfc7d12af2`, `2026-11-22`). |

---

## 1. Freeze & Binary Identity
- Branch / HEAD: `research/w6-sftok-extinct` at `e3b13fee075682ce87f54b06a7a1110b8e6be089` (`w6-sftok-extinct: CP2-Freeze ProbeBridgeToRf(384K) + B1-B5 fixes + forecast`).
- `git diff e3b13fee075682ce87f54b06a7a1110b8e6be089 -- research/w6_candidate/src` returned `0` bytes.
- Binary `research/w6_candidate/target/release/upigz_w6_candidate` SHA-256:
  `54cecad7a15caf4d42ad0ab68416c0f3638af98511971e9534bc0abf4cbad44f` (matches `FROZEN_FORECAST_V2.md` and `disjoint_v2_eval_results.json`).

## 2. Preserved Files & `unsafe` Hygiene
- `git diff --name-only 32339d6..HEAD` lists exactly 18 files: 13 under `research/w6_candidate/sftok_extinct/` and 5 under `research/w6_candidate/src/` (`lib.rs`, `main.rs`, `pipeline.rs`, `sftok_ext.rs`, `tokens.rs`).
- Untracked files (`git status --short`): only 5 files under `research/w6_candidate/sftok_extinct/` (`build_disjoint_v2.py`, `disjoint_v2_eval_results.json`, `disjoint_v2_eval_summary.txt`, `disjoint_v2_overlap_audit.json`, `eval_disjoint_v2.py`).
- Zero touches to `research/w6_candidate/sftok_graft/*`, `docs/journal/2026-12-27-w6-sftok-graft.md`, `fresh_w6.rs`, `swar_finder.rs`, `dispatch.rs`, `l2_copy.rs`, `fast_tables.rs`, root `src/`, root `Cargo.toml`, `Justfile`, `bench/workstation-queue.txt`, or `lean/`.
- `grep -rn "unsafe" research/w6_candidate/src/` confirms `#![forbid(unsafe_code)]` on `lib.rs` and `main.rs` and zero `unsafe` blocks or functions (all other hits are doc comments).

## 3. Overlap Audit (`disjoint_v2_overlap_audit.json`)
- `prior_count`: `31` (actual `len(prior) == 31`).
- `disjoint_v2`: `12` candidates (`11` `CLEAN`, `1` `EXCLUDED_OVERLAP`).
- All 11 `CLEAN` corpora have `tar_overlap_pct = 0.000000%` and **`cdc_overlap_pct = 0.000000%`** (well below `< 0.50%`).
- Excluded: `dv2-llvm-elf-l9-12` (`tar_overlap_pct = 0.000000%`, `cdc_overlap_pct = 4.157732%`, `1,363,257 / 32,788,480` B).
- `disjoint_v2_eval_results.json` evaluated strictly the 11 `CLEAN` corpora.

## 4. Evaluation Receipts, Independent Rule Recomputation & Forensics

### 4.1 Parity & `notify_all` / `direct_c0`
- Parity: `528/528` (`11 × 4 × 2 × 6`), `failures=0`, `fail_list=[]`.
- `t=4` single-member (`10` corpora × `6` arms = `60` runs): `0` violations of `notify_all == 1` and `direct_c0 == 1`. (`t=10` single-member subset: also `0` violations.)
- `t=4 dv2-multimember-10`: `members = 6`, `notify_all = 6`, `direct_c0 = 6` across all 6 arms.

### 4.2 Verbatim Rule 1–5 Recomputation vs `FROZEN_FORECAST_V2.md`

**`w6_stream_ht_probe384k_sel` (Primary Candidate):**
- `Hard=True` (`528/528`, single-member `na=1, dc0=1`)
- `R1=True`: `med_ir = -4.5415%` (`<= -3.0%`), `win_ir = 5/6 (0.833 >= 0.8)`, `win_dl = 6/6 (1.000 >= 0.8)`, `beat_w5 = 6/6`
  - `dv2-big-dyn-multiwave`: `Ir=-2.7967%`, `DLmw256K=-3.9414%`, `vs_w5=-0.1714%`
  - `dv2-cmake-10`: `Ir=-10.4062%`, `DLmw256K=-7.6653%`, `vs_w5=-21.8188%`
  - `dv2-man-10`: `Ir=-6.1380%`, `DLmw256K=-6.3681%`, `vs_w5=-11.1851%`
  - `dv2-nmap-10`: `Ir=-3.3397%`, `DLmw256K=-3.1820%`, `vs_w5=-10.4262%`
  - `dv2-perl-10`: `Ir=+2.9450%`, `DLmw256K=-3.0086%`, `vs_w5=-1.9147%`
  - `dv2-vim-10`: `Ir=-5.7434%`, `DLmw256K=-8.7043%`, `vs_w5=-11.2036%`
- `R2=True`: `worst_bm = -0.0024%` vs `worst_sftok = +0.2118%` (strictly better)
  - `dv2-fonts-12`: `Ir=-0.0119%`, `DLmw256K=+0.7562%` (`sftok Ir=-0.5678%`)
  - `dv2-llvm-elf-16`: `Ir=-1.7919%`, `DLmw256K=-1.7093%` (`sftok Ir=+0.2118%`)
  - `dv2-mixed-sd-10`: `Ir=-0.0024%`, `DLmw256K=+0.3023%` (`sftok Ir=-0.0672%`)
- **`R3=False` (STOP TRIGGERED):**
  - `dv2-multimember-10`: `Ir=-0.0180%`, `DLmw256K=-0.1099%`
  - `dv2-stored-8`: **`Ir=+5.3646%`** (`> +3.0%` STOP threshold!), `DLmw256K=-15.8621%`
- `R4=True`: `dv2-llvm-elf-16=+0.11515%`, `dv2-mixed-sd-10=-0.00025%`, `dv2-vim-10=-0.01912%` (all within `±0.2%`)
- `R5=True`: `dyn_wall_med=+1.441%`, `mw=+1.441%` (`vim=-4.06%`, `man=+5.81%`, `perl=+9.26%`, `cmake=-2.25%`, `big-dyn-multiwave=+1.44%`)
- **Recomputed verbatim verdict: `STOP`** (matches stored JSON & summary exactly).

**`w6_stream_ht_probe384k_last` (Zero-Stall Control):**
- `Hard=True`
- **`R1=False`**: `med_ir=-4.5236%`, `win_ir=5/6 (0.833)`, `win_dl=6/6 (1.000)`, **`beat_w5=5/6`** (`dv2-big-dyn-multiwave` is **`+2.5389%` vs `w5_highthread`**; `-0.1577%` vs `w6_stream_ht`)
- `R2=True`: `worst_bm=+0.2095%` vs `worst_sftok=+0.2118%` (passes by `0.0023` pp on `dv2-llvm-elf-16`!)
- `R3=True`: `dv2-multimember-10 Ir=-0.0098% / DLmw=-0.3960%`, `dv2-stored-8 Ir=+0.0239% / DLmw=+0.2509%`
- `R4=True`: `dv2-llvm-elf-16=-0.00303%`, `dv2-mixed-sd-10=+0.00033%`, `dv2-vim-10=-0.08020%`
- `R5=True`: `dyn_wall_med=+0.286%`, `mw=-0.182%` (`vim=-0.27%`, `man=+1.89%`, `perl=+7.77%`, `cmake=+0.29%`, `big-dyn-multiwave=-0.18%`)
- **Recomputed verbatim verdict: `CONDITIONAL`** (matches stored JSON & summary exactly).

### 4.3 Forensic Verification: `dv2-stored-8` (`2 MiB __memset` Pool Zero-Fill Artifact)
Directly parsed from `scratch/cg_dv2/{t4,t10}_dv2-stored-8_{LL20M,LL256K}_stream_*.cg` (`rf_chunks=0`, `ext=8(st=7)` on `w6`, `last`, `sel`, `all`):

| Run | `w6_stream_ht` `__memset` | `sftok_direct` | `probe384k_last` | `probe384k_sel` | `probe384k_all` | `s1i_all` |
|---|---:|---:|---:|---:|---:|---:|
| `t4 LL20M` | `13,441,301` | `13,441,397` (`+96`) | `13,441,397` (`+96`) | `15,538,613` (**`+2,097,312`**) | `11,344,181` (**`-2,097,120`**) | `11,344,085` (**`-2,097,216`**) |
| `t4 LL256K` | `15,538,517` | `13,441,397` (`-2,097,120`) | `15,538,613` (`+96`) | `11,344,181` (**`-4,194,336`**) | `11,344,181` (**`-4,194,336`**) | `13,441,301` (`-2,097,216`) |
| `t10 LL20M` | `15,972,160` | `15,972,256` (`+96`) | `15,972,256` (`+96`) | `15,972,256` (`+96`) | `15,972,256` (`+96`) | `15,972,160` (`+0`) |
| `t10 LL256K` | `15,972,160` | `15,972,256` (`+96`) | `15,972,256` (`+96`) | `15,972,256` (`+96`) | `15,972,256` (`+96`) | `15,972,160` (`+0`) |

- Every `t=4` `__memset_avx2_unaligned_erms` count across all arms is quantized in exact steps of `2,097,152` B (`2 MiB`), including baseline `w6_stream_ht` itself changing by **`+2,097,216`** solely between `LL20M` and `LL256K`!
- On `t4 LL20M`, `sel - w6` total Ir diff is `+2,119,112`, of which `+2,097,312` is `__memset_avx2_unaligned_erms`; non-`__memset` diff is **`+21,800` Ir (`+0.0552%` of `t4 w6` net Ir)**.
- On `t4 LL256K`, `sel - w6` is **`-4,194,336`** (`-2 × 2 MiB`), explaining the spurious `-15.86%` `DLmw_256K` "win" on `sel` (and `-15.45%` on `all`).
- On `t10 dv2-stored-8 LL20M`, `sel` net Ir is `42,708,763` vs `w6` `42,711,306` (**`-0.0060%`**, rounded `-0.01%`).

### 4.4 Forensic Verification: `dv2-perl-10 t=4` (Genuine Late Extinction Miss)
- `--stats`: `w6_stream_ht` `chunks=3/3 ext=2 rf=0` vs `sftok_direct`, `probe384k_sel`, `probe384k_last` all `chunks=3/3 ext=1 rf=1`. (`probe384k_all` and `s1i_all`: `ext=1 rf=2`.)
- `t4 LL20M` `sel - w6` net Ir: `187,362,639` vs `182,002,681` (`+5,359,958`, **`+2.9450%`**; `last`: `+2.9439%`; `sftok_direct`: `+1.7476%`).
- Top per-function diffs (`sel - w6`):
  - `body_tokens_probe`: **`+5,380,012`** (384K probe cost)
  - `body_tokens_ringfree::<false>`: `+20,336,336` vs `body_direct_u8`: `-18,253,192` (`+2,083,144` net)
  - `replay_prefix_bce_crc_stripe`: `+11,219,540` vs `body_tokens`: `-12,406,766` (`-1,187,226` net)
- Confirmed: genuine late dynamic extinction past the probe horizon (`~445.8 KiB`), NOT a pool zero-fill artifact.

### 4.5 Other Key Corpora & Ablations
- **`dv2-big-dyn-multiwave`**:
  - `t=4` (`chunks=19/19 ext=1`): `w6` `Ir/B=32.2926`, `cv_waits=8/13`, `call_us=49,071`; `sel` `rf=4`, `-2.797% Ir/B / -3.94% DLmw256K`, `cv_waits=7/14`, wall **`+1.44%`** (`53.52` vs `52.76 ms`, `load1=0.57`); `last` `rf=1`, `-0.158% Ir/B / -0.29% DLmw256K` (`+2.539%` vs `w5`), wall `-0.18%`; **`probe384k_all`** `rf=18`, `-14.887% Ir/B / -21.03% DLmw256K`, **`cv_waits: 8 -> 33`** (`cv_wakes: 13 -> 54`), single-shot `--stats call_us: 49,071 -> 78,301` (`+59.6%`), `1w+9r` net wall `+1.9%` (`53.77` vs `52.76 ms`, `none=38.87 ms`, `w6 IQR=7.20 ms`).
  - `t=10` (`chunks=19/19 ext=1`): `sel` `rf=1`, `-0.19% Ir/B / +0.2% DLmw256K`, wall `-9.7%` (`63.52` vs `70.36 ms`, `load1=0.60`); `last` `rf=1`, `-0.16% / +0.1%`, wall `-8.4%`; `all` `rf=18`, `-14.91% / -20.7%`, `cv_waits: 24 -> 65`, wall `+0.8%`.
- **`dv2-llvm-elf-16`**:
  - `t=4` (`chunks=10/10 ext=6`): `sel` `rf=1`, `-1.792% Ir/B / -1.71% DLmw256K`, wall `+7.0%` (`36.24` vs `33.87 ms`, `load1=0.55`); `last` `rf=0`, `+0.210% / +0.21%`, wall `+6.3%`; `sftok_direct` `rf=2`, `+0.212% / -4.72%`, wall `+2.1%`; `all` `rf=8, ext=2`, `-7.651% / -12.98%`, wall `+13.3%`.
  - `t=10` (`chunks=10/10 ext=6`): `sel` `rf=0`, `+0.05% / +0.9%`, wall `+10.2%` (`43.58` vs `39.56 ms`, `load1=0.57`); `last` `rf=0`, `-0.07% / +1.5%`, wall `+7.4%`; `sftok_direct` `rf=1`, `+1.98% / -0.7%`, wall `+7.8%`; `all` `rf=8, ext=2`, `-7.95% / -14.0%`, wall `+21.1%`.
- **`fresh_ni` (`t=4, LL20M`)**: all arms well within `±0.2%` on all 3 corpora:
  - `dv2-llvm-elf-16`: `sel=+0.1152%`, `last=-0.0030%`, `all=+0.0772%`, `s1i=+0.0774%`
  - `dv2-mixed-sd-10`: `sel=-0.0002%`, `last=+0.0003%`, `all=+0.0260%`, `s1i=+0.0261%`
  - `dv2-vim-10`: `sel=-0.0191%`, `last=-0.0802%`, `all=-0.0246%`, `s1i=-0.0245%`

### 4.6 Wall-Time `load1` & Coverage Caveats
Strict `< 0.6` was **not** met on 5 of 12 wall-time blocks (after `max_wait_s=90` expired in `wait_idle`):
- `[t4] dv2-vim-10`: `load1=0.71` (`> 0.6`)
- `[t4] dv2-man-10`: `load1=0.60` (`>= 0.6`)
- `[t4] dv2-perl-10`: `load1=0.60` (`>= 0.6`)
- `[t4] dv2-cmake-10`: `load1=0.60` (`>= 0.6`)
- `[t10] dv2-big-dyn-multiwave`: `load1=0.60` (`>= 0.6`)
- The remaining 7 blocks were strictly `< 0.6` (`0.55–0.57`), including `[t4] dv2-big-dyn-multiwave` (`load1=0.57`).
- Also note: `dv2-nmap-10` is classified in `DYNAMIC_NAMES` (6 corpora) but was omitted from `WALL_T4_SUBSET` (so Rule 5 evaluated 5/6 dynamic corpora).

## 5. Verdict Soundness & Compliance
- **Verbatim Pre-Registered Verdict (NO REFIT):**
  - `w6_stream_ht_probe384k_sel`: **`STOP`** (triggered by Rule 3 `dv2-stored-8 t=4 Ir/B = +5.3646% > +3.0%`).
  - `w6_stream_ht_probe384k_last`: **`CONDITIONAL`** (Rule 1 failed `beat_w5_all=5/6` on `dv2-big-dyn-multiwave +2.5389%`; Rule 2 passed by only `0.0023` pp on `dv2-llvm-elf-16`).
- **Substantive Engineering Assessment (explicitly separate from the frozen verdict):**
  - The sole `STOP` trigger on `probe384k_sel` is **non-causal**: a scheduling-dependent `±2 MiB` `__memset_avx2_unaligned_erms` zero-fill shift (`rf_chunks=0`) that also swings baseline `w6_stream_ht` by `2 MiB` between `LL20M` and `LL256K` on the exact same binary. Excluding `__memset`, `dv2-stored-8 t=4 sel-w6` is `+0.0552%` and `t=10` is `-0.0060%`.
  - Under that non-causal diagnostic note, `probe384k_sel` still shows **one real algorithmic regression**: `dv2-perl-10 t=4` `+2.9450%` Ir/B (late extinction past `~445.8 KiB`), plus elevated VM wall times on `perl` (`+9.26%`, `load1=0.60`), `man` (`+5.81%`, `load1=0.60`), and `llvm-elf-16` (`+7.0% t=4`, `+10.2% t=10`, both `load1 < 0.6`).
  - **Recommended governance action:** Record the verbatim frozen verdict (`STOP` / `CONDITIONAL`) unaltered in all primary receipts. Do **not** silently refit Rule 3 post-hoc; any follow-up must either be a fresh pre-registered round with a `__memset`/pool-zeroing-invariant measurement protocol (or pre-warmed/fixed pool initialization) and physical i9 validation.
- **Attribution & Tags:** `check_ai_attribution.py range 32339d6..HEAD` -> `3 commit(s) in 32339d6..HEAD`, `clean: no AI attribution` (exit `0`). No new `ready/*` tags (`ready/bench-i9-race` predates this branch at `2026-11-22`).
