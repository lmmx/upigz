# Delivered

What the team has shipped. One line per merged change that alters performance or behaviour users see, newest first.

Each line gives the measured effect on the primary workloads (PERFORMANCE-POLICY.md §2), any documented secondary regression, the release that carries it, and roughly how much engineering it took.

| date | change | effect (CI paired bench, wall) | regressions accepted | release | effort |
|---|---|---|---|---|---|
| 2026-12-31 | Repeated text is copied with fewer checks and branches (#93) | i9, paired with 0.1.4, wd-256 streaming: 1.14, 1.15 and 1.13× on 4, 10 and 20 threads (10.6 GB/s on 20); command 1.10 to 1.11×, fresh 1.09 to 1.12×; Silesia 1.05 to 1.12×; memory unchanged | none: the command on 1 thread was 0.6% slower in the first run and level in the re-run | 0.1.5 | one i9 candidate, run twice |
| 2026-12-31 | Streaming on many threads holds less, and the calling thread helps with replay (#81) | i9, paired with 0.1.3, wd-256 streaming: peak memory −18, −15 and −32% on 4, 10 and 20 threads; 20 threads 1.22× streaming and 1.14× command; 4 threads 1 to 2% faster; Silesia peak memory −12 to −20% | Silesia at 20 threads 0.7% slower streaming and 0.8% fresh, and 0.7% fresh on 1 thread | 0.1.4 | two i9 candidates, the first rejected |
| 2026-12-31 | Many threads write whole output straight into the returned vector (#72) | i9, paired with 0.1.2, wd-256 fresh: 10 threads 2.35×, 20 threads 3.08×, 1 thread 1.04×; Silesia 1.51× and 1.87×; peak memory −5 to −13% on 2 or more | fresh at 2 threads 15% slower on wd-256 and 8% on Silesia, at 4 threads 5% on Silesia (one thread fewer than 0.1.2 ran); command at 10 threads 1.5%, probably layout; large joined files slower on 2 to 4 threads (VM only) | 0.1.3 | one i9 candidate |
| 2026-12-30 | One-thread streaming joins its writes across flushes, stored blocks and members (#66) | i9, paired with 0.1.1, 500,000 lines flushed one by one: 1 thread 1.40× streaming, 1.55× command into a pipe, 161 writes instead of 500,000; wd-256 and Silesia within 1% | files of 64 KiB blocks or members slower into a pipe on one thread (VM only); released by Louis's exception, the 2× pipe target being missed | 0.1.2 | one i9 candidate |
| 2026-12-30 | A direct decoder for one thread, and cheaper streaming on many (#61) | i9, paired with 0.1.0, wd-256: 1 thread 1.49× streaming, 1.50× command, 1.13× fresh; 4 to 20 threads streaming 1.02 to 1.08×; one-thread peak memory −20% | wd-256 fresh at 20 threads 0.6% slower, by Louis's exception; one-thread writes are smaller, so files flushed very often are slower into a pipe | 0.1.1 | a day: two i9 candidates, one rejected |

(mibz2's record is its own `docs/team/DELIVERED.md`.)
