# Changelog

What changed for users of upigz: speed and memory, the API and the command, fixes, and where it
runs. The work behind each version is in the repository's journals (`docs/journal/`).

## [0.1.2] - 2026-12-30

Fixes 0.1.1's slow one-thread writing of files that were flushed often. The API, the command's options and the
decoded bytes of a sound file are unchanged. What a damaged file gives before its error has changed.

All of this applies to `Decoder::decode_to` and the command on one thread, when no chunk size is set. Many threads and
`Decoder::decode` work as before.

### Speed

- **Output is written in pieces of about 128 KiB,** however often the compressor was flushed and however small the
  file's stored blocks or members are. 0.1.1 wrote at least once for each flush, stored block and member. The `BufWriter` that 0.1.1's notes suggested is no longer
  needed.
- **A file flushed after every line** decodes 1.40 times as fast as in 0.1.1 to a stream that discards it, and 1.55 times
  by the command into a pipe. That is 500,000 lines of 42 bytes on an i9-10900K, built for `x86-64-v3`: 161 writes
  instead of 500,000.
- **Ordinary files** are as fast as before: Wikidata JSON and the Silesia corpus moved by 1% at most, at 1, 4, 10 and 20 threads.
- **Files made of 64 KiB blocks or members,** as BGZF's are, can be slower into a pipe than in 0.1.1, because two of them
  now share one write that a pipe takes in two parts. On a 4-CPU cloud machine two such files took 13 and 29% longer. This
  hasn't been timed on the i9.

Memory is unchanged.

### Damaged files

- **The last 128 KiB or so before an error is no longer written.** A damaged file that decodes to less than that gives no
  output at all, and that includes sound members before the damaged one, or a sound file with other data after it. The error
  is the same. If the fault is a bad checksum, or other data after a sound file, more than one thread or a chunk size
  (`--chunk-kib 1024`) still writes the whole output. For a file that is cut short or damaged in the middle, those can write
  less than one thread does: only 0.1.1 on one thread gives exactly what it gave.

## [0.1.1] - 2026-12-30

Faster on one thread, faster streaming on many, and less memory on one. The decoded bytes, the API and the
command's options are unchanged. How one thread writes its output has changed.

### Speed

Measured against 0.1.0 on an i9-10900K, both built for `x86-64-v3`, on 256 MiB of Wikidata JSON and on the Silesia
corpus, each as one gzip member:

- **On one thread** upigz now decodes straight to the output: 1.49 to 1.63 times 0.1.0's speed writing to a
  stream, 1.50 to 1.58 times by the command, and 1.13 to 1.34 times when `Decoder::decode` returns a vector.
  This route is taken when no chunk size is set.
- **Streaming on 4, 10 and 20 threads** is 2 to 8% faster, and the command 1.5 to 4%.
- **`Decoder::decode` on many threads** is about as fast as before. On 20 threads the Wikidata file is **0.6% slower**
  (95% interval 0.07 to 1.15%).

### Memory

- On one thread, peak memory falls by 17 to 20% when streaming and by 4 to 5% when returning a vector. On more
  threads it is unchanged.

### Writing on one thread

These apply to `Decoder::decode_to` and the command on one thread, when no chunk size is set:

- **Output is written in smaller pieces,** at least one for each stored block, and so for each point where the
  compressor was flushed. A file flushed after every line gives a write for every line, which can be slower than 0.1.0 into
  a pipe or an unbuffered file. Wrap the writer in a `BufWriter`, or set a chunk size (`--chunk-kib 1024` for the
  command) to decode as 0.1.0 did.
- **A damaged file may give some output before its error** where 0.1.0 gave none. The error's text can differ too.

## [0.1.0] - 2026-12-29

The first release: a parallel gzip decoder in safe Rust, as a library and a command.

### Library

- `decompress` for bytes in memory.
- `Decoder::decode_to` writes to any `Write` as it goes, a few chunks of an ordinary file at a time, and
  `Decoder::decode` returns a `Vec<u8>`. Both decode one long member on many threads.
- `Input` holds the compressed file, whole, in memory. There is no `Read` adapter.
- Files of several members are decoded one member after another.
- Every member's CRC-32 and length are checked. Damaged, cut or trailing data is an error.
- Nothing limits the memory that a hostile file can take.

### Command

- `upigz FILE > out` decodes to standard output. `-o`, `-t`, `-p` and `--chunk-kib` are its options.
  It never changes or removes an input. With `-f`, `-o` replaces a file only once the new one is
  complete.

### Where it runs

- Rust 1.80 or later, no `unsafe` code in the crate, one dependency (`crc32fast`).
- `pip install upigz` installs the command, without Python bindings. Its wheels run on any x86-64 or ARM64
  processor, so they lack the speed of a build for your own.
- It is measured on x86-64 with AVX2 and BMI2: build with `RUSTFLAGS="-C target-cpu=native"` for
  that speed. The default build gives the same output, more slowly.
- On one thread, a single-threaded decoder is the better choice.
