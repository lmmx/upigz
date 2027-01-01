# A timing model by stage, for 0.1.5, 0.1.6 and 0.1.8

**1 January 2027. Research host only (4 shared vCPUs, no hardware counters). Nothing ran on the i9.**
[Rule](https://github.com/lmmx/upigz/pull/2#issuecomment-8279312392) posted at 10:51 UTC. Forecast frozen and pushed in
`9a1cee12921d9d52ee1cf7d6ab5fbd0c8d3cfbd3` before any held-out file was timed.

## Verdict for 0.1.5: not better, by the rule

The rule asked for two things, against the stronger bytes-only baseline. The stage model met the first only.

| 120 held-out results | Stage model | One rate per byte | Fixed cost and a rate |
|---|---|---|---|
| Median error | **5.4%** | 26.5% | 30.5% |
| Mean error | 9.7% | 31.0% | 32.2% |
| Bias | −6.7% | +1.3% | −11.6% |
| Inside the 90% range | 87% | 91% | 100% |
| Which of two files is faster per byte | 323 of 377 | says nothing | 227 of 377 |
| Whether more workers help | 69 of 71 | 71 of 71 | 71 of 71 |
| Files with the lower mean error (7 of 8 needed) | **6** | | |

It lost on the Go distribution (8.9% against 5.9%) and on Kafka's jars (40.1% against 35.4%). Up to 4 workers its
median error is 5.9%, and on 10 and 20, which share 4 processors, 4.8%. By contract: fresh 4.9%, streaming 7.0%,
command 5.0%.

So the page showed the account and the score, and didn't lead with them.

## The worst miss

All 15 misses above 20% are `kafka-jars`, which hardly compresses: 95% of its bytes are literals. In it pass 1
takes 0.9 to 2.7 ns for each literal (10th to 90th percentile of its chunks, tables left out). The model has one price for a
literal, 0.56 ns. This isn't peculiar to jars: the few chunks of the priced files that are over 90% literals have
medians of 2.6 ns in Silesia, 2.2 in Python's source and 0.5 in R's. Three more kinds of counted work were tried
afterwards (bits read, literals late in a run, literals by their share of the output), with `kafka-jars` among the priced
files. Its pass-1 error stayed at 38% with each ([`after.py`](../../../research/timing_model/after.py), on measurements
made after the score). The count that explains it wasn't known then. (It was found later the same day: [below](#016-later-the-same-day-the-rule-is-met).)

## Where the time goes

Averages over the 7 priced files. Shares are of wall time.

- **Huffman decoding is the largest stage** whenever there is more than one worker: 50 to 67% of a library call's wait, with its
  tables. Replay takes 18 to 30%, and the search for block starts 7 to 8% on 2 and 4 workers and about 20% on 10 and 20, where chunks
  are a quarter as long, so four times as many starts are looked for.
- **Waits are mostly hidden behind work.** No thread is at work for only 1 to 2% of the time. But fresh output keeps 91%
  of its 4 threads at work, and streaming 71% of its 5.
- **What a change is worth isn't its share.** By the schedule, a search twice as fast would save about 3% on 4
  workers and 10% on 10. (Later the same day the schedule failed a direct test, below. Don't rely on these two.)
- **The command** spends 8 to 15% starting and loading its file.

Tracing changed every library call's median time by under 1.5%. For the command on 2 and 20 workers it was 4.2% and 3.5%, over the
rule's 3%, part of which is writing the trace out. Those two are marked on the page.

## Does the schedule know what the caller waits for? Not well enough

[Rule](https://github.com/lmmx/upigz/pull/2#issuecomment-8281182104) and forecast
([`6b637cbc`](https://github.com/lmmx/upigz/commit/6b637cbc31b8bc8d9ff30902306e1d7aa3cbed5f)) came before the data. Each
pass-1 or replay piece got 0, 200 or 600 µs of added work, in 24 cells (3 priced files, fresh and streaming, 2 and 4
workers), 15 rounds. The limit was a median error of 20% at 600 µs.

| Added wait at 600 µs a piece | Median error |
|---|---|
| The schedule | **20.5%, so it fails** |
| Added work split evenly over the workers, by the pieces that ran | 11.1% |

At 200 µs they were 31.9% and 31.5%.

The schedule said too much on 18 of the 24 cells. The data is noisy: in 10 cells the 95% interval is wider than the
measured wait itself, and one wait is below zero. So this says that the schedule isn't shown to be right, more than where it
is wrong. It is a marginal miss. The review found that the forecast had stretched the added work by the left-over factor
(up to 1.07), and that without it the error is 15.7%. The rule was for the forecast as frozen, so the verdict stands.
The i9 run leaves the factor out. The "twice as fast" figures came off the page. The forecast of whole times doesn't rest on them, and its
score stands. ([Result](../../../research/timing_model/published/exposure-0.1.5-vm.json),
[script](../../../research/timing_model/exposure.py).)

## Against the other timing model

Branch `research/015-wall-time` has a second model of 0.1.5, with its own frozen forecast and score on other files. By a
[rule posted first](https://github.com/lmmx/upigz/pull/2#issuecomment-8281081700), its code was fitted on this study's 7
priced files and scored on the same 120 results. That is retrospective: the times were already published.

| | This model | The other form |
|---|---|---|
| Median error | **5.4%** | 9.6% |
| Mean error | **9.7%** | 13.7% |
| Bias | −6.7% | **+0.5%** |
| One worker, median | 8.0% | **6.6%** |
| Lower mean error, by file | **6** | 2 (Go, Kafka's jars) |

The inputs aren't equal: this model also uses traces and single-chunk timings of the 7 files, and the other fits 11
numbers to whole times. So this form is carried forward, at the price of more measuring. ([Result](../../../research/timing_model/published/compare-0.1.5-vm.json).)

## 0.1.6, later the same day: the rule is met

Fitted on the published crate (`df442cc0…febacb`) and 10 files, and frozen in
[`749eb07a`](https://github.com/lmmx/upigz/commit/749eb07af0436bf0d1dd774959d8ba5b9823b836). The
[rule](https://github.com/lmmx/upigz/pull/2#issuecomment-8282227974), the same as before, was posted before any of 8 new files was timed.

**What changed in the model.** The worst miss above has a cause: blocks stored uncompressed. Kafka's jars hold files that
were already compressed, and the model had counted their stored bytes as Huffman literals, in the prices as well as in the forecasts. Counted
apart, a real literal costs 2.6 ns in pass 1 and a stored byte 0.2. On 0.1.5's own data, the error in pass 1 for the jars,
unseen by the fit, goes from 62% too low to about 5% too high (the review's own refit got 2 to 9%). That is hindsight, and 0.1.5's score stays as recorded.

| 120 held-out results | Stage model | One rate per byte | Fixed cost and a rate |
|---|---|---|---|
| Median error | **6.3%** | 15.4% | 19.5% |
| Mean error | **7.3%** | 35.2% | 30.4% |
| Bias | +3.1% | +10.5% | +6.4% |
| Inside the 90% range | 95% | 85% | 96% |
| Which of two files is faster per byte | 353 of 365 | says nothing | 335 of 365 |
| Whether more workers help | **74 of 75** | 65 of 75 | 63 of 75 |
| Files with the lower mean error (7 of 8 needed) | **7** | | |

The forecast records the digest of `files.json` as it was at `749eb07a`. Only its description has been corrected since.
It lost on Rust's standard library (10.2% against 4.4%). The median error grows with workers, from 3.7% on one to 9.9%
on 20, where 20 threads share 4 processors. ([Score](../../../research/timing_model/published/score-0.1.6-vm.json).)

**The schedule's test** was run again by the same rule, and 0.1.6 passes it: 7.3% off at the median on the larger dose, limit 20%. It is no
proof that the schedule adds anything, because splitting the added work evenly over the workers was closer, at 5.5%. At the
smaller dose it was 28.8% off. Savings stay off the page until it also holds on the i9.
([Result](../../../research/timing_model/published/exposure-0.1.6-vm.json).)

**Shares** have barely moved. With more than one worker, Huffman decoding and its tables take 51 to 68% of a library call's wait, replay 16 to 27%, and the
search for block starts 8 to 9% on 2 and 4 workers and 21 to 22% on 10 and 20.

## The i9, 0.1.6: the model passes on all 8 files

Run `i9-timing/20270101T164228Z` at `e710914a`, 16:42 to 17:00 UTC, by the [registration](registration.md). Bundle SHA-256
`3857f8a9c9450cb0af26a294c9f78a7a538d819c9f667341cbbbc8e6db205b7c`, on the `evidence` branch. Every output was exact. The forecast, both
scores, the account and the causes were rebuilt here from the raw rows, and match. By rule:

1. **Better.** The 8 files had been timed on the VM, never on the i9.

   | 120 results | Stage model | One rate per byte | Fixed cost and a rate |
   |---|---|---|---|
   | Median error | **4.1%** | 21.3% | 16.2% |
   | Mean error | **5.4%** | 35.8% | 23.1% |
   | Inside the 90% range | 98% | 89% | 98% |
   | Which of two files is faster per byte | 382 of 397 | says nothing | 370 of 397 |
   | Whether more workers help | 82 of 82 | 73 of 82 | 73 of 82 |
   | Files with the lower mean error | **8 of 8** | | |

   The worst file is the smallest, SQLite's source, at 13.3%.
2. **Pass 1 is branch-bound up to 10 workers, and never memory-bound.** It is branch-bound in 8 of 10 cells at each of 2, 4 and 10 workers, and in 1 of 10 at 20,
   where two threads share each core. With a core to itself it loses 25 to 34% of its slots to wrong guesses, except on
   Kafka's jars (7 to 16%). Loads waiting past L2 stop it for 1 to 3% of its cycles. Replay is branch-bound on Wikidata and the web graph up to 10 workers,
   and memory-bound only on Kafka's jars.
3. **Sharing a core doesn't interfere,** by the rule: ten workers on 5 cores have 0.66 to 0.81 of the speed of ten on 10. But the second thread
   adds little: ten workers on 5 cores ran at 0.90 to 1.29 times the speed of five.
4. **The schedule holds.** 10.9% off at the median on the larger dose. An even split was 14.1% off. At the smaller dose the schedule was 26.0% off.
   Savings are back on the page.
5. In 10 of the 30 cells a program and its own copy aren't shown to be within 5%. No difference under 5% is read there.
6. Valid: no counter was shared, no core throttled more than before the run, and the checks between steps read at most 69 °C.
7. **The first-pass cursor stays closed.** On Wikidata streaming, pass 1 is branch-bound at 10 workers (30%) and at 20 (20.4%, just over the line). Neither route would have
   passed without that: stores stop it for 0.1 to 0.3% of its cycles, where 20% was needed, and instructions could save at most 2.3%, where 3% was needed.

**What it points to.** Pass 1 takes 48 to 65% of a library call's wait. Up to 10 workers, wrong guesses are its largest measured waste on most files: 48 of them
for each 1,000 bytes of Wikidata and 90 on the web graph, at 4 workers. So a branch that can't be predicted is a target worth looking for. That isn't to say that
removing instructions is worth less: useful work takes more of its slots than wrong guesses do. Only the closed cursor's 3.5% was shown to be
too little. The counters don't say which branch it is. That needs a sampled profile, and a forecast of its own before any code.

**How far to trust a saving.** The schedule's median error on added work was 6% on 4, 7% on 10, 27% on 20 workers. So at 20 workers its savings are
rough, and mostly too high. The command was never tested. Tracing slowed fresh output on 2 workers and the command on 1 by 3.3%, over the 3% limit, and the page marks both.

## Which branch pass 1 guesses wrong, and why a loop without it didn't pay

The i9's counters can't say which branch it is. So a copy of 0.1.7's pass 1 (`tokens.rs` is the same as 0.1.6's) recorded, in order, every data-dependent outcome of the
main loop, the match copy and the code-length header, and a fixed predictor with history guessed each. **Building the decode tables was left out.** By Callgrind, what lies
outside the main loop, mostly that, is 9% of the misses on Wikidata and 3% on Silesia. The rules came first
([method](https://github.com/lmmx/upigz/pull/2#issuecomment-8286605336), [probe](https://github.com/lmmx/upigz/pull/2#issuecomment-8286656873)), then
[the result](https://github.com/lmmx/upigz/pull/2#issuecomment-8286768145). Scripts:
[`branches/`](https://github.com/lmmx/upigz/tree/master/research/timing_model/branches).

**The predictor is believable on 4 of 5 files.** It makes 88 to 97% of the misses that the i9 counted on Wikidata, Silesia, the web graph and R's source. On Kafka's jars it
makes 23%, so nothing is said about them.

**It is the test for a literal or a match,** made up to three times a turn. It makes 80% of the simulated misses on Wikidata and 87% on Silesia, or 70% and 84% of all that the
i9 counted. Remembering history barely helps, so it is hard to predict. A miss costs 80 to 90 of the core's slots. At most, streaming on 4 and 10 workers, the
wait would fall by:

| Without the misses of | Wikidata | Silesia |
|---|---|---|
| The three literal tests | 16.7%, 14.1% | 13.7%, 11.1% |
| The match copy's length | 2.0%, 1.5% | 0.4%, 0.0% |
| The match copy's distance | 0.3%, 0.6% | 0.7%, 0.5% |
| The refill before a distance | 0.3%, 0.4% | 0.9%, 0.4% |

These share the i9's loss among every miss it counted. The result posted on #2 shared it among the simulated ones, which made Wikidata's first row 18.9% and 16.9%.
No verdict changes.

**This loop without the test costs more than it saves.** It handles every symbol alike and gives the same tokens and window. On Wikidata it takes the misses from
13.9 to 4.3 million, and the instructions from 2.16 to 3.95 billion. (Both are Callgrind's, whose predictor is simpler than the one the rule named. Even if every miss
went, the added instructions would cost more.) Priced for the i9, pass 1 takes 1.29 times as long there and 1.35 on Silesia. Timed on the VM it took 1.25 and 1.38 times. An
earlier build, not kept, still had the branch because the compiler had reordered a test, and was slower still.

Only this one loop was tried, and its code isn't the best possible. By the reviewer's estimate it runs 64 instructions a symbol on Wikidata, and would need about 41 to break even
and 34 to save 5% of the wait. A very different layout isn't ruled out.

**What a successor must beat.** A design that settles three literals with one test may add about 8 instructions a turn. Above that it saves less than 5% of the
wait in at least one of the four cases. [C12](https://github.com/lmmx/upigz/blob/08bbec4f/research/compound_tokens/C12.md), in the separate compound-tokens study, adds 32 to 35. Its forecast
here, frozen at 17:24 UTC before its timings were posted, was no gain, with pass 1 at 1.01 to 1.02 times the time. At 17:43
[that study rejected it](https://github.com/lmmx/upigz/blob/55d3d2fc/research/compound_tokens/C12.md). Against C8, its own previous version, 8 intervals for elapsed time and 9 for
processor time were worse and none was better. Pass 1 took 1.09 times as long on Wikidata and 1.15 on Silesia, but both intervals include 1. So the forecast of no gain held. Its
size isn't tested: it was for the i9, and the trial ran on a cloud machine.

## 0.1.8, on the VM: not better, by the rule

[Rule](https://github.com/lmmx/upigz/pull/2#issuecomment-8288792225), the same as before. Forecast frozen and pushed in
`296cecc2c36cbc815b59556014b1a057784a9578` before any of its 8 held-out files was timed. All 8 were new to the study. The
model gained 0.1.8's route for two workers, its threaded reading of files, and its 19 streaming workers on 20 processors.

| 120 held-out results | Stage model | One rate per byte | Fixed cost and a rate |
|---|---|---|---|
| Median error | **6.7%** | 12.4% | 15.3% |
| Mean error | **8.4%** | 23.1% | 19.6% |
| Bias | −4.8% | +16.8% | +9.8% |
| Inside the 90% range | 82% | 92% | 98% |
| Which of two files is faster per byte | 219 of 226 | says nothing | 175 of 226 |
| Files with the lower mean error (7 of 8 needed) | **4** | | |

By workers, as the rule promised:

| Median error | 1 | 2 | 4 | 10 | 20 |
|---|---|---|---|---|---|
| Stage model | 6.5% | 6.6% | 6.7% | 7.8% | 6.1% |
| One rate per byte | 17.4% | 11.9% | 13.6% | 7.8% | 6.9% |
| Fixed cost and a rate | 11.0% | 11.7% | 14.9% | 16.1% | 17.5% |

So up to 4 workers the stages forecast better, and on 10 and 20 their median is hardly better than one rate per byte's. The VM has 4 processors, so this
doesn't test the 19-worker rule.

- **Where it lost:** Zookeeper's jars (13.4% against 9.6%), a small Babel package (15.6% against 12.2%), NumPy's source (10.2% against
  8.5%) and the Skitter graph (7.4% against 6.3%). For the first three the forecast was too short, by up to 26%. Babel's was
  already 13 to 14% short in the library on one worker. The other two went wrong mainly from 4 workers up. They are the three smallest files once
  decoded. Why isn't known.
- **The ranges were too narrow:** 82% of results fell inside ranges meant to hold 90%. Up to 4 workers it was 92%, and on 10 and 20 only 67%.
- **The VM drifted.** Looked at after the score, so no part of it: the 10 priced files were timed again within half an
  hour, and took 8 to 15% longer, by the median at each worker count. That is as large as the model's errors
  (`evidence/0.1.8-vm/time-price-again.json`). It doesn't excuse the miss: with every held-out time taken as 5% too long the model would
  just pass, but at 4%, or at 6% and more, it still fails. Another VM forecast should time a
  priced file between held-out ones, and say beforehand how it will correct for drift.
- **Tracing** changed the median time by over the 3% limit in three of 15 cases: fresh output on 1 worker (−3.3%) and 4 (4.4%), and streaming
  on 4 (3.1%). The prices inside the decoder come from those traced runs.

The VM's prices on the page are now 0.1.8's. They were fitted before the drift was seen, and carry it as an uncertainty.
The i9's stage shares, counters and prices are still 0.1.6's.

## Next

The i9's search and replay prices date from 0.1.6, and 0.1.7 changed that code. Fitting them again needs an i9 run of its
own, registered, and behind every release run.

## Review, same day

One independent review before merging. It rebuilt the score from the raw timings with its own script and got the same
numbers, and matched the stage account on four cells. It asked for corrections to the text and the page, made here: savings
shown beside stages that couldn't hold them, threads that never start counted as idle on small files, match prices left off
the list, a claim about Kafka with no data behind it, and a file called unseen that the rehearsal had timed. The
forecast and its score didn't change.

**0.1.6** had its own review. It rebuilt the scores and shares from the raw timings and got the same, and refitted the model with stored bytes
priced as literals again: the error on Tomcat's jars went from 8.5% to 34.5%. It found three faults, fixed here: slots miscounted when two threads share a
core, counter rules that left choices until after the data (now computed by `causes.py`), and a wrong file count on the page.

**The branch study** had its own review. It rebuilt both copies, got the same counts and its own timings within 1%, and found that table building had been left out. The
shares and the table above are corrected for that.

**0.1.8** had its own review. It regenerated the forecast, the prices and all three releases' results exactly, and matched the two-worker schedule to
the source. It found that a sentence here had excused the miss by comparing with the wrong baseline, and that the page gave the one-worker price
of reading a file as if it held for all. Both are corrected, and the figures by worker count and the tracing costs were added.
