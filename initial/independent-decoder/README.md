# Independent decoder checks

Run from this directory, with the checkout at /workspace/upigz and the pinned Rust/Cargo tools available. Compiler dependencies must already be cached. An isolated git archive of the two crates, pinned toolchain and Cargo flags is created beneath the review directory. No production or working-tree source is written.

```
taskset -c 4 python3 -I prep.py COMMIT > tested.path
taskset -c 4 python3 -I cases.py "$(cat tested.path)" --wide
taskset -c 4 python3 -I cases.py "$(cat tested.path)" --wide --denied --seed 113
```

The Python controller acts as an independent oracle by decoding every member via zlib in gzip mode. It requires EOF and full input consumption, validates concatenations and supplies exact expected bytes to the Rust helper. Every decode checks output or rejection and consistency across thread counts, including zero and serial where relevant. The missing-padding control must be refused separately even when the logical gzip is valid. The helper's thread probe must succeed normally and fail in the denied child, which uses its own RLIMIT_NPROC=0. All timings from these tests are immaterial.

The first release check at fb898e1 used the v1 controller with seed 111 normally (v1-initial.py) and 113 with denied worker creation (v1-reviewed.py). A mutation seed input in the normal run was raw payload rather than a valid compressed file. Both are checked against zlib. The denied and current controllers use the intended tiny member sequence. Each made 783 calls, 453 exact successes and 330 expected rejections. See initial.log and denied.log. The current controller adds 109 calls in continuation.py, which were separately checked on fb898e1 with --wide --extra-only (ext.log). The separate cases include 20+ consecutive false starts with authentic dynamic headers and masked errors, real damage after forged ends, history preservation across resumed decoding, many empty chunks and finite-horizon multi-stretch chains. The optional --slot-limit flag on prep.py is for simulating deterministic partial worker creation on known versions, using a clearly marked copy rather than the requested tree. Use --denied for the true zero-worker fallback on the original source.
