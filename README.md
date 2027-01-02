# upigz

[![crates.io](https://img.shields.io/crates/v/upigz.svg)](https://crates.io/crates/upigz)
[![docs.rs](https://img.shields.io/docsrs/upigz)](https://docs.rs/upigz)
[![Documentation](https://img.shields.io/badge/docs-lmmx.github.io%2Fupigz-blue)](https://lmmx.github.io/upigz/)
[![MIT](https://img.shields.io/badge/licence-MIT-green)](https://github.com/lmmx/upigz/blob/master/LICENSE)

μpigz: parallel gzip decompression in safe Rust, as a library and a command.

It is built for the file that is hardest to decode in parallel: one long gzip member, such as the
157 GB one that is nearly all of the Wikidata JSON dump. Nothing in the format says where a second thread could
start. upigz finds likely starts itself, decodes from all of them at once, and keeps a piece only if
the one before it ends exactly where it began. A wrong guess can cost time, but never correctness,
and every member's CRC-32 and length are checked.

## Command

```sh
pip install upigz                                      # the command, already built
RUSTFLAGS="-C target-cpu=native" cargo install upigz   # built for your own CPU: faster

upigz file.json.gz > file.json     # on every CPU
upigz -p 8 -o file.json file.json.gz
upigz -t file.json.gz              # check it, write nothing
```

It never changes or removes the input. `upigz --help` lists the options.

## Library

```sh
cargo add upigz
```

```rust
use upigz::{Decoder, Input};

fn main() -> Result<(), upigz::Error> {
    // In memory
    let gz = std::fs::read("small.json.gz")?;
    let bytes = upigz::decompress(&gz)?;
    println!("{} bytes", bytes.len());

    // To a writer, as it goes
    let input = Input::open("big.json.gz")?;
    Decoder::new().threads(8).decode_to(&input, std::io::stdout())?;
    Ok(())
}
```

The API is documented on [docs.rs](https://docs.rs/upigz).

## Speed

Streaming one long member on a 10-core i9-10900K (built for `x86-64-v3`, the compressed file already
in memory), in GB of output a second:

| file | 10 threads | 20 threads |
|---|---|---|
| Wikidata JSON, 256 MiB | 8.61 | 8.16 |
| Wikidata JSON, 64 MiB | 7.48 | 7.03 |
| source code, 32 MiB | 4.55 | 4.32 |
| binaries, 32 MiB | 2.80 | 2.99 |
| documents | 3.09 | 3.01 |

They are from [a registered run](https://github.com/lmmx/upigz/blob/master/docs/journal/2026-12-28-i9-m3a-repaired-result.md)
of the research decoder this crate was made from. The
[research journal](https://lmmx.github.io/upigz/journal/experiments/) has the full results.
[Release benchmarks](https://lmmx.github.io/upigz/benchmarks/) track the published crate
separately against single-threaded libdeflate.

- **These are files of one member,** which take 256 KiB chunks. A file of several takes 1 MiB chunks,
  which ran at 6.62 and 6.25 GB/s on the first file. The Wikidata dump is one: a 22-byte member comes
  before the long one.
- **Build for your CPU,** as above. The default x86-64 build gives the same output, more slowly, and
  there is no choice of kernel at run time.
- **They are for streaming.** Returning a vector is slower on many threads, because one thread fills it: 3.00
  GB/s on 10 threads and 2.75 on 20 for the first file, in
  [0.1.1's own run](https://github.com/lmmx/upigz/blob/master/docs/journal/2026-12-30-i9-qual-0.1.1/result.md).
- **One thread has its own route** from 0.1.1, which decodes straight to the output. On the first file it streams
  at 1.54 GB/s, against 1.03 for 0.1.0, and returns a vector at 1.18, against 1.04.

## Limits

- `decode` and `decode_to` hold the compressed file in memory, whole. On Unix with 3 threads or more, the
  command and `decode_file_to` read a file of 4 MiB or more in small pieces instead. After a member
  shorter than 4 MiB they read the rest whole, so the Wikidata dump, which starts with one of 22 bytes,
  still needs 157 GB. There is no `Read` adapter yet.
- Nothing limits the memory that a hostile file can take. A writer that stops at a limit doesn't help,
  because a file can be made to decode as one piece. Limit the process instead.
- A file of many small members (BGZF, for one) is decoded correctly, but on one member at a time, so
  more threads don't help it.
- Bytes after the last member are an error, zero padding included. gzip ignores them with a warning.
- It only decompresses.

## The repository

The crate is `src/` and `tests/`. The research it came from is in the
[repository](https://github.com/lmmx/upigz) and not in the published crate: `harness/` is the first
prototype and its comparison with other decoders, `docs/journal/` the record of every experiment,
unsuccessful ones included, and `runs/` their data. `docs/team/` describes the agent team that works
on upigz, which it shares with [mibz2](https://github.com/lmmx/mibz2), a parallel bzip2 decoder.

## Licence

MIT: see [LICENSE](https://github.com/lmmx/upigz/blob/master/LICENSE).
