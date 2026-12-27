# W3 scaling using elapsed time alone

**The model overstates how much faster fresh calls get as thread
count rises.** On the i9 at ten threads, the streaming forecast is
3.58× the t1 rate, compared with 3.85× measured. The same comparison
for THP calls gives 4.27× predicted and 3.58× measured. Release is
outside both times. At twenty threads, the predicted THP speedup
rises further and the observed speedup falls.

This is a diagnostic of the frozen schedule. It uses no process
CPU measurement. The [clock controls](CLOCK_RESULTS.md) motivated the
[comparison](CLOCK_PROTOCOL.md#elapsed-time-comparison) after the
original scores were known. It is separate from the forecasted
pair decisions. Instrumentation, order, backings, clock rates, kernel
paths and panel timing can all differ across these measurements.

![W3 speedup errors by host, thread transition and mode](../evidence/v5/readback/scaling/effects.svg)

## What the chart measures

Take a lower setting a and a higher setting b. For one corpus,
decoder, chunk, boundary m and layout, speedup is wall(a,m) /
wall(b,m). Each point is 100 times the natural log of forecast
speedup divided by observed speedup. A positive number means
the forecast promises too much speedup. A negative number means
too little. The first two columns of numbers are geometric means.
Their ratio gives the point when transformed to log units. The 15% target
applies separately to median absolute wall error.

Each row combines four inputs, two decoders and two layouts. The
intervals come from 4,096 resamples of whole corpora. Shared inputs,
overlapping Wikidata prefixes, repeated layouts and the small number
of files limit their interpretation. No trial pairing between thread
counts or modes is assumed. This uses every one of the 160 matched VM
positions and the 320 primary i9 positions. The
[table](../evidence/v5/readback/scaling/effects.tsv) includes each
arm separately. Multiple transitions reuse the same walls.

## Separating a baseline miss from a scaling miss

For each position use E(t,m) = 100 ln(predicted wall / observed
wall). Here a negative value means a forecast that finishes too
early. With s denoting stream, compute E(b,m) from four terms.

| Term | Definition | Interpretation |
|---|---|---|
| Base | E(a,s) | Stream error at the lower thread setting |
| Stream scaling | E(b,s) − E(a,s) | Change in stream error with thread count |
| Boundary | E(a,m) − E(a,s) | Extra error already present at the lower setting |
| Interaction | E(b,m) − E(b,s) − E(a,m) + E(a,s) | Additional change for this boundary as threads rise |

The speedup error in the chart is −(stream scaling + interaction). The interaction includes any changes
to the algorithm, barriers, memory traffic and allocation lifetimes
between streaming and fresh calls. No separate service price follows
from this identity.

### One to ten threads on the i9

| Boundary | Base | Stream scaling | Boundary | Interaction [95%] | Total log wall error at t10 |
|---|---:|---:|---:|---:|---:|
| Stream | −17.55 | +7.26 | 0 | 0 | −10.29 |
| 4 KiB call | −17.55 | +7.26 | −5.56 | −19.66 [−29.65, −9.48] | −35.52 |
| 4 KiB inclusive | −17.55 | +7.26 | −5.84 | −22.83 [−34.16, −11.51] | −38.97 |
| THP call | −17.55 | +7.26 | −5.97 | −24.85 [−35.03, −14.67] | −41.12 |
| THP inclusive | −17.55 | +7.26 | −6.01 | −25.00 [−35.16, −14.83] | −41.30 |

* **The gap is present inside the call.** At ten threads, THP has
  an additional −24.85 log points of interaction before release.
  Both M3a (−25.53) and M0 (−24.17) contribute. A constant
  adjustment to t1 prices or teardown would leave most of it intact.
* **The pattern differs by machine.** Going from one to four threads,
  both overpredict stream scaling. The error is +6.53 [4.35, 8.70]
  on the VM and +11.13 [4.44, 17.83] on the i9. The i9 4 KiB
  inclusive speedup error is +17.88 [16.13, 20.61], compared with
  +4.42 [−2.65, 11.49] on the VM.
* **Ten to twenty threads is not a uniform gain.** For stream, M3a
  predicts 1.01× and measures 0.94×. M0 predicts 0.97× and measures
  1.02×. Pooling these nearly cancels the errors. For THP calls,
  the combined prediction is 1.02× versus 0.96× measured. Its log
  error interval includes zero by a narrow margin [−0.0006, 12.37].
  The mean interaction for THP calls from one to twenty threads is
  −29.62 [−41.40, −17.83]. Most of the interaction is already visible
  at ten. This transition cannot identify a physical SMT rate. See
  [the placement controls](PLACEMENT_RESULTS.md) for a separate test.

## Reproduction

The computation reads identity fields, predicted ns and observed ns
from the two existing wall tables. Run from the interface root.

```sh
python3 -m v5.wall_only /tmp/cfar-scaling
diff -qr evidence/v5/readback/scaling /tmp/cfar-scaling
```

Every arm-level calculation checks the log identities before aggregation.
The full score replay regenerates both sets of input clocks and compares
the table and chart with their committed bytes.
