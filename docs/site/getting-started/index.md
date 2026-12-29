---
description: "Installing upigz, decoding a gzip file from the command line or from Rust, and what it doesn't do yet."
---

# Getting started

## Install the command

The command, already built for Linux, macOS and Windows, from PyPI:

```sh
pip install upigz
```

It has no Python bindings. For the library, or a faster command, you need Rust 1.80 or later:

```sh
RUSTFLAGS="-C target-cpu=native" cargo install upigz
```

The flag builds for your own CPU. Without it the output is the same, but on x86-64 the decode is
slower.

## Decode a file

```sh
upigz file.json.gz > file.json
upigz -p 8 -o file.json file.json.gz
upigz -t file.json.gz
```

The first uses every CPU, the second 8 threads. The third checks the file and writes nothing. upigz
never changes or removes its input. It checks each member's CRC-32 and length, and exits with status
1 if the file is damaged, cut short or followed by something else. What it had already written by
then stays written, except to a file named with `-o`: that is only there once it is complete.

## Use it from Rust

```sh
cargo add upigz
```

```rust
use upigz::{Decoder, Input};

let bytes = upigz::decompress(&gz)?;

let input = Input::open("big.json.gz")?;
Decoder::new().threads(8).decode_to(&input, std::io::stdout())?;
```

`decompress` returns the whole output. `decode_to` writes it as it goes, holding a few chunks of an
ordinary file at a time. Neither limits the memory that a hostile file can take. The API is documented on [docs.rs](https://docs.rs/upigz).

## Not yet

- A `Read` adapter: the compressed file is held in memory, whole.
- Many members at once. A file of small members (BGZF, for one) is decoded correctly, one member
  after another.
- Zero padding after the last member, which gzip ignores with a warning: here it is an error.
- A choice of kernel at run time.

## Build it from source

```sh
git clone https://github.com/lmmx/upigz
cd upigz
cargo build --release
```

Inside the repository the build targets `x86-64-v3`, that is AVX2 and BMI2 (`.cargo/config.toml`).

`harness/` is the research prototype that the early journals and the research-host benchmarks used,
with its comparison arms. It isn't published. It needs ISA-L's development files (`libisal-dev` on
Debian and Ubuntu):

```sh
just spectest 50
```

This builds 50 random DEFLATE streams and checks, at every block start, that decoding without the
history and then filling it in gives exactly the sequential decoder's output. CI runs it on every
push.
