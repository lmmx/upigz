# STOP • retain published upigz 0.1.5

No candidate for review or i9 scheduling. The memory gate failed and
the two frozen exposures missed the timing rule. The experiment ended
after about 25 minutes, before the 60-minute checkpoint, because the
failure reproduced across layouts and worker counts. No production files
changed.

| Identity | Exact revision |
|---|---|
| Published release | `82faf6d60cc887c1d3dec695ffca30dd523f5ca1` |
| Freeze before patch | `27096878731c39aa88ab478489ed4b82913625ce` |
| Evidence head | `c2ce68c7c995b8f6c7f34c8f0fc6acf0793c7c00` |
| Release and evidence src tree | `e41cd979e57fbaff517f6beaa05e81945743b290` |
| Rejected fresh.rs Git blob | `36b62df3bc72b00300f8f3668c8762c061fddf5e` |
| Reproduction patch SHA-256 | `e602deedd3939b5eba2cedf24b52bd5f1037e2c7dc4ad23440170b2c6af1e2e1` |

On single-member Wikidata, 65,524 destination pages explain almost
all the extra faults. Stock has no final copy to eliminate. Earlier spill
assembly on concatenations increased four-worker median peak RSS by
51–87 MiB with an empty final member. On a 257 MiB three-member input
the returned capacity grew from 260 to 384 MiB. In the targeted follow-up
42 calls that succeeded on stock failed with OutOfMemory on the trial.
The VM controls cannot establish a 10% throughput gain.

[Results and limitations](RESULTS.md) · [Reproduction and raw fields](README.md)
· [Frozen decision](FREEZE.md) · [Raw observations](data/)

Keep the experimental patch out of the release. No huge-page or allocator
intervention was used. The direct decoder, thread startup, entropy and
streaming implementations are untouched.
