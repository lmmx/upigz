# Issuer placement matters in the VM

CP69 was interrupted after writing metadata and before a single
complete child record. It remains incomplete at `b3436ef`. The
[new factorial design](PLACEMENT.md) at `0568651` changed the
workload and seed and added the issuer placement comparison.
All 192 processes and 3,456 timed windows completed in 273.45 s
of child intervals. No VM quota increments occurred. Run
`python3 -I rotate.py check` here to reproduce the [review](placement/review.json).

**Keep rotation experimental.** The 20-worker signal failed checks
in every configuration. Broadcast passed all four configurations.
The columns below refer to sums of six windows per arm except
for the final column, which also counts window-position and
enclosing interval failures. A/A figures are absolute B/A deviations
from one. O reads elapsed every 200 tickets.

|Policy|Issuer|Order|Wall A/A median %|Wall p90 %|CPU A/A median %|Wall O/A|CPU O/A|Failed checks|
|---|---|---|---:|---:|---:|---:|---:|---:|
|Signal|Shared|Grouped|7.79|23.69|2.28|0.953|0.991|6|
|Signal|Shared|Rotated|4.90|15.69|3.79|1.013|1.003|9|
|Signal|Dedicated|Grouped|5.78|24.50|5.36|0.979|1.020|25|
|Signal|Dedicated|Rotated|11.71|19.55|5.33|0.976|1.001|26|
|Broadcast|Shared|Grouped|3.99|10.92|2.56|0.991|0.995|0|
|Broadcast|Shared|Rotated|2.25|4.77|0.95|1.007|0.999|0|
|Broadcast|Dedicated|Grouped|3.66|9.16|2.49|1.004|1.000|0|
|Broadcast|Dedicated|Rotated|2.45|5.93|2.78|0.989|0.998|0|

Moving the issuer from worker lane zero to VM CPU 4 increased
plain signal wall. Dedicated / shared was **1.352** grouped
[1.164, 1.473] and **1.218** rotated [1.111, 1.441]. Brackets are
the third and tenth mirrored-pair means. Broadcast was 0.951
[0.911, 0.998] and 0.970 [0.930, 1.030]. Only signal met the
predeclared consistency criterion. This compares two queue
environments on the VM. It cannot identify a per-wake price,
explain an individual #39 delay or forecast a physical placement.

All six failures on grouped shared signal came from individual
window positions even though the sum was quieter. On dedicated
signal, rotating worsened aggregate A/A wall error by 5.92
percentage points. Both findings preclude a general remedy based
on interleaving. Across the eight cases the median enclosing
process / (issuer plus worker lifetime readings) was 1.00004–1.00027.
The smallest individual process residual was +1,232 ns. The worker
clocks were read after all timed windows, before exit. These totals
cannot establish worker accounting inside any particular window.
No calibration or paired service output was released.
