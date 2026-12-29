# VM signalling study plan

This screens mechanisms and diagnoses variance. No arm supplies a price.
Use 12 seeded random orders and their mirrors, with a new process per
observation, or per component in reset. Log every reading, in order.
Use the first four of this VM's five lanes (quota four), always 20 workers,
issuer on lane zero. Each ticket performs 4,096 dependent multiplies.
The gate is the same on both A/A copies, all observer arms, all reset
component positions and their totals. Keep #39's per-row arithmetic,
raw/monotonic, fault and CPU checks, 24-observation 1 µs, 15% MAD and
20% split thresholds. Count distinct allowed lanes in the CPU upper bound.
Require a median paired ratio in 0.85–1.15 for both clocks on A/A and
observer comparisons with the plain A. Record the per-block absolute
ratio errors and the 12 paired geometric means, including their tails.
Report observer effects separately. No rescaling, trimming or reruns.

Compare these blocking mechanisms and observation boundaries.

* Shared condition variable. One ticket at a time. Short (800 after
  200 warm), cold (6,400 unprimed), reset (four independent pools, each
  1,600 after 200) and steady (6,400 after 800). Reset sums the four
  same-work components without changing their individual acceptance
  checks. A reset changes the lifetime and initial condition of the pool.
* Compare private targeted signals and shared broadcasts to steady.
  Both are controls. Private queues change the arbitration policy and
  cannot replace shared signalling. Broadcast wait returns can lag the
  issuer. Do not assume one return from each worker on each ticket.
* Compare sparse (every 200 tickets) and dense (every ticket) elapsed
  readings with the plain steady and broadcast arms. Always collect the
  outer clocks and work witnesses. A/B observer noise needs an A/A floor.

Prefer the simple shared steady sample if stable, compare A/A precision
against reset at equal measured and warm work. Keep failed combinations
visible. Physical conditions, 20 distinct lanes, sibling placement and
transfer to a decoder remain outside this experiment. A separate
validation must use new cases.
