# Wave 5 Bounded Closure Handoff (`HANDOFF.md`)

## Exact Verified SHAs

| Branch | SHA | Role |
|---|---|---|
| `research/w5-integration-candidate` (CP4, `REV_SHA`) | `cc8d264347bedfdbda8453a08cd823c16d9fecdf` | Closed safe-Rust candidate code (`0 unsafe`, `0` warnings, `0 m3a::gzip`) |
| `research/w5-adversarial-review` (`REVIEW_SHA`) | `9104fceae4ca4b6a89abc1483c50ba6c78941795` | Exact-head F1–F9 closure audit + compiled Lean 4.35.0-rc2 (`23/23` standard axioms) |
| `research/w5-independent-pricing` (`PRICING_SHA`) | `822fc91766e66408f4959dd5a6682fd225f07831` | W3 `13.11 GB/s` vs W5 `5.66 GB/s` i9-10900K reconciliation + unified model |
| `research/w5-integration-candidate` (CP3b baseline) | `96a08150cda708c32002a90ea0023eeb57172a30` | Pre-closure synthesis baseline |
| `research/w5-bench-data` | `e4875289d69f1dace3f9d8d820a028c2993c0756` | Corpus metadata |
| `research/w5-lowthread-comp` | `1d046b20c9268c5d99257cadf7d6f81fdd10c17d` | Peer 1 low-thread composition |
| `research/w5-highthread-comp` | `2f635393508fd44d7cfdbb72147711e3213bddf8` | Peer 2 high-thread composition |
| `research/w5-crosscutting-repairs` | `8e23c7c7458ad7835157212a9022a34611287677` | Peer 3 cross-cutting repairs |
| `research/w4-lowthread-handoff` | `e614b32f90aecf32a26f4a88488a9517c088a9a6` | Base Wave 4 handoff |

### Frozen / Untouched References
- `master` @ `7e092a6ea42377f0f127aa970f9f35c1b10dabfc`
- `bench-data` @ `9a76bfdeeed84de68fa05a8dd64de30a084acd74`
- `evidence` @ `66172b7e6474f88fcaad254f0eb663a89d81fdcb`
- `research/upigz-programme-synthesis` @ `5cd0cf1772a5794a69d43cb030642de354328683`
- `research/w3-integration-candidate` @ `ca4c8a7ccd3d912e8ec756021af84e4e25f09c7d`
- `research/w3-final-review` @ `03da85a659a4098e01dbe934f48e1be163428c4f`
- `research/i9-qualification-ready` @ `ce34024c93dd55e741837eebf7268f596785c3df`
- `research/i9-qualification-review` @ `ab5c701e1296ea447db6efc0212c2a7a3efa6791`
- `ready/bench-i9-race` @ `9b840c08de0b11a959e533c5fa09e1dfc7d12af2` (PR `#24` untouched)

## Surviving Routes & Rulings

- **`1T` (`stream` & `fresh`):** `w5_direct_1t` (**KEEP** — `-10.0%` to `-21.2% Ir/B` vs `w3_fast_bce_direct` in `stream`, `-6.3%` to `-15.1%` in `fresh`).
- **`2T` (`C >= 1 MiB`):** `w5_split_direct_2t` at `f* = 0.61` + `6A` (**KEEP** — active 2T & genuine `Barrier` ablation verified).
- **`t >= 3` `stream`:** `w5_highthread` (`M3a-lin R192K + L2 + 6A`, `DIRECT_C0 = false`, `cap = t + 2`) (**KEEP** — `-16.3%` to `-29.0% Ir/B` vs W3 `m3a_lin_composed`).
- **`t >= 3` `fresh`:** **Retains W3 `m3a_lin_composed`** (guarded by `repaired_gzip`) inside `decode_fresh_w5_candidate` per closure gate (`w5_highthread` kept as explicit ablation arm only).
- **STOPs preserved:** `L1`, `6B`, `6C`, `2-lit`, `5A/5C`, `5B` 2-step, `L983_FIX` / `UNCOND_DIST_REFILL`, `DIRECT_C0` (default off), `2T CRC-offload`, `w5_decoupled_spsc_2t` (opt-in only).

## Exact Reproduction Commands

```bash
# 1. Fetch & SHA-256 verify pinned corpora
python3 research/w5_candidate/scripts/w5_corpus.py fetch --out /tmp/w5-corpus

# 2. Release & debug tests + full verify (incl. W3 source.tar.gz / binary.tar.gz)
CARGO_TARGET_DIR=/tmp/w5-targets/candidate cargo test --manifest-path research/w5_candidate/Cargo.toml --release
CARGO_TARGET_DIR=/tmp/w5-targets/candidate cargo test --manifest-path research/w5_candidate/Cargo.toml --lib
/tmp/w5-targets/candidate/release/upigz_w5_candidate verify /tmp/w5-corpus 2000

# 3. Matched Cachegrind (--fair-sched=yes) + paired A/B + CLI RSS
UPIGZ_CORPORA=/tmp/w5-corpus CARGO_TARGET_DIR=/tmp/w5-targets/candidate \
  python3 research/w5_candidate/scripts/repro_w5_vs_w3.py

# 4. Lean 4.35.0-rc2 compilation & axiom audit (on research/w5-adversarial-review)
cd research/w5_review/lean && lake build Zip Upigz
```

## Next Action
Wait for frozen W3 PR `#24` bare-metal i9-10900K qualification to conclude. Then, if authorized, run the minimal `<= 30 min` screen described in [`W5-QUALIFICATION-SCREEN.md`](W5-QUALIFICATION-SCREEN.md) covering ONLY `1T direct`, `2T Split-Direct` (+ `Barrier`), and `4T/10T/20T stream` (NOT `fresh` HT).
