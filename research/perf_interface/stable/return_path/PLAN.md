# First tour after a handoff · disjoint mechanism challenge

CP62 failed its gates. Its large single-ticket discrepancy motivates a
**new** test. No #39 or CP62 number is used as a parameter. Nothing
here replaces or rescores a failed case. The structural hypothesis is
that the first traversal on a newly awakened worker differs from
immediate subsequent traversals. A warm standalone chain could
approximate only the latter. The experiment distinguishes queue size
from the number of distinct private cycles competing on each lane.

## Intervention

One binary derived by four checked substitutions in CP62 mix.c. In
single mode, worker i traverses its own verified read-only cycle.
In lane mode, worker i uses the cycle of worker i modulo lane count.
Build, touch, verify and retain **all** cycles identically in both
modes. The mutex and initial all-waiting predicate precede any sharing.
Select the owner ID before entering the queue, dereferencing its chain
only after work is issued. No cross-lane sharing. Same unicast arbitration, same issue rate policy,
same pointer loop, no added timing inside workers. This changes which
lines and permutations are reused after a handoff. It does not prove
a particular cache, replacement rule or hardware event.

Use the analysis VM with 1, 4, 8 and 20 workers, pinned round robin
to min(workers, 4) lanes, issuer sharing lane zero. Use both policies
at 8 and 20. At 1 and 4 they coincide, so keep just single. 160 warm
and 800 measured tickets per child with 6,144 dependent multiplies,
then 0, 1 or **5** full 2,048-line tours per ticket. Chain seeds 6601
at 0 and 1, 6602 at 5. Include a separate one-lane 128 KiB verified
THP walk at 2²³ steps, seed 6603. The 5-tour group and its cycle
are reserved for the transfer equation. No screening inputs recur.
Independent A and B processes throughout, plus O on the walk. Record
the per-worker claim vector, actual returns, completed lookups,
products, affinity and backing checks. Adjacent arm groups in 12
seed-6604 shuffled orders followed by their reversals. 39 children
per block, 936 total. Expected 1–3 minutes on this VM plus lock
wait. Each child has a 20 s bound.

## Locked test

Apply the same CP62 work and sample checks, no major faults, both
elapsed clocks, positive CPU and usage, 22/24 accounting, 1 µs floor,
15% MAD, 20% half gaps, [0.85,1.15] observer and A/A median ratios,
≤8.5% median absolute A/A error and 15% p90 warning. Check O loop
and thread CPU coverage in [0.85,1.5]. Any failure or throttle
withholds a clean verdict. No exclusions, reweighting or retry.
Output diagnostic ratios only. No price sheet, decoder or fitting.

On plain A only, let Tj be the whole service for j tours and C the
standalone walk. Let D = (800 × 2048 / 2²³) C. Test these identities
on elapsed and CPU separately. No free parameters.

* Warm-only predicts T5 = T0 + 5D.
* First-tour-aware predicts T5 = T1 + 4D. T1 measures the same
  handoff and first traversal together. No subtraction of a purported
  lock, wakeup or cold-miss cost.
* For 8 and 20 workers compare median within-block single / lane at all three workloads.
  Expect both first-tour ratios above one and both zero-tour ratios
  within [0.85,1.15] on elapsed if private-cycle reuse matters.

Report signed relative residuals using cell medians and the third,
median and tenth of 12 mirrored-pair means of block residuals. Compare
the two absolute central errors across all six cases. Require a clean
panel, strictly lower median absolute elapsed discrepancy for the
first-tour rule, <15% median, and improvement on both 8- and 20-worker
private elapsed cases to support transfer within this design. Keep the
locality test distinct. A better equation under noisy measurement is
a lead, never clearance.
