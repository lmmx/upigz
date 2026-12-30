# Registration: Physical i9 Qualification of upigz 0.1.2 Candidate (Direct Write Coalescing) vs Released 0.1.1

**30 December 2026 · Prospective adoption registration (RULES C1, C2, C5, C6; PERFORMANCE-POLICY.md §2).** One attempt, frozen before its data.

## 1. Question and Integration Decision

On the physical i9-10900K (`louis-3xs`), does the direct streaming write-coalescing candidate (`p2_coalesce_across_members_128k`, commit `c2f9e854e563eb9b79a3fbfaab200d9ccd05bcc9`) resolve the `0.1.1` single-worker sync-flush write amplification defect (cutting `sync-500k` 1T sink calls from `500,000` to `161` and speeding up both pipe and `/dev/null` streaming substantially) while keeping primary Wikidata (`wd-256`) regression-free across all contracts and thread counts (`1, 4, 10, 20`), keeping secondary Silesia (`1, 4, 10, 20`) and `sync-500k` `4T` within the standing 5% secondary bound, and keeping peak RSS within 10% everywhere?

- **VALID: PASS** — Candidate qualifies under `PERFORMANCE-POLICY.md` §2; proceed to `0.1.2` release preparation (`Cargo.toml`/`Cargo.lock` bump, `CHANGELOG.md`, `bench/releases/0.1.2.toml`) and hand off to the release coordinator for publication and release-history scaling benchmarks.
- **VALID: FAIL** — Candidate is not released as `0.1.2`; record the full receipt and failure disposition without relaxing any gate (RULES C2).
- **INVALID or REFUSED** — Decides nothing; preserve the receipt without reporting performance claims or releasing `0.1.2`.

*Scope note on `PERFORMANCE-POLICY.md` §2:* This candidate is a targeted defect fix for the single-worker streaming write amplification flagged in the `0.1.1` independent release review (`docs/journal/2026-12-30-v0.1.1-release.md`). Ordinary single-member `wd-256` has zero sync flushes (`2,047 -> 2,047` writes; deterministic Cachegrind `-0.12% Ir`, `+0.0008% DLm`), so `wd-256` and `silesia` serve as strict non-regression guards under §2 rules 2–4 while `sync-500k` directly tests the remediated workload. No regression or memory bound is relaxed.

## 2. Fixed Inputs, Arms, and Build Symmetry

- **Baseline (`base` = exact released `upigz 0.1.1`):** Downloaded from `https://static.crates.io/crates/upigz/upigz-0.1.1.crate`, verified against SHA-256 `256af49a760d13f043687f5def58e4c95e8f41234a2faf5c35f75fea385d3d9e` and `.cargo_vcs_info.json` commit `365763eb7b484ab7239fb00c65b6e6e394928451`.
- **Candidate (`cand` = reviewed `p2_128k` commit `c2f9e854e563eb9b79a3fbfaab200d9ccd05bcc9`):** Exported cleanly via `git archive` outside the repository tree, with `src` (`a3da15389e3e740d55dfa013bc7b61f97b122f81`), `Cargo.toml` (`feb82e9c0d9115869685dbef1048f1abfc7fc3f9`), and `Cargo.lock` (`9002c1117d3820a41e51cfdcf04cf518ae05601b`) verified against `bench/qual_0_1_2/pin.json`.
- **A/A control (`dup`):** Identical `base` binary at `t = 10` for `wd-256`/`silesia` and `t = 1` for `sync-500k`, separately positioned in every round's SHA-256 order.
- **Identical build flags:** Both `base` and `cand` are compiled outside the repository tree with `rustc 1.99.1`, `RUSTFLAGS="-C target-cpu=x86-64-v3"`, `--release --locked`, fat LTO, `codegen-units=1`, linking the same `#![forbid(unsafe_code)]` API driver (`bench/qual_0_1_2/driver.rs`). A standalone C launcher (`bench/qual_0_1_2/launch.c`, `posix_spawn` + `wait4`, plus an in-process 64 KiB OS pipe drainer for `@pipe`) records wall time, CPU time, child `ru_maxrss`, and exact drained byte counts without inheriting Python's RSS floor or spawning `/bin/cat`.
- **Machine and environment:** Physical `louis-3xs`, Intel Core i9-10900K (1 socket, 10 cores, 20 logical CPUs `0..19`, non-virtual, no CPU quota), running alone under the workstation lock, child environment restricted to `LC_ALL=C PATH=/usr/bin:/bin`, default system allocator, automatic chunking.

### Corpora

All three corpora are verified by compressed byte length and SHA-256 before and after timing (refusal on any mismatch; no silent substitution):

| Corpus | Policy class | Compressed bytes | Compressed SHA-256 | Decoded bytes | Decoded SHA-256 |
|---|---|---:|---|---:|---|
| `wd-256` | primary | 40,095,641 | `630328ac20fc17662911ea662e00a8ac94abddcdd7b1daf26dd37af2b8d6fd13` | 268,385,295 | `5de4eebf486518c14592d6b3df4f289b26840e8b9fc2fbbc3d9e792b9efea868` |
| `silesia` | secondary | 68,238,516 | `61007abb11b2634791524523d2214c0702e0c03201534ba508ad249d12fcc4a5` | 211,957,760 | `0b5ec70c8048321525f820bc1d76429840bd22ee2c7a116175253a0fec2c724d` |
| `sync-500k` | targeted | 8,000,052 | `ce27e0adacad2e2970ba4932b3b9eeccb8b3fb046feb76b774ac772584c11904` | 21,000,000 | `37a8fefc6e14c48b89bfb08a128d2902252b07050f423f2e49d0744af6ff64d0` |

`sync-500k` is generated deterministically by pure-Python `bench/qual_0_1_2/gen_sync_500k.py` (500,000 × 42 B lines, RFC 1951 fixed-Huffman blocks with LZ77 back-references crossing every `Z_SYNC_FLUSH` empty stored block `00 00 ff ff`), with zero dependence on the host's `libz` version.

## 3. Contracts and Worker Counts (Causal Relevance)

Four user contracts are measured separately and never mixed (CRC-32 and ISIZE verification always enabled):

1. **`stream` (bounded streaming API to `/dev/null`):** `Decoder::decode_to(&input, &mut stdout)` to `/dev/null`, timing only the decode call.
2. **`fresh` (fresh whole-output API):** `Decoder::decode(&input)` returning `Vec<u8>` (`wd-256` and `silesia`), guarding against unintended codegen/layout impact on untouched `decode_direct_vec` and `stream.rs`.
3. **`cli` (CLI end-to-end to `/dev/null`):** `upigz -p T FILE` to `/dev/null` (`wd-256` and `silesia`).
4. **`pipe` (CLI end-to-end into a real 64 KiB OS pipe):** `upigz -p T sync-500k.gz` into `launch`'s `@pipe` 64 KiB drainer (`sync-500k`), directly measuring syscall + kernel pipe backpressure/wakeup cost.

Worker counts:
- `wd-256` and `silesia`: **`1, 4, 10, 20`** (`1` executes the modified `decode_direct_to` in `stream`/`cli` and untouched `decode_direct_vec` in `fresh`; `4, 10, 20` guard the untouched parallel pipeline and `SMALL_CHUNKS_FROM = 10` boundary).
- `sync-500k`: **`1, 4`** (`1` directly executes the coalesced path; `4` guards parallel non-regression on sync-flushed streams).

## 4. Exactness, Schedule, and Statistical Controls

- **Exactness gate before warmup:** All 56 `(file, contract, arm, threads)` cells decode to a temporary file and must exit 0 with exact `decoded_bytes` and `decoded_sha256`; all 4 `sync-500k:pipe` cells additionally pass a full `@pipe` drain check (`pipe_bytes == 21,000,000`); and `sync-500k:stream:1t` verifies exact `CountingSink` callback counts (`base == 500,000`, `cand == 161`).
- **Schedule:** Eight consecutive `(file, contract)` steps. Each step runs round 0 (unscored warmup) followed by mirrored pairs (forward SHA-256 order, then exact reverse order):
  - `wd-256` / `silesia` `stream`: **48 mirrored pairs**, batch 4 (`12` batch means);
  - `wd-256` / `silesia` `fresh`: **24 mirrored pairs**, batch 2 (`12` batch means);
  - `wd-256` / `silesia` `cli`: **32 mirrored pairs**, batch 2 (`16` batch means);
  - `sync-500k` `stream`: **24 mirrored pairs**, batch 2 (`12` batch means);
  - `sync-500k` `pipe`: **16 mirrored pairs**, batch 2 (`8` batch means).
- **Intervals:** Same-round ratios `cand_ns / base_ns` (`< 1.0` faster, `> 1.0` slower), natural logs averaged per mirrored pair, conservative two-sided 95% Student-t CI using `max(pair_hw, batch_hw)`.
- **Validity gate:** Machine identity, `ready/bench-i9-qual-0-1-2` tag at exact `HEAD` (no `hold/`), clean tree, `sha256sum -c bench/i9-qual-0.1.2.frozen`, candidate source pin, all 56 exactness checks + write-count check, per-sample thermal/throttle/governor/quota checks (`temp < 90 °C`, zero new throttles), exact `pipe_bytes` on every timed pipe run, and all 8 A/A intervals wholly inside `[0.95, 1.05]`.

## 5. Pre-Registered Acceptance Gates (`PERFORMANCE-POLICY.md` §2)

All four gates must pass on a `VALID` attempt for `VALID: PASS`:

1. **`sync_1t_gain`:** On `sync-500k` at `t = 1`, `pipe` is at least `2.0x` faster beyond noise (`ratio_hi < 0.50`), `stream` is at least 25% faster beyond noise (`ratio_hi < 0.80`), and `decode_to` callback count drops from `500,000` (`base`) to `<= 200` (`cand`, expected `161`).
2. **`primary_no_loss`:** On primary `wd-256`, across all 12 `(contract, threads)` cells (`stream`/`fresh`/`cli` × `1/4/10/20`), no cell is slower beyond noise (`ratio_lo <= 1.0`) and no point estimate exceeds `1.03`.
3. **`secondary_bounded`:** Across all 12 `silesia` cells (`stream`/`fresh`/`cli` × `1/4/10/20`) and both `sync-500k` `4T` cells (`stream`/`pipe`), no point estimate exceeds `1.05`.
4. **`memory_bound`:** Across all 28 `(file, contract, threads)` cells, `rss_ratio <= 1.10`.

## 6. Cost and Queue Coordination (§4a)

- **Estimated workstation time:** ~17–21 minutes total (~1.5 min build + 56 exactness checks; ~9.5 min `wd-256` + `silesia` matching `qual_0_1_1`'s measured 9m 42s; ~6–9 min `sync-500k` `stream` + `pipe`), comfortably below both the 30-minute §4a threshold and the 35-minute hard timeout (`timeout 2100`).
- **Why cheaper evidence is insufficient:** VM measurements run on 4 virtual AVX-512 CPUs with host scheduling jitter (failing A/A and unable to measure 10T/20T i9 SMT behavior or real native i9 pipe/kernel latency).
- **Queue order:** Enters `bench/workstation-queue.txt` behind existing entries (`bench-i9-race`, `bench-i9-compete-0-1-0`, `bench-i9-release-0-1-1-v2`). Leaves all existing frozen manifests (`bench/i9-compete-0.1.0.frozen`, `bench/i9-qual-0.1.1.frozen`, `bench/i9-release-0.1.1-v2.frozen`) byte-for-byte untouched.
- **Untimed dry run:** `just bench-i9-qual-0-1-2 1`.
