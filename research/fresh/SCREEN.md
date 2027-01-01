# Calls and comparison order

On cfeb1d2 first run 8 mirrored triples of base, hint, share, wd-256 fresh at
4/10/16/20 in D and J (seed 904). Pick between mechanisms using wall, CPU,
and maximum call at the 20-worker target across both layouts. Compare maximum
against original too, without treating a small sample maximum as a tail estimate.
Use separate confirmation, 16 mirrored triples including duplicate at 16 and 20,
and check both corpora, both layouts, three contracts, 1/2/4/6/8/10/12/16/20.
Independent breadth screen of four mirrored pairs per cell, diagnostic only.
Do not claim equivalence from wide intervals. Investigate promotion and fallback
behavior, extreme observations and any material guard concerns. Keep initial data.

The launcher is bench/qual_0_1_4_v2/launch.c, with its sibling process metrics
driver (also used for 0.1.5 qualification). Each timed sample has its own process
and prior untimed full cmp for that cell and binary. API wall covers decode,
including input validation and allocation, through return. Output drop is separately
observed immediately after reading CPU, faults and length. Scratch teardown follows
the RSS reading. CLI wall covers the process. End-to-end downloads, input preparation,
checking and subprocess startup are not charged to the API. Stream and CLI timed stdout
goes to /dev/null. No trimming. Ratios above one mean longer duration. One observation
is the geometric mean of an arm and its mirror divided by the analogous base.
Student intervals on log observations, pointwise, descriptive only.
