# Additional same-work precision screen

The [initial study](DESIGN.md) found 31.59% p90 absolute A/A wall error
on steady shared signalling despite passing the median gates. Test
whether a longer uninterrupted observation helps. Include a fresh
6,400-ticket reference and two longer windows, 12,800 and 25,600.
Keep work per ticket (4,096 multiplies), 20 workers, 800 warm tickets,
same shared queue, affinity and clocks. All are VM development data.

Use three fresh processes for each length per block. A and B are
identical. O adds one issuer wall reading every 200 tickets. Use seed
580522, 12 permutations of nine cells and their reversals. Keep
all rows and record block changes in cgroup throttle count. Apply
all per-observation and 24-block checks as in the initial design.
Mark a length ineligible if any arm or either observed ratio fails.
Among eligible lengths prefer smallest worst p90 of absolute A/A
ratio error across both clocks, ties to shorter. Report tails
and paired observer effects throughout. Also report the largest
gap divided by mean interval in O, a descriptive measure of
non-uniform service. Never subtract that gap.

This follow-up concerns shared signals only. Comparing broadcast
to signal needs the same window on both arms. Longer changes the
duty cycle and total service, so any moved comparison still needs
new validation. Budget 65–110 s plus VM lock wait.
