# Benchmarks

How fast does the latest published upigz decode one gzip member? Compare it with **libdeflate 1.25** on the same Intel Core i9-10900K, or [compare every release](<https://lmmx.github.io/upigz/pr-preview/pr-110/benchmarks/history/index.md>). For rapidgzip, gzippy, ISA-L and the rest, see the [Competitor comparison](<https://lmmx.github.io/upigz/pr-preview/pr-110/benchmarks/alternatives/index.md>).

See the [release records](<https://lmmx.github.io/upigz/pr-preview/pr-110/benchmarks/history/index.md>) for measurement status.

## What the clock includes

All three tests use the same Wikidata file. The clock stops at a different point in each test. Choose the one that matches how you use the decoder.

| Measurement | upigz | libdeflate 1.25 · one thread |
| --- | --- | --- |
| **Fresh whole-output API** | `Decoder::decode` returns a new vector. | Allocate a new buffer of the known size and call `libdeflate_gzip_decompress_ex`. |
| **CLI end-to-end** | `upigz -p T FILE` streams to `/dev/null`. | `libdeflate-gzip -dc FILE` buffers the output before writing to `/dev/null`. |
| **Bounded streaming API** | `Decoder::decode_to` writes to `/dev/null` with at most T + 2 chunks in flight. | No matching writer API. This view reports only upigz GB/s. |

Each sample starts a new process. **API** timing starts with the compressed input in memory and the decoder ready. It includes allocation and the first decode through return, excluding output release and process teardown. **CLI** timing runs from launch through exit, including reading a cached file, decoding, writing and cleanup. Both commands have the same destination but different memory requirements.

## Reading the numbers

Decoded GB/s counts a billion **output** bytes per second. Higher is faster. The dotted line is libdeflate on one thread, timed in the same run and the same measurement, so it stays level across upigz thread counts. Each point's details also give its speed as a multiple of libdeflate's, where **1× means equal speed**. A request for T workers also has a calling thread that handles output.

The [registered method](<https://github.com/lmmx/upigz/blob/master/docs/journal/2026-12-30-i9-release-0.1.0-v2/registration.md>) fixes the following choices before timing.

- **Input** is one `gzip -6 -n` member, `wd-256.json.gz`, from the 16 November 2026 Wikidata dump. It expands from 40,095,641 to 268,385,295 bytes.
- **Correctness** requires both file hashes, byte-for-byte output checks before timing, and CRC-32 and ISIZE checks during decoding.
- **Sampling** pairs each shuffled round with its reverse after one warmup. Each worker count gets 56 pairs for fresh output, 112 for CLI and 224 for bounded streaming. [The first attempt](<https://github.com/lmmx/upigz/blob/master/docs/journal/2026-12-30-i9-release-0.1.0-result.md>) showed that streaming needed more repeats.
- **Precision** is checked by running the same 10-worker configuration twice in each round. All three time ratios must have their entire 95% intervals within 0.95–1.05. Points show geometric means with intervals that account for variation across pairs and batches.
- **Hardware** is one physical i9-10900K with 10 cores and 20 logical CPUs. Both builds target x86-64-v3. upigz uses the published crate’s default features and automatic chunk size.

[Research experiments](<https://lmmx.github.io/upigz/pr-preview/pr-110/journal/experiments/index.md>), [prototype races](<https://lmmx.github.io/upigz/pr-preview/pr-110/journal/prototype/index.md>) and [CI evidence](<https://lmmx.github.io/upigz/pr-preview/pr-110/benchmarks/ci/index.md>) have their own records and comparison rules.
