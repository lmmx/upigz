# Qualification Handoff: `pay_once_fresh` Minimal 22-Cell Physical Run

**Status:** **PREPARED ONLY — NOT QUEUED, NOT TAGGED, NOT DISPATCHED, NO PRODUCTION MERGE, NO PR**  
**Date:** 2026-12-27  
**Queueing prerequisite:** Queue **only after** `bench-i9-w6` (`ready/bench-i9-w6` at `15649f7fc58b0f9084284c0b9db5b4b7fe17ee64`) completes and its bundle is read.

---

## 1. Exact Pinned Artifacts & Integrity

| Item | Branch / Ref / Path | Exact Commit / Tree / SHA-256 |
|---|---|---|
| Research branch (this handoff) | `origin/research/fresh-output-pay-once` | CP6 `3eeefa0` -> CP7 `7b4b529` -> CP8 `066634f` -> CP9 (`HEAD`) |
| Preserved frozen forecast | `FROZEN_FORECAST.md`, `frozen_forecast.json` | Byte-identical to CP3 `7f1ede6` (`0`-byte diff) |
| Reconciliation & 6-miss resolution | [RECONCILIATION_AND_MISSES.md](RECONCILIATION_AND_MISSES.md) | Anchored to `269128ff` and `832366c2` |
| Frozen qualification protocol | [qualification/QUALIFICATION_PROTOCOL.md](qualification/QUALIFICATION_PROTOCOL.md) | 22 cells, 3 decisions (`fresh_ht`, `fresh_2t`, `fresh_mm`), `88` A/A intervals |
| Frozen plan & budget | [qualification/plan_frozen.json](qualification/plan_frozen.json) | `4,008` rounds, `24,048` processes, est. `1.32 h` (`8.0 h` cap) |
| Freeze manifest verifier | [qualification/freeze_manifest.py](qualification/freeze_manifest.py) | `python3 -I research/fresh_output_pay_once/qualification/freeze_manifest.py --verify` |
| Independent audit receipt | [audits/independent_review_qualification.md](audits/independent_review_qualification.md) | `PASS WITH WARNINGS` (`0` blockers; all 6 warnings resolved) |
| Qualified W3 control tree | `research/integration_candidate` | `8214dcd680ab678a146ca40c05cb01e6cdfd2cc3` (from `ce34024c`) |
| Repaired W5 control tree | `research/w5_candidate` | `2489e911ca014cb21ed9cf23f42ccc74ce19f220` (`#32` `230aa59`) |
| Running W6 reference tree | `research/w6_retained` (`ready/bench-i9-w6`) | `e01e3cb34bc0a8c3971bcacab17685fa069718ba` |
| Anchor W3 i9 receipt | `origin/evidence` `269128ff8ae104b124a3a3f95a8ef0bd325a778e` | tarball SHA-256 `e6d4211c82f41ce98888ceb7feb024452567195262de4670c747b8ff332007fb` |
| `.cargo` / `rust-toolchain.toml` | `ready/bench-i9-w6` | `1854a3f087a94d3d653b4b6e5c832e899b262079` / `2531363066597da03db142233145f41d1ce1d143` |

---

## 2. Main-Project Wiring Checklist (When Creating `bench/physical_pay_once/`)

This branch intentionally leaves `src/`, root `Cargo.toml`, `Justfile`, `bench/`, and `bench/workstation-queue.txt` untouched. To wire the runnable recipe on a qualification branch after `bench-i9-w6` finishes:

1. **Replace hardcoded local worktree paths:**
   - In `research/fresh_output_pay_once/Cargo.toml:8-9`, change `/home/antigravity/wt/ref-w6-ready/research/{w5_candidate,integration_candidate}` to repo-relative paths (`../../../research/{w5_candidate,integration_candidate}` or `../{w5_candidate,integration_candidate}` matching the target layout).
   - If re-running `qualification/pay_once_budget.py`, replace `REF_BENCH_PHYS`, `RECEIPT_RUN`, and `CORPORA_DIR` (`pay_once_budget.py:21,27-28`) with local workstation/integration paths.
2. **Add thin `bench/physical_pay_once/` adapter + `child/` crate** (mirroring `bench/physical_w6/`):
   - Reuse `bench/physical/{panels,run,score,clock,mibz2/coop_measure}.py` and `bench/physical_w5/w5.py` unchanged.
   - Override `panels.name(p)` to include `route` and `ctrl` (required because `wd-64` carries dual controls at `t = 2, 10, 20`; calling `bench/physical/panels.py:check()` directly on `plan_frozen.json` flags those 3 duplicate `(mode, how, corpus, threads)` names).
   - Populate `corpora[k]["hash"]` with each corpus's 64-bit `Hash` digest before running `score.py` (`score.py:117,364`).
   - Emit `po_path`, `po_chunks_kept`, and `po_spills` during pre-flight `PHYSICAL_SHA256=1` exactness checks so the routing gate enforces `po_spills == 0` and exact path dispatch.
   - Build both layouts `D` (`-C target-cpu=x86-64-v3`) and `J` (`+ -C llvm-args=-x86-align-branch-boundary=32 -C llvm-args=-x86-align-branch=fused+jcc+jmp`) with `lto = "fat"`, `codegen-units = 1`, and verify zero 32-byte branch crossings in `J` via `objdump -d -C`.
3. **Verify corpora SHA-256 digests (`plan_frozen.json`):**
   - Standard (`bench/qual_corpus.py`): `wd-256.json.gz`, `wd-64.json.gz`, `binary.tar.gz`, `source.tar.gz`.
   - Held-out & multi-member (from `origin/bench-data`): `heldout-docs.tar.gz`, `mm-lead2b-wd64.gz`, `mm-10x-wd.gz`, `mm-bgzf-64k.gz`.

| Corpus | `gz_bytes` | `gz_sha256` | `raw_bytes` | `raw_sha256` |
|---|---:|---|---:|---|
| `wd-256.json.gz` | `40,095,641` | `630328ac20fc17662911ea662e00a8ac94abddcdd7b1daf26dd37af2b8d6fd13` | `268,385,295` | `5de4eebf486518c14592d6b3df4f289b26840e8b9fc2fbbc3d9e792b9efea868` |
| `wd-64.json.gz` | `10,152,896` | `6eacb241a1a2ea6589921a2203cf39e33dfbcaf094a75d6ce153d455bc67ea7b` | `67,098,931` | `f01838cbc75502c032a68d12c433b813bb9572a06b3508ba12bf10026e014ed3` |
| `binary.tar.gz` | `4,914,340` | `5706fa95054126409220b2c82020000c4cd24085df694b99cc3bb9c636f49a96` | `17,428,480` | `bc871f1b1a706afef7932f4e97ef520631e9f2577ee3b9d0d096c3ecb76ab9e6` |
| `source.tar.gz` | `387,871` | `c363af3bc09c654ce27dcabd7776f4cf20006930a1e2d233e3b30031efa59446` | `1,423,360` | `273ac5eac0e890d60e5ad74cfe6c2ddf3dbeff8cd9efe31619e1e96745b9a13d` |
| `heldout-docs.tar.gz` | `16,814,485` | `600d22edac6f4ac7a2a20e8dec12309a111fecb4ffe44b5247ff9758999bef01` | `33,720,320` | `fdd2141a8e840c654c2d788306062c031eb79710233f98d5a742231f8e9941de` |
| `mm-lead2b-wd64.gz` | `10,152,918` | `34d0987bd5b5034d68d547e8a2378d68f9c85432e95c709838ed4eeda2b9417c` | `67,098,933` | `f5cf913cfa686fda1388338fe746f3f02729d6e59f3d52cf650be4c28be02eae` |
| `mm-10x-wd.gz` | `10,198,522` | `f03997a2b5e61556297708676bb52105537ea01326b9639437b6ad682457d2ff` | `67,098,931` | `f01838cbc75502c032a68d12c433b813bb9572a06b3508ba12bf10026e014ed3` |
| `mm-bgzf-64k.gz` | `1,204,591` | `d2fbbd0651b22fc255f195e2270c7b2da8d58407c7162cee6956ce4ae59a8200` | `8,388,608` | `46ad35368b969e71e32176d80cc09746f3b1ba49a6aa1115386106895248e3c4` |

4. **Dry-run & queue:** Run `just bench-i9-pay-once 1` on any host, run `bench/physical` unit tests on the adapter, freeze `bench/i9-pay-once.frozen`, tag `ready/bench-i9-pay-once`, and add one row to `bench/workstation-queue.txt` (`expect=1.5h`, budget `8h`).

---

## 3. Explicit Post-`bench-i9-w6` Follow-Up Option (Not In This Freeze)

Once `bench-i9-w6` reports physical i9 data on `swar_finder` (`52.18 Ir/B` vs `repaired_finder` `67.21 Ir/B`), swapping `swar_finder` into `pay_once_fresh` is a separate follow-up candidate requiring its own freeze and review. Do **not** double-count stored-block savings between `bench-i9-w6` and `pay_once_fresh`.
