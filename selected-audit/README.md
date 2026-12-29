# Reproduce the frozen audit

Start with [REVIEW.md](REVIEW.md) and [TABLES.md](TABLES.md). This directory contains the independent scripts, frozen configuration, source comparison, logs, checksums and complete results. The raw records are read from the pinned evidence commit named in [frozen.json](frozen.json). It is a separate evidence branch. No checkout of that branch is required if its objects are present. The frozen price script uses the Python standard library and read-only local Git commands. No project scorer or analysis module is imported. The original audit ran with Python 3.12.14.

For a full replay, run these commands in this directory with the local Git objects and retained inputs and build directories present at the paths in the configuration. Use Bash so a failed command in a pipeline is visible. The two comparisons print nothing on equality.

```bash
set -euo pipefail
sha256sum -c SHA256SUMS
python3 -I post_audit.py --self-test
python3 -I post_audit.py frozen.json | cmp recomputed.json -
python3 -I tables.py | cmp TABLES.md -
```

If the workspace moved, use a copy of the configuration with the four path fields pointed at the same assets. For a Git-only price recomputation omit the three optional paths corpus, extra_inputs and buildroot from that copy. The compressed_checked and executables_checked fields will reflect the missing local checks. Compare the rounds object separately in that case. The pinned commits, sample designs and archived manifests stay fixed. [AUDIT.md](AUDIT.md) describes the independent math and checks.

[identity.log](identity.log) records the selected source, the initially inspected decoder-only diff, and the synthetic test. The empty audit.log and tables.log are successful stderr captures. [verify.log](verify.log) records the repeat checks. In a supplemental report step the initial whole-commit assertion allowed just the Rust test fixture and detected an additional documentation append. The first version is retained as tables.initial.py.txt with tables.initial.log from reproducing that failure. The comparison was paused and reported. [tables.py](tables.py) now requires the precise ten-line append and the precise test fixture edit in [source.diff](source.diff), with no other changes. The independent post_audit.py and frozen price inputs stayed unchanged.
