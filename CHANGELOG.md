# Changelog

What changed for users of upigz: speed and memory, the API and the command, fixes, and where it
runs. The work behind each version is in the repository's journals (`docs/journal/`).

## [0.1.10] - 2027-01-02

The command decodes a long file 1.06 to 1.23 times as fast on 4 threads or more, in about half the memory or less. The command's options, the decoded bytes and the errors are unchanged. The API has two additions.

### Speed and memory

Measured against 0.1.9 on an i9-10900K with 10 cores, on 256 MiB of Wikidata JSON and on the Silesia corpus, each as one gzip member, built for `x86-64-v3` and writing to `/dev/null`:

- **The command reads a file of 4 MiB or more in small pieces as it decodes,** on 3 threads or more, where it read the whole file first. On 20 threads it decodes Wikidata at 10.24 GB/s, from 8.92, and Silesia at 5.28, from 4.30.
  It is 1.06 and 1.10 times as fast on 4 threads, and 1.15 to 1.23 on 10 to 20. This is on Unix. On Windows a file is read as before.
- **It holds less,** because the compressed file is never all in memory. Peak memory is 0.43 to 0.54 of what it was on Wikidata and 0.36 to 0.45 on Silesia. On 1.34 GB of Wikidata with 20 threads it is 38 MiB, from 217, and the speed 13.07 GB/s, from 10.69.
- **A file that isn't in the system's cache** decodes 1.41 and 1.50 times as fast on 10 threads, from that machine's disk.
- **Files of several members** gain only while each member is 4 MiB or longer. After a shorter one, the rest of the file is read whole, as before. The Wikidata dump starts with a member of 22 bytes, so it is one of these. Files made of 64 KiB or 1 MiB members take the same time, and up to 4% more memory.
- **A file of one single block** is a little slower where it is about 7 MB long: about 20 ms more, on a cloud machine with 4 threads. Ordinary gzip files have many blocks.
- **On 1 or 2 threads,** and in `decode` and `decode_to`, nothing changes.

### API

- `Decoder::decode_file_to` decodes the file at a path to a writer, and `Decoder::decode_from_file` does the same from an open `File`. Both read as the command now does.

## [0.1.9] - 2027-01-01

Decoding on 2 threads or more is 1.01 to 1.06 times as fast. The API, the command's options, the decoded bytes, the errors and the memory used are unchanged.

### Speed

Measured against 0.1.8 on an i9-10900K with 10 cores, on 256 MiB of Wikidata JSON and on the Silesia corpus, each as one gzip member and built for `x86-64-v3` unless stated:

- **Repeated text is copied with fewer decisions.** The bytes that come before a repeat are now copied 32 at a time when there are at most 32 of them, however many there are.
- **`Decoder::decode_to`** is 1.03 to 1.06 times as fast. On 20 threads it decodes Wikidata at 11.81 GB/s, from 11.19, Silesia at 5.73, from 5.42, and 1.34 GB of Wikidata at 13.84, from 13.07.
- **`Decoder::decode`** is 1.01 to 1.05 times as fast, and **the command** 1.03 to 1.06.
- **A program that depends on upigz,** in Cargo's ordinary release build, gains 1.03 to 1.04 in `decode_to` and 1.02 to 1.04 in `decode`, on 4 threads or more.
- **On one thread** the times are the same. Files with few repeats, 33 to 40 bytes apart, are level or up to 1% slower.

## [0.1.8] - 2027-01-01

The command decodes a long file 1.12 to 1.32 times as fast on 2 threads or more, and decoding on exactly 2 threads is 1.14 to 1.26 times as fast.
The command's options, the decoded bytes and the errors are unchanged. The API has one addition, `Decoder::open`.

### Speed

Measured against 0.1.7 on an i9-10900K with 10 cores, on 256 MiB of Wikidata JSON and on the Silesia corpus, each as one gzip member and built for `x86-64-v3` unless stated:

- **The command reads a file of 4 MiB or more on its decoding threads,** up to 8 of them, where one thread read it before. On 20 threads it decodes Wikidata at 8.32 GB/s, from 6.36, and Silesia at 4.21, from 3.19,
  writing to `/dev/null`. It is 1.12 to 1.14 times as fast on 4 threads and 1.26 to 1.32 on 10 to 20. This is on Unix. On Windows a file is read as before.
- **On exactly 2 threads,** one now decodes straight to the output while the other works ahead. `Decoder::decode_to` is 1.14 times as fast on Wikidata and 1.22 on Silesia, with 13 to 15% less memory.
  `Decoder::decode` is 1.20 and 1.25 times as fast, and the command 1.22 and 1.25. A program that depends on upigz, in Cargo's ordinary release build, gains 1.19 to 1.26.
- **`decode_to` and the command run one decoding thread fewer** where 20 or more are asked for and they would take every processor, as the default does on such a machine. That leaves one for the thread that writes.
  On 20 threads `decode_to` is 1.05 times as fast on Wikidata, 1.02 on Silesia, and 1.06 on 1.34 GB of Wikidata (13.15 GB/s, from 12.35).
- **On one thread,** and for `decode` on 4 threads or more, the times are within 1%.

### API

- `Decoder::open` reads a file on the decoder's threads, as the command now does. `Input::open` still reads on one.

## [0.1.7] - 2027-01-01

A program that depends on upigz decodes 1.18 to 1.43 times as fast on 4 threads or more, in Cargo's ordinary release build. The command,
built for `x86-64-v3`, is up to 1.10 times as fast on Silesia and 1.02 on Wikidata. Its build for any x86-64 processor, which the wheels hold, wasn't timed.
The API, the command's options, the decoded bytes, the errors and the memory used are unchanged.

### Speed

Measured against 0.1.6 on an i9-10900K with 10 cores, with 4 to 20 threads, on 256 MiB of Wikidata JSON and on the Silesia corpus, each as one gzip member:

- **In a program that depends on upigz,** built with Cargo's default release profile for any x86-64 processor, `Decoder::decode_to` is 1.22 to 1.27 times as fast on Wikidata (9.28 GB/s on
  20 threads, from 7.31) and 1.34 to 1.43 on Silesia (4.66, from 3.27). `Decoder::decode` is 1.18 to 1.20 times as fast on Wikidata and 1.31 to 1.38 on Silesia.
  A crate's own build settings don't reach a program that depends on it, and without them the compiler called a function for every short copy. It no longer does.
- **Built with upigz's own settings,** for `x86-64-v3`, Silesia gains too: `decode_to` and `decode` are 1.04 to 1.14 times as fast, and the command, writing to `/dev/null`, 1.04 to 1.10.
  The search for places to split a file is faster. Wikidata is up to 2% faster.
- **On one thread** the times are the same.

## [0.1.6] - 2027-01-01

Decoding on one thread is 1.17 to 1.27 times as fast, at the same memory, and upigz no longer aborts where there is too little room to start
threads. The API, the command's options and the decoded bytes are unchanged.

### Speed

Measured against 0.1.5 on an i9-10900K with 10 cores, both built for `x86-64-v3`, on 256 MiB of Wikidata JSON and on the Silesia corpus,
each as one gzip member. One table lookup now often gives two literal bytes, or a literal and a match length:

- **`Decoder::decode_to` on one thread** is 1.24 times as fast on Wikidata (1.92 GB/s, from 1.55) and 1.27 on Silesia (1.29, from 1.01).
- **The command on one thread,** writing to `/dev/null`, is 1.21 times as fast on Wikidata (1.79 GB/s, from 1.48) and 1.23 on Silesia (1.13, from 0.91).
- **`Decoder::decode` on one thread** is 1.17 times as fast on Wikidata (1.41 GB/s, from 1.21) and 1.22 on Silesia (1.02, from 0.84).
- **Files of many 64 KiB members,** the size BGZF uses, are 1.07 times as fast on Wikidata and 1.12 on Silesia, on one thread.
- **On 4 to 20 threads** every estimate is within 1% of 0.1.5's time. On 10 threads the runs vary more, and a loss of up to 2.4% in `decode_to` isn't ruled out.
- **Very small members or flushed blocks are slower on one thread,** because the new table costs more to build. On a cloud machine, members of
  4,000 bytes took 1.07 times as long, 1,000 bytes 1.31 and 200 bytes 1.53. From about 16,000 bytes up they are faster.

### Damaged files, and writers

- **A writer may receive slightly more or less output before an error** than from 0.1.5. If the writer also fails just there, the other of the two errors
  may be returned. Whether a file is accepted hasn't changed.

### Fixed

- **Under a limit on address space** (`ulimit -v`), starting threads no longer uses up the room and aborts the process, or fails for want of
  memory where fewer threads would do. On Linux with glibc each thread takes 64 MiB or more of address space, so 20 threads could fail at
  900 MiB. upigz now asks for the room first, and starts as many threads as there is room for, or decodes on the calling thread. An abort is
  still possible if another part of the program takes the room in between.
- **Near a limit on memory,** including one on writable memory only (`ulimit -d`), fewer threads start than in 0.1.5, and a decode can be slower.

## [0.1.5] - 2026-12-31

Decoding on several threads is faster, at the same memory. The API, the command's options, the decoded bytes and the errors are unchanged.

### Speed

Measured against 0.1.4 on an i9-10900K with 10 cores, both built for `x86-64-v3`, on 256 MiB of Wikidata JSON and on the Silesia corpus,
each as one gzip member. These are the second of two runs, whose ratios agree to about 1%. Copying repeated text now takes fewer checks and branches:

- **`Decoder::decode_to`** on Wikidata is 1.14 times as fast on 4 threads (4.3 GB/s, from 3.8), 1.15 on 10 (9.6, from 8.3) and 1.13 on 20
  (10.6, from 9.4). On Silesia it is 1.06, 1.07 and 1.12 times as fast.
- **The command,** writing to `/dev/null`, is 1.11, 1.10 and 1.10 times as fast on Wikidata, and 1.05 to 1.07 on Silesia.
- **`Decoder::decode`** is 1.09 to 1.12 times as fast on Wikidata on 2 to 20 threads, and 1.05 to 1.10 on Silesia.
- **One thread** does the same work as before. On Wikidata the command took 0.6% longer in a first run, just outside the 95% interval, which failed
  that run's no-loss check. The one re-run that the project's rules allow found no difference and passed. Both together give +0.34% [-0.04%, +0.72%].

## [0.1.4] - 2026-12-31

Decoding to a writer needs much less memory on many threads, and is faster on 20. The API, the command's options and the decoded bytes
of a sound file are unchanged.

### Memory

Measured against 0.1.3 on an i9-10900K with 10 cores, both built for `x86-64-v3`, on 256 MiB of Wikidata JSON and on the Silesia corpus,
each as one gzip member. Peak memory includes the compressed file, which is held whole (38 and 65 MiB):

- **`Decoder::decode_to` and the command** on Wikidata peak at 65 MiB on 4 threads (from 80), 59 on 10 (from 69) and 68 on 20 (from 99).
  On Silesia the peak is 16, 12 and 20% lower. One thread is unchanged.
- **A file that decodes as one chunk** is written as it is decoded, not held whole first.
- **A reused `Decoder`** keeps less memory between calls, and gives most of it back when a small file follows a large one.
- **Memory that the system refuses** is now almost always an error, `Error::Io` with `ErrorKind::OutOfMemory`, where 0.1.3 often
  aborted the process. The standard library can still abort when a thread can't start for want of memory.

### Speed

- **On 20 threads,** `decode_to` on Wikidata is 1.22 times as fast (9.4 GB/s, from 7.7) and the command 1.14 times, with 25% less CPU time.
  On Silesia the command is 1% faster, and `decode_to` takes 0.7% longer with 8% less CPU time.
- **On 4 threads,** Wikidata is 1 to 2% faster. **On 1 and 10** the times are the same within 1.5%.
- **`Decoder::decode`** is as fast as before, within 1.5% at every thread count.

### Damaged files, and writers

- **A writer can now receive output before an error where 0.1.3 gave it none,** and on many threads it may be called more often with less each
  time, 128 KiB for example. As before, what was written is valid only once `decode_to` returns `Ok`.
- **The text of `Error::Invalid`** can differ for a damaged file. Whether a file is accepted hasn't changed.

### Known limit

- Where the system allows a process just one thread more than its first, decoding on many threads can fail with "no thread could be
  started". 0.1.3 didn't. Set one thread there.

## [0.1.3] - 2026-12-31

`Decoder::decode`, which returns the whole output as a vector, is much faster on many threads. The API, the command's options and
the decoded bytes are unchanged. `Decoder::decode_to` and the command work as before.

### Speed

Measured against 0.1.2 on an i9-10900K with 10 cores, both built for `x86-64-v3`, on 256 MiB of Wikidata JSON and on the Silesia corpus,
each as one gzip member:

- **`Decoder::decode` on 10 threads** is 2.35 times as fast on Wikidata (7.0 GB/s, from 3.0) and 1.51 times on Silesia. **On 20 threads** it
  is 3.08 times (8.5 GB/s) and 1.87 times. The threads now write straight into the vector, where one thread used to copy everything into it.
- **On one thread** it is 2 to 4% faster.
- **On 2 threads it is slower:** Wikidata takes 15% longer and Silesia 8%. **On 4,** Wikidata is 9% faster and Silesia takes 5% longer.
  0.1.2 ran one thread more than you asked for, and 0.1.3 doesn't: it uses 7 to 11% less CPU time at these counts. If you set 2 threads and
  have a CPU to spare, set 3.
- **The command on 10 threads** took 1.5% longer on Wikidata and 1.3% on Silesia. Its code is the same, and the difference went away in a
  build with aligned branches, so it probably comes from where the compiler placed the code.

Two more, timed only on a 4-CPU cloud machine:

- **Files of many small members,** such as BGZF's, are 1.35 to 1.8 times as fast with `Decoder::decode` on 2 threads or more.
- **Large gzip files joined into one** can be slower with it on 2 to 4 threads: three 64 MiB members took about 20% longer.

### Memory

- `Decoder::decode` on 2 threads or more needs 5 to 13% less peak memory for a file with one member. Large files joined into one can need more:
  10 to 19% in the same cloud test.

### Dependencies

- upigz now uses [`bytemuck`](https://crates.io/crates/bytemuck), which has no dependencies of its own. The minimum Rust version
  is unchanged.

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
