# Qualification Handoff: `pay_once_fresh` Minimal 22-Cell Physical Run

**Status:** **RUNNABLE ADAPTER PREPARED (DRAFT) — NOT QUEUED, NOT TAGGED, NOT DISPATCHED, NO PRODUCTION MERGE, NO PR**  
**Date:** 2026-12-27  
**Queueing prerequisite:** Set `bench/i9-pay-once.frozen` to `status frozen`, tag `ready/bench-i9-pay-once`, and queue **only after** `bench-i9-w6` (`ready/bench-i9-w6` at `15649f7fc58b0f9084284c0b9db5b4b7fe17ee64`) completes, its bundle is read, and the owner approves.

---

## 1. Exact Pinned Artifacts & Integrity

| Item | Branch / Ref / Path | Exact Commit / Tree / SHA-256 |
|---|---|---|
| Qualification-ready branch (this handoff) | `origin/research/pay-once-qualification-ready` | Branched from CP9 `0c109680`, merged `ready/bench-i9-w6` `15649f7f`, adapter `44b60f3`, draft freeze `d760cf3`, docs `6389b31`, pin sync `1aea582` |
| Research branch (untouched) | `origin/research/fresh-output-pay-once` | Remains at CP9 `0c109680` |
| Preserved frozen forecast | `FROZEN_FORECAST.md`, `frozen_forecast.json` | Byte-identical to CP3 `7f1ede6` (`0`-byte diff) |
| Reconciliation & 6-miss resolution | [RECONCILIATION_AND_MISSES.md](RECONCILIATION_AND_MISSES.md) | Anchored to `269128ff` and `832366c2` |
| Frozen qualification protocol | [qualification/QUALIFICATION_PROTOCOL.md](qualification/QUALIFICATION_PROTOCOL.md) | 22 cells, 3 decisions (`fresh_ht`, `fresh_2t`, `fresh_mm`), `88` A/A intervals |
| Frozen plan & budget | [qualification/plan_frozen.json](qualification/plan_frozen.json) | `167` batches, `4,008` rounds, `24,048` processes, est. `1.32 h` (`8.0 h` cap) |
| Freeze manifest verifier | [qualification/freeze_manifest.py](qualification/freeze_manifest.py) | `python3 -I research/fresh_output_pay_once/qualification/freeze_manifest.py --verify` (`ALL SHA-256 MATCH (9 frozen files)`; corpora verified separately by `qual_corpus.py`, `w5_corpus.py`, `pay_once_corpus.py`, and `run.py:213,254`) |
| Runnable adapter & plan | `bench/physical_pay_once/{pay_once.py,plan.json,test_pay_once.py,child/}` | Portable repo-relative deps, route-aware cell IDs, `Hash` pins, routing/`spills == 0` gates |
| Deterministic corpus builder | `bench/pay_once_corpus.py` | Reproduces `mm-lead2b-wd64.gz`, `mm-10x-wd.gz`, `mm-bgzf-64k.gz` byte-for-byte from `wd-64.json.gz` |
| Recipe & machinery digest | `.just/i9-pay-once.just`, `bench/i9-pay-once-digest.sh` | Updated in `bench/i9-pay-once.frozen` after test additions |
| Draft freeze manifest | `bench/i9-pay-once.frozen` | `status draft` (refuses non-dry execution until W6 readback and owner approval) |
| Independent audit (CP7–CP9) | [audits/independent_review_qualification.md](audits/independent_review_qualification.md) | `PASS WITH WARNINGS` (`0` blockers; all 6 warnings resolved) |
| Independent audit (adapter branch) | [audits/independent_review_adapter.md](audits/independent_review_adapter.md) | `PASS WITH WARNINGS` (`0` blockers, `5` warnings, `5` nits; addressed below) |
| Qualified W3 control tree | `research/integration_candidate` | `8214dcd680ab678a146ca40c05cb01e6cdfd2cc3` (from `ce34024c`) |
| Repaired W5 control tree | `research/w5_candidate` | `2489e911ca014cb21ed9cf23f42ccc74ce19f220` (`#32` `230aa59`) |
| Running W6 reference tree | `research/w6_retained` (`ready/bench-i9-w6`) | `e01e3cb34bc0a8c3971bcacab17685fa069718ba` |
| Anchor W3 i9 receipt | `origin/evidence` `269128ff8ae104b124a3a3f95a8ef0bd325a778e` | tarball SHA-256 `e6d4211c82f41ce98888ceb7feb024452567195262de4670c747b8ff332007fb` |
| `.cargo` / `rust-toolchain.toml` | `ready/bench-i9-w6` | `1854a3f087a94d3d653b4b6e5c832e899b262079` / `2531363066597da03db142233145f41d1ce1d143` |

---

## 2. Implemented Adapter & End-to-End `DRY=1` Verification Receipt

The runnable adapter lives on `research/pay-once-qualification-ready` and leaves `src/`, root `Cargo.toml`, `bench/physical/`, `bench/physical_w5/`, `bench/physical_w6/`, `research/integration_candidate/`, `research/w5_candidate/`, `research/w6_retained/`, `.cargo/`, `rust-toolchain.toml`, `src/pay_once.rs`, and `src/pay_once_kernels.rs` untouched vs `15649f7f`, and leaves `bench/workstation-queue.txt` untouched vs `0c109680` (vs `15649f7f`, `bench/workstation-queue.txt:17` carries inherited commit `0fda0ae` from the `0c109680` side of the merge).

1. **Portable paths:**
   - `research/fresh_output_pay_once/Cargo.toml` uses `../w5_candidate` and `../integration_candidate`.
   - `research/fresh_output_pay_once/qualification/pay_once_budget.py` resolves `bench/physical` relative to `REPO_ROOT`, requires `--run`, and defaults `--corpora` to `<REPO_ROOT>/target/i9-qual/corpus`.
   - `bench/physical_pay_once/child/Cargo.toml` uses `../../../research/{fresh_output_pay_once,integration_candidate,w5_candidate}` with `lto = "fat"`, `codegen-units = 1`, `debug = "line-tables-only"`, and checked-in `Cargo.lock`.
   - Zero `/home/antigravity` references remain in adapter/portable files.
2. **Adapter behavior (`bench/physical_pay_once/`):**
   - Reuses `bench/physical/{panels,run,score,clock,mibz2/coop_measure}.py` and `bench/physical_w5/w5.py` unchanged.
   - Uses `w5.name(p)` for unique route-aware cell IDs across all 22 cells (including dual controls on `wd-64` at `t = 2, 10, 20`).
   - Enforces `oneshot` + `calloc_4k` only, exact `Hash` parity across all 8 corpora, exact `path` / `members` / `chunks_kept` routing, and `spills == 0` during pre-flight `PHYSICAL_SHA256=1`.
   - Scores `api` and `drop_inc` separately across `fresh_ht`, `fresh_2t`, and `fresh_mm`; `markdown()` delegates to `w5.markdown` with `W5` renamed to `pay_once_fresh` (preserving empty-`cells` handling and lowercase control names).
   - Preserves `w5.versus` / `score.py:257` behavior on `fresh_ht` (including `wd-64` quarter-chunk `256 KiB` control: zero gains yields `STOP` with `losses` recorded; mixed gain and loss yields `LOSS`). **Review note:** any post-run `fresh_ht: STOP` verdict must be inspected against `against["w3_m3a_lin_composed in 256 KiB chunks, ..."]["losses"]` because zero-gain dual `:256` regressions produce `STOP` rather than `LOSS`.
3. **Unit test & pre-flight gate results:**
   - `bench/physical/test_physical.py`: `58/58` OK (`35.946s`).
   - `bench/physical_w5/test_w5.py`: `29/29` OK (`3.113s`).
   - `bench/physical_pay_once/test_pay_once.py`: `15/15` OK (expanded after review to cover `BIAS` global invalidation and `pay_once_corpus` determinism/corruption checks; `14/14` ran inside the `DRY=1` run below).
   - `research/fresh_output_pay_once/qualification/freeze_manifest.py --verify`: `ALL SHA-256 MATCH (9 frozen files)` (note: checks the 9 `files_sha256` entries; the 8 corpora are verified separately by `qual_corpus.py`, `w5_corpus.py`, `pay_once_corpus.py`, and `run.py:213,254`).
   - `cargo test --release --locked -- --test-threads=1`: `16/16` OK (`4.92s`). *Note:* running tests in parallel previously hit a 1/15 scheduling contention flake in `tests/parity_and_adversarial.rs:874` (`fake_embedded_gzip_and_back_to_back_headers_exact`, assertion at line `946`: `chunks_kept=1` when Worker 0 finishes the ~2 MiB compressed tail before Worker 1 wakes; output bytes exact). `.just/i9-pay-once.just` passes `-- --test-threads=1` without modifying frozen `src/` or `tests/`.
4. **Full `DRY=1` recipe execution (`.just/i9-pay-once.just`, `20261227T162156Z`):**
   - `bench/pay_once_corpus.py make` generated all 3 multi-member corpora byte-for-byte against `plan_frozen.json`.
   - Dual release LTO builds verified (`target-cpu=x86-64-v3`, `-C lto`, `codegen-units=1`, `opt-level=3`):
     - `build/D` SHA-256 `c94a2b7fdc5342f75dc09c4d8577f3a665798b81f38d12f5cf201728d97a85d0` — `objdump` branches: `15,496` total, `2,031` crossing 32 bytes.
     - `build/J` SHA-256 `5905fe19530e961e4c5adf4278973c5dc132012aef97a90248a9f167b081fecf` — `objdump` branches: `15,496` total, `10` crossing 32 bytes (`0.49%` of `D`, satisfying `bench/physical/run.py:322`'s `j <= d / 20` gate; `QUALIFICATION_PROTOCOL.md:47`'s shorthand "zero" reflects the target rather than `run.py`'s threshold).
   - Pre-flight exactness gate: `18 decodes, every one the pinned SHA-256` (3 cells × 6 arms; routing and `spills == 0` gates passed).
   - Dry cells executed (3 cells × 2 batches × 12 rounds × 6 arms = `432` timed processes, `120 s` prep), scored, and bundled (`20261227T162156Z.tar.gz`, `2.9M`, temporary build/run outputs deleted afterward):
     - `DRY: NOT EVIDENCE (its plan is not the registered one): VALID: 1 of 3 decided: fresh_ht oneshot INVALID; fresh_2t oneshot PASS [api PASS, drop_inc PASS]; fresh_mm oneshot INVALID (three short cells, not evidence)` (short 24-round VM cells validate machinery only).
5. **Corpus SHA-256 digests (`bench/physical_pay_once/plan.json` & `plan_frozen.json`):**

| Corpus | `gz_bytes` | `gz_sha256` | `raw_bytes` | `raw_sha256` | `hash` |
|---|---:|---|---:|---|---|
| `wd-256.json.gz` | `40,095,641` | `630328ac20fc17662911ea662e00a8ac94abddcdd7b1daf26dd37af2b8d6fd13` | `268,385,295` | `5de4eebf486518c14592d6b3df4f289b26840e8b9fc2fbbc3d9e792b9efea868` | *(from W5 `plan.json`)* |
| `wd-64.json.gz` | `10,152,896` | `6eacb241a1a2ea6589921a2203cf39e33dfbcaf094a75d6ce153d455bc67ea7b` | `67,098,931` | `f01838cbc75502c032a68d12c433b813bb9572a06b3508ba12bf10026e014ed3` | `38d6689956c661e8` |
| `binary.tar.gz` | `4,914,340` | `5706fa95054126409220b2c82020000c4cd24085df694b99cc3bb9c636f49a96` | `17,428,480` | `bc871f1b1a706afef7932f4e97ef520631e9f2577ee3b9d0d096c3ecb76ab9e6` | *(from W5 `plan.json`)* |
| `source.tar.gz` | `387,871` | `c363af3bc09c654ce27dcabd7776f4cf20006930a1e2d233e3b30031efa59446` | `1,423,360` | `273ac5eac0e890d60e5ad74cfe6c2ddf3dbeff8cd9efe31619e1e96745b9a13d` | *(from W5 `plan.json`)* |
| `heldout-docs.tar.gz` | `16,814,485` | `600d22edac6f4ac7a2a20e8dec12309a111fecb4ffe44b5247ff9758999bef01` | `33,720,320` | `fdd2141a8e840c654c2d788306062c031eb79710233f98d5a742231f8e9941de` | *(from W5 `plan.json`)* |
| `mm-lead2b-wd64.gz` | `10,152,918` | `34d0987bd5b5034d68d547e8a2378d68f9c85432e95c709838ed4eeda2b9417c` | `67,098,933` | `f5cf913cfa686fda1388338fe746f3f02729d6e59f3d52cf650be4c28be02eae` | `a2edbe4451ca3e29` |
| `mm-10x-wd.gz` | `10,198,522` | `f03997a2b5e61556297708676bb52105537ea01326b9639437b6ad682457d2ff` | `67,098,931` | `f01838cbc75502c032a68d12c433b813bb9572a06b3508ba12bf10026e014ed3` | `38d6689956c661e8` |
| `mm-bgzf-64k.gz` | `1,204,591` | `d2fbbd0651b22fc255f195e2270c7b2da8d58407c7162cee6956ce4ae59a8200` | `8,388,608` | `46ad35368b969e71e32176d80cc09746f3b1ba49a6aa1115386106895248e3c4` | `99633325c3c2bba9` |

6. **Remaining gates before queueing (NOT done yet):**
   - Wait for `bench-i9-w6` readback and owner approval.
   - Change `status draft` to `status frozen` in `bench/i9-pay-once.frozen`, tag `ready/bench-i9-pay-once`, and append one row to `bench/workstation-queue.txt` (`expect=1.5h`, budget `8h`).

---

## 3. Explicit Post-`bench-i9-w6` Follow-Up Option (Not In This Freeze)

Once `bench-i9-w6` reports physical i9 data on `swar_finder` (`52.18 Ir/B` vs `repaired_finder` `67.21 Ir/B`), swapping `swar_finder` into `pay_once_fresh` is a separate follow-up candidate requiring its own freeze and review. Do **not** double-count stored-block savings between `bench-i9-w6` and `pay_once_fresh`.

