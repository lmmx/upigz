# Changelog

What changed for users of upigz: speed and memory, the API and the command, fixes, and where it
runs. The work behind each version is in the repository's journals (`docs/journal/`).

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
