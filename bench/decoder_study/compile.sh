#!/usr/bin/env bash
set -euxo pipefail
cd "$(dirname "$0")"
here=$PWD
out=$PWD/target
cd "$out/src"
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
r=rapid/src
(cd rapid && python3 "$here/rapid_isal.py")
flags=(-std=c++20 -O3 -march=x86-64-v3 -DNDEBUG -pthread -DLIBRAPIDARCHIVE_WITH_ISAL
       -DLIBRAPIDARCHIVE_WITH_ZLIB -I$r -I$r/external -I$r/external/cxxopts/include
       -I$r/external/libsais/include -I$r/external/isa-l/include -Iz -Idef -Ing/b -Ing)
g++ "${flags[@]}" "$r/tools/rapidgzip.cpp" rapid/private.a z/libz.a -o "$out/bin/rapidgzip"
mkdir -p bench/physical_m3a/child/src
cp "$here/child.toml" bench/physical_m3a/child/Cargo.toml
cp "$here/child.lock" bench/physical_m3a/child/Cargo.lock
cp "$here/child.rs" bench/physical_m3a/child/src/main.rs
cargo build --release --locked --manifest-path bench/physical_m3a/child/Cargo.toml
cp bench/physical_m3a/child/target/release/child "$out/bin/upigz-study"
g++ -std=c++20 -O3 -march=x86-64-v3 -DNDEBUG -Iisa/include -Iz -Idef -Ing/b -Ing     "$here/native.cpp" isa/b/libisal.a z/libz.a ng/b/libz-ng.a def/b/libdeflate.a -o "$out/bin/serial"
g++ "${flags[@]}" -DRAPID "$here/native.cpp" rapid/private.a z/libz.a -o "$out/bin/parallel"
