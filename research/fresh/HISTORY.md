# Counter-free API guard plan

Decision made on the 16-pair qualification-driver test and unchanged. No
advancement if another harness gives a stronger point estimate. The four-pair
breadth check was fixed as a diagnostic. Do not select any repeats based on its
ratios. Verify the published call timer itself and check code-layout sensitivity
of the one-worker and streaming peak results. This is important because the
qualification driver reads process CPU and faults between starting the wall
timer and entering decode, and its extra code also changes placement.

Use **bench/scaling/driver.rs unchanged** on both original and hint-only
libraries already measured, with the exact release rustc flags in D and the
same additional branch alignment in J. CLI uses the same executables as before.
Check exact bytes first on both binaries. Take 16 mirrored pairs per cell with
seed 908. Include 1, 16 and 20 in both API modes, both corpora and layouts.
Include the 1-worker CLI guard across corpora and layouts in this schedule.
Do not call the process CPU the API CPU. No counter-free through-drop API timer
is present. No additional tuning, significance test for adoption or new
workstation request. Retain any new regressions as concerns even on unchanged
source. This run cannot prove equivalence or overturn the primary miss.
