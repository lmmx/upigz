# Reproducing the independent held review

Read [REVIEW.md](REVIEW.md) first. These are offline verification commands. They do not invoke a decoder or compile code. Use a clean code checkout at `2e34f3b698b51b689b2b57a8cd5640e6f633b26a` with the reviewed commits already present in its local Git object store. This includes the local record branch at `1dd0a125639c184459ca615798906c190205ffcb`. Use the original verified #34 archive directory containing its two build logs and the separate reviewed local dry tarball. No other campaign receipts are read.

From the code checkout, define `REVIEW` as this folder, `OLD` as that #34 directory, and `ARCHIVE` as the local dry tarball. I used Python 3.12.14, SciPy 1.17.0, GNU binutils and CPU 4. The scorer uses objdump on the built files. It never runs them. Use the referenced archives and scripts only from their verified sources.

```sh
export GIT_OPTIONAL_LOCKS=0 OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=1 MKL_NUM_THREADS=1
DIGEST=cd16dba50bdf4a103f0267f3df36bd55d984ca715ac099e5d27afdda3edb9914
python3 -IB "$REVIEW/source.py" "$OLD"
python3 -IB "$REVIEW/dry.py" "$ARCHIVE" "$DIGEST"
python3 -IB "$REVIEW/fixtures.py" "$ARCHIVE" "$DIGEST" "$OLD"
python3 -IB "$REVIEW/selection.py"
```

The corresponding log files record the outputs. Test durations vary. The source, archive and local comparison calculations use independently implemented checks. The fixtures script intentionally invokes the committed scorer and synthetic suites to exercise those implementations. Mutated dry files live only in disposable temporary directories. The earlier draft findings and the preliminary model sensitivity record are provided for context. No statistical thresholds were changed.
