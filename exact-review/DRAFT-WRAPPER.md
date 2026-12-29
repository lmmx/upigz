# Independent static review of the held fresh wrapper

**29 December 2026. Revise before final review.** I inspected the isolated draft and the original runner, scorer, build and bundle code. I ran no builds, decoders, timing jobs or tests. This review assumes a tracked pin with status `held`. It gives no release authority.

## Preserved

The plan differs from the previous fresh draft only in the question and registration path. It keeps exactly the 12 original same-chunk fresh panels, 83 batches, 72 preflights, 498 discarded warm calls and 11,952 measured calls. `m3a.judge_all` retains all 48 A/A intervals, both metrics, the load checks, INVALID precedence, and the original 1.03 and 1.05 rules. `receipt.py` now rejects the seven synthetic errors I identified in the inherited replay path by inspection. Both entry points check held status before a full attempt. The physical marker is created exclusively before the first batch. It protects that checkout only. The owner must still enforce one attempt across machines or checkouts.

## Priority corrections

1. **Bind the recorded regime.** `qualification.py:160–194,232–247` writes `machine.json` then ignores it at replay. `files()` hashes whatever files exist. A missing initial machine record or console log can therefore pass if omitted before sealing. Require both, record the actual affinity and match the initial host, kernel, architecture, CPUs and regime to batch records. Match the i9 model and online CPUs to the captured machine description. Check physical affinity **after** the runner selects CPUs. Reject missing or contradictory records. Keep dry portability.
2. **Verify flags exactly.** `qualification.py:114–135` accepts `-C codegen-units=16` as one unit and never checks for a later conflicting option. Parse the actual Cargo rustc command tokens, including both forms of `-C`. Require the exact effective settings on the child and both decoder crates, including the two library `linker-plugin-lto` flags and the child's fat LTO. Tie the compiler used by Cargo to the recorded Rust 1.99.1 compiler. Preserve the two-layout disassembly and batch hash checks.
3. **Close the time and exit boundary.** `i9-m3a-fresh.just:17–34` keeps a written outcome even on late timeout or pipe failure. Record the outer attempt status after the pipeline exits and require zero before accepting a physical VALID report. Preserve INVALID and interrupted artifacts. The initial identity check also runs outside timeout. Bound it or perform it inside the same monitored command. The score deadline check precedes report writes. Define the endpoint, include preparation and recording, and keep post-stop failure archiving separate.
4. **Reconcile waits with work.** `receipt.py:181–185` only checks that waits fit inside total effort. They must fit **in addition to** successful quiet checks, prespins and timed child walls. The fixture admits an impossible 900-second wait if the completion line is adjusted. Its 83 batches have about 199 seconds of slack after minimum work. Require `sum(effort) >= waited + sum(minimum work)` with a small rounding tolerance. Its epoch timestamps also span 2,050 seconds in a 1,992-second batch window. Prefer a monotonic batch-end offset or otherwise check duration consistency with tolerances and make the fixture realistic.

## Focused validation

Existing synthetic checks cover many invalid grids, metric precedence, a D-only loss, release-only loss and exact bounds. They stop at the in-memory scorer. Add focused fixtures for held refusal before setup, foreign or dry identity, stale pin, compiler flag conflict, missing initial logs, mismatched affinity, impossible cumulative waits, late nonzero exit and replay after resealing a changed receipt. A dry score must always carry its dry identity even if its internal illustrative verdict says PASS. Keep the dry archive tied to its actual head. An exact SHA review must inspect the selected decoder, registration, pin, dry receipt and replay independently.

## Files read

| File | SHA-256 |
|---|---|
| qualification.py | dca335bd47e02d96e21a37a2ea36e64384851a11514d3a881baa7eb2c2e7cd8b |
| receipt.py | 187256ba7c2cd72633c0f888427ee76e30f3a69349d95fc980a05e5b89103f59 |
| test_receipt.py | e6525179f69786a46f55e8c89382b902780a7587f31262b082845878c93d33d6 |
| plan.json | 24a045b8fa617ed29214e54e62b193480bc19348dc56a5799e8e3f8216a3cf92 |
| i9-m3a-fresh.just | 531bf381d80b8a0406914fe07c5a7cc3f9f6d1c5520d1f20fecc5fb68024084c |
