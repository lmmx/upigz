# CP70 · issuer interference and observer order

The [CP69 plan](PLAN.md) at 74d770b was interrupted by the session
reset during startup. Its [manifest](vm/manifest.json) and empty
raw file survive. That study is incomplete. No restart. Use a new
factorial experiment and new inputs to test an additional explanation
of the CP62 precision problem. Does moving the issuer off the worker
lanes change the signal/broadcast spread or precision? Keep estimates
for each placement, even if only one is stable.

Use the same pool design and **all** measurement, coverage, precision
and stability conditions in PLAN.md including position-level vetoes.
Use 16,384 multiplies, seed 7001, 800 warm jobs, 18 windows of 1,200
jobs, same tickets and exact worker/claim checks. Keep the 20 workers
pinned round robin on CPUs 0–3. Share CPU 0 with the issuer or put
only the issuer on CPU 4. The CPU limit is 4 per period either way.
Use elapsed capacity of four or five distinct lanes, respectively, at
most two misses, and refuse recommendation on any quota throttle.
No other benchmark runs concurrently. The new design requires all
five VM CPUs. Never use a hardware launcher.

Cross both placements with grouped/rotated order for signal and
broadcast. Seeded random order over all eight cells per block and
reverse both child and within-child orders in each mirror. 24
blocks × 8 = 192 processes. Retain all 3,456 windows, all enclosing
and lifetime records. Budget 4–8 minutes, 20 s per child, additional
lock wait. No repeated child or selection using a partial result.

Assess rotating minus grouped median absolute B/A wall discrepancy
in each placement and policy. Report an order improvement only if all
four changes are negative. Compare dedicated versus shared issuer
using within-block arm-A sum ratios by policy and order. Report a
consistent placement effect for a policy only if the third through
tenth of twelve mirrored-pair ratio means exclude one in the same
direction for both orders. These are descriptive spreads. Never
recommend rotation unless all four rotated configurations pass,
both placements and policies improve and there is no throttle.
No estimates of decoder service or prices.
