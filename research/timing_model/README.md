# The timing model

It forecasts how long a call takes, and says where the time went. It is kept apart from the storage model
([`../resource_model/`](../resource_model/README.md)): nothing here forecasts memory.

| File | What it does |
|---|---|
| `files.json` | The files, pinned by digest, and which ones set prices |
| `trace/` | Makes a traced copy of a published crate: exact pieces of its source are replaced, or the build stops |
| `measure.py` | Counts work, times single chunks, records timelines, and times the unmodified crate |
| `schedule.py` | The decoder's own scheduling rules, run on prices |
| `model.py` | Fits prices, freezes a forecast, scores it |
| `account.py` | Divides the measured wall time among the stages |
| `exposure.py` | Work added to one stage, and how much of it the caller waits for |
| `compare.py` | Another model of the same release, fitted and scored on the same files |
| `after.py` | What was looked at after the score, and is no test of it |
| `counters.py`, `i9.py` | The i9 run: all of the above, then hardware counters by stage |
| `causes.py` | What the counters say, by rules written before them |
| `evidence/`, `forecasts/`, `published/` | What was measured, frozen and concluded |

## How a time is made

1. **Work is counted, not timed.** For each chunk: literals, bytes stored uncompressed, commands, matched bytes, near,
   far and long matches, how unpredictable the next symbol's kind is, and bits scanned to find its start. False block starts are counted too, since threads decode them.
2. **Prices** are fitted on 10 files (7 for 0.1.5), one thread and one chunk at a time. A second fit gives their slowdown
   inside the real decoder at each worker count, and what memory costs when it is first used.
3. **The schedule** lays the priced pieces out in time by the decoder's rules: what a free thread takes, which
   buffers it may use, when windows are handed on, who writes. Waits are what is left between the pieces. So
   the forecast is the end of the last piece, never a sum of processor time.
4. Workers beyond the processors share them evenly, which stretches time without changing the order.
5. One factor for each contract and worker count holds what the stages leave out. For 0.1.6 it is 0.99 to 1.09 up to 4
   workers, and 1.22 to 1.35 on 10 and 20, where the VM has 4 processors. For 0.1.8 it is 0.94 to 1.04, and 1.15 to 1.30.

## What the account can and can't separate

- At each instant the clock is divided among the threads at work. Stages and idle time add up to it exactly.
- "At work" means that a thread is inside a stage. On more workers than processors it may be queueing for one.
- The first use of the returned vector's memory happens inside replay. It has a price, and no clock of its own.
- In the one-pass decoder, Huffman decoding and match copying are one loop. Only its tables, checksum, writes
  and history moves are timed apart.
- `overlaps` times kernels with a part taken out. Their savings don't add up when the processor overlaps them.
- Why a stage is slow (stalls, cache misses, mispredicted branches, a busy sibling) needs the i9's counters.

## Results for 0.1.5, 0.1.6 and 0.1.8

[The journal entry](../../docs/journal/2027-01-01-timing-model/README.md) has it.

## A new release

Add its digest and patch counts to `trace/instrument.py` (it stops, naming the piece that moved), and its roles to
`files.json`. `TIMING_CRATE=0.1.5` goes back to an older release. Then:

```sh
W=/tmp/tm; E=research/timing_model/evidence/VERSION-vm; cd research/timing_model
python3 measure.py build $W CRATE
python3 measure.py count $W FILES $E/work.json.gz
python3 measure.py probe $W FILES $E/probe.json.gz
python3 measure.py trace $W FILES $E/trace.json.xz --rounds 5
python3 measure.py time  $W FILES $E/time-price.json --role price
python3 model.py forecast $E forecasts/VERSION-vm.json   # commit and push, then:
python3 measure.py time  $W FILES $E/time-heldout.json --role heldout --rounds 9 --forecast forecasts/VERSION-vm.json
```

Files that have been scored once are no longer unseen. Add new ones to the held-out set first.
