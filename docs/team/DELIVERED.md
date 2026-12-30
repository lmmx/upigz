# Delivered

What the team has shipped. One line per merged change that alters performance or behaviour users see, newest first.

Each line gives the measured effect on the primary workloads (PERFORMANCE-POLICY.md §2), any documented secondary regression, the release that carries it, and roughly how much engineering it took.

| date | change | effect (CI paired bench, wall) | regressions accepted | release | effort |
|---|---|---|---|---|---|
| 2026-12-30 | One-thread streaming joins its writes across flushes, stored blocks and members (#66) | i9, paired with 0.1.1, 500,000 lines flushed one by one: 1 thread 1.40× streaming, 1.55× command into a pipe, 161 writes instead of 500,000; wd-256 and Silesia within 1% | files of 64 KiB blocks or members slower into a pipe on one thread (VM only); released by Louis's exception, the 2× pipe target being missed | 0.1.2 | one i9 candidate |
| 2026-12-30 | A direct decoder for one thread, and cheaper streaming on many (#61) | i9, paired with 0.1.0, wd-256: 1 thread 1.49× streaming, 1.50× command, 1.13× fresh; 4 to 20 threads streaming 1.02 to 1.08×; one-thread peak memory −20% | wd-256 fresh at 20 threads 0.6% slower, by Louis's exception; one-thread writes are smaller, so files flushed very often are slower into a pipe | 0.1.1 | a day: two i9 candidates, one rejected |

(mibz2's record is its own `docs/team/DELIVERED.md`.)
