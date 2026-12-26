# Wave 5 Independent Price Model — CP1 Frozen Calibration Design

**Candidate:** `upigz_w5_candidate` (`d663ffbc0752a5bd0ddba37898b628707b6fa091`)  
**W3 Reference:** `upigz_integration_candidate` (`ca4c8a7ccd3d912e8ec756021af84e4e25f09c7d`)  
**Status:** `heldout_touched: false` — frozen BEFORE running any held-out corpus or `cg_heldout-*` slice.

## 1. Strict Calibration Protocol & Cachegrind Geometry

- **Calibration slices ONLY:** `cg_wd-16` (`16.71 MB`, ratio `6.96`), `cg_source-8` (`8.39 MB`, ratio `6.29`), `cg_binary-8` (`8.39 MB`, ratio `2.40`), all pinned at `chunk_bytes = 1 MiB`.
- **Isolated deterministic micro-probes:** constructors (`CandidatePools::default()`, `Lut16Nibble::new()`, `SplitStreamScratch::new()`, `W5StreamScratch::default()`, `DecoupledScratch::with_slab_size(CMDS_16K, LITS_16K)`, `DirectDecoder::new()`), `build_opt_inline` vs `ht::build_opt`, `PAD_LITS` fix vs scalar cliff, synthetic `1 MiB` incompressible/stored finder scans, `crc_1m`, `bounds_check_hdr`.
- **Comet Lake i9-10900K Cachegrind geometry:**  
  `valgrind --tool=cachegrind --cache-sim=yes --I1=32768,8,64 --D1=32768,8,64 --LL=20971520,20,64 --branch-sim=yes`  
  *(Note: Valgrind requires power-of-two cache set counts; `20971520 / (20 * 64) = 16384 = 2^14` matches exact 20 MiB Comet Lake L3 capacity vs physical 16-way / 20,480 sets.)*

## 2. Frozen First-Principles Model (`data/cp1_frozen_params.json`)

Probe-anchored dynamic-block header costs eliminate 3×3 collinearity:
- `hdr_dyn_direct = 17,862.3 Ir/blk` (`1.45×` measured `build_opt_inline_nooverflow` `12,318.8 Ir/call`)
- `hdr_dyn_ht = 26,922.5 Ir/blk` (`2.05×` measured `ht_build_opt_nooverflow` `13,132.9 Ir/call`)
- `crc_ir_per_byte = 0.4298 Ir/B` (`crc_1m_10`)
- `stored_direct_copy_ir_per_byte = 0.65 Ir/B` (fixes W4's CRC+slide probe double-count)

Two-parameter OLS over `[lit_syms, match_syms]` on strictly calibration slices:
- `w5_direct_1t` (`stream`): `lit = 19.43 Ir/sym`, `match = 89.62 Ir/sym`, `fresh - stream = +0.7781 Ir/B` (`ISIZE` prealloc zeroing vs L4 192K ring)
- `ht_base_m3a_stream`: `lit = 33.83 Ir/sym`, `match = 208.77 Ir/sym`
- `ht_w5_full_fresh` (`L2` + `PAD_LITS`, `6A` OFF): `lit = 36.15 Ir/sym`, `match = 187.59 Ir/sym`
- `w5_decoupled_spsc_2t` (`16k` slabs): `lit = 15.73 Ir/sym`, `match = 185.19 Ir/sym`, `ctor = 677,736 Ir`
- **Compositional convex-mix equations (zero magic parameters):**
  - `ht_w5_full_stream`: `finder + (1 - f_tail) * ht_full_fresh_nofinder + f_tail * direct_stream + 3.4484 * tail_bytes`
  - `w5_split_direct_2t`: `fixed_ctor (4,528,100 Ir incl. duplicate shared_lut) + f_pref * direct_stream + (1 - f_pref) * ht_full_fresh_nofinder + 0.6792 * raw_bytes`

All 21 calibration checks (`3 slices × 7 arms`) sit within **`-2.45%` to `+3.18%`** before touching any held-out slice.

## 3. Stream-Agnostic Dispatch Rule (Zero Corpus Sniffing)

1. `t == 1` → `w5_direct_1t` (`stream`: `L2 + L4 192K` ring; `fresh`: `L2 + ISIZE` prealloc)
2. `t == 2` and `C < 1 MiB` → `w5_direct_1t`
3. `t == 2` and `C >= 1 MiB` → `w5_split_direct_2t` (`f* = 0.61`, `6A` suffix, reusable slots)
4. `t >= 3` and `C < 2 * chunk_bytes` → `w5_direct_1t`
5. `t >= 3` and `C >= 2 * chunk_bytes` → `w5_highthread` (`stream`: `M3a+L2+PAD+6A+direct_c0`, `cap = t + 2`; `fresh`: `M3a+L2+PAD`, `6A` OFF)
