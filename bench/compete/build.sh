#!/usr/bin/env bash
# Builds every arm of contracts.py from pinned, unmodified sources, for x86-64-v3.
#   build.sh BIN WORK [step...]
# BIN gets the executables. WORK gets sources, tools and objects, and can be thrown away. Steps are
# independent once `fetch` has run: c rapidgzip rust gzfast lean riptide generic.
# Needs Ubuntu 24.04's GCC 13.3, CMake, autotools, nasm, zlib1g-dev, uv, and rustup's Rust 1.99.1.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$1" "$2"
bin=$(cd "$1" && pwd) work=$(cd "$2" && pwd)
shift 2
march=-march=x86-64-v3
cflags="-O2 -DNDEBUG $march"
export LC_ALL=C RUSTUP_TOOLCHAIN=1.99.1
v3="-C target-cpu=x86-64-v3"
src=$work/src out=$work/out
mkdir -p "$src" "$out" "$work/dl"

get() { # url sha256 name
  if [ ! -f "$work/dl/$3" ]; then
    curl -sSfL --retry 3 "$1" -o "$work/dl/$3.part"
    mv "$work/dl/$3.part" "$work/dl/$3"
  fi
  echo "$2  $work/dl/$3" | sha256sum -c --quiet
}
crate() { # name version sha256
  get "https://static.crates.io/crates/$1/$1-$2.crate" "$3" "$1-$2.crate"
  tar -xzf "$work/dl/$1-$2.crate" -C "$src"
}
clone() { # name repository commit
  [ -d "$src/$1" ] || git clone -q "https://github.com/$2" "$src/$1"
  git -C "$src/$1" checkout -q --detach "$3"
  git -C "$src/$1" submodule --quiet update --init --recursive
}

fetch() {
  crate upigz 0.1.0 92b74f88880f281ad63a1283bc1f28c11c0833bd518542daa57a72d29b449c4e
  crate gzippy 1.1.2 40708ad43b21e71234f73741cf462bb0919d3bd54c07a11d495ff5518ec19094
  crate libz-rs-sys-cdylib 0.6.10 f9cfa142e58cb57afc878a20b8d804aa2224e1ee2743724a50bdbedc554d3eda
  get https://ftp.gnu.org/gnu/gzip/gzip-1.15.tar.xz \
    9aa0cc780dec156b8282844833b342ab7cb08c25d2cd9a1869cdd0df31deff48 gzip-1.15.tar.xz
  tar -xJf "$work/dl/gzip-1.15.tar.xz" -C "$src"
  clone libdeflate ebiggers/libdeflate d168ceba9e89e6db03f463dfb0b05e1cf5dd2cf3   # v1.27
  clone isa-l intel/isa-l 7c3479e0a9dac17f448603ec1ad64c7c625f530c                # v2.32.1
  clone zlib-ng zlib-ng/zlib-ng 12731092979c6d07f42da27da673a9f6c7b13586          # 2.3.3
  clone pigz madler/pigz fe4894f57739e3039a2ffc2a2a360d35e19bacbe                 # v2.8
  clone rapidgzip mxmlnkn/rapidgzip c854574a11b6d79481e8d49e124b3e7c58e60490      # v0.17.0
  clone rapidgzip-rust COMBINE-lab/rapidgzip-rust 716e8f86075e76e2523f0d9ea76ce21120bff37e # v0.3.2
  clone gzfast telatin/gzfast 06139d163c1ef06ad7fee79a17fa3205648ad8e6            # v0.4.0
  clone rust-djinn shenniger/rust-djinn 5cf583017433c58c0b0177acca67506752e0e1a3  # no releases
  clone lean-zip kim-em/lean-zip 0ec87527f685364142e677fd0f1793ee2d92cbfc         # see the registration
  clone riptide DarkDS13/riptide e2e38d565d72b3292ab4e5ac9ac2979277ad032d         # no releases
  get https://nim-lang.org/download/nim-2.4.4-linux_x64.tar.xz \
    8b6b8f7c633d2dd90051dbf22ab3b7cbac24a59d33dcf9a6426dceac2ac4ecd2 nim.txz
  tar -xJf "$work/dl/nim.txz" -C "$work"
  get https://github.com/leanprover/lean4/releases/download/v4.38.0-rc2/lean-4.38.0-rc2-linux.tar.zst \
    b812fbdacc61221f732a61f451e5a67a334e271a634272d4fca2f537a2e4f84a lean.tzst
  uv run -q --no-project --with zstandard python -I - "$work/dl/lean.tzst" "$work" <<'PY'
import sys, tarfile, zstandard
with open(sys.argv[1], "rb") as f, zstandard.ZstdDecompressor().stream_reader(f) as r:
    with tarfile.open(fileobj=r, mode="r|") as t:
        t.extractall(sys.argv[2], filter="tar")
PY
}

c() {
  gcc -O2 -Wall -Wextra "$here/launch.c" -o "$bin/launch"
  cmake -S "$src/libdeflate" -B "$out/libdeflate" -DCMAKE_BUILD_TYPE=Release -DCMAKE_C_FLAGS=$march \
    -DLIBDEFLATE_BUILD_SHARED_LIB=OFF -DLIBDEFLATE_USE_SHARED_LIB=OFF
  cmake --build "$out/libdeflate" -j 2
  cp "$out/libdeflate/programs/libdeflate-gzip" "$bin/"
  cmake -S "$src/zlib-ng" -B "$out/zlib-ng" -DCMAKE_BUILD_TYPE=Release -DCMAKE_C_FLAGS=$march \
    -DZLIB_COMPAT=ON -DBUILD_SHARED_LIBS=OFF -DZLIB_ENABLE_TESTS=OFF -DBUILD_TESTING=OFF
  cmake --build "$out/zlib-ng" -j 2
  # (autotools compare timestamps: keep them)
  rm -rf "$out/isa-l" "$out/gzip" "$out/pigz"
  cp -a "$src/isa-l" "$out/isa-l"
  (cd "$out/isa-l" && ./autogen.sh && ./configure --disable-shared CFLAGS="$cflags" && make -j 2 libisal.la)
  # Its autotools build skips the command where help2man is missing, so the one file is compiled here.
  gcc $cflags -DHAVE_THREADS -DVERSION='"2.32.1"' -I"$out/isa-l/include" "$out/isa-l/programs/igzip_cli.c" \
    "$out/isa-l/.libs/libisal.a" -lpthread -o "$bin/igzip"
  cp -a "$src/gzip-1.15" "$out/gzip"
  (cd "$out/gzip" && ./configure CFLAGS="$cflags" && make -j 2 && cp gzip "$bin/")
  # (Ubuntu's zlib 1.3, linked in, so that the binary is the whole program)
  cp -a "$src/pigz" "$out/pigz"
  make -C "$out/pigz" CFLAGS="-O3 -DNDEBUG $march" LIBS="-lm -lpthread -l:libz.a" pigz
  cp "$out/pigz/pigz" "$bin/"
  (cd "$src/libz-rs-sys-cdylib-0.6.10" && CARGO_PROFILE_RELEASE_LTO=fat CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 \
    RUSTFLAGS="$v3" CARGO_TARGET_DIR="$out/zlib-rs" cargo build --release)
  api="gcc $cflags -Wall -Wextra $here/api.c"
  $api -DUSE_LIBDEFLATE -I"$src/libdeflate" "$out/libdeflate/libdeflate.a" -o "$bin/api-libdeflate"
  $api -DUSE_ISAL -I"$out/isa-l/include" "$out/isa-l/.libs/libisal.a" -o "$bin/api-isa-l"
  $api -DUSE_ZLIB -I"$out/zlib-ng" "$out/zlib-ng/libz.a" -o "$bin/api-zlib-ng"
  # (zlib-ng's zlib-compatible header, zlib-rs's code: the same API and layout)
  $api -DUSE_ZLIB -I"$out/zlib-ng" "$out/zlib-rs/release/libz_rs.a" -lm -lpthread -ldl -s -o "$bin/api-zlib-rs"
}

rapidgzip_at() { # directory, compiler flags
  cmake -S "$src/rapidgzip/librapidarchive" -B "$1" -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_C_FLAGS="$2" -DCMAKE_CXX_FLAGS="$2" -DLIBRAPIDARCHIVE_BUILD_TESTS=OFF
  cmake --build "$1" --target rapidgzip -j 2
}
rapidgzip() {
  rapidgzip_at "$out/rapidgzip" $march
  cp "$out/rapidgzip/src/tools/rapidgzip" "$bin/"
  # The API driver takes the command's own flags and libraries.
  flags=$out/rapidgzip/src/tools/CMakeFiles/rapidgzip.dir/flags.make
  value() { sed -n "s/^$1 = //p" "$flags"; }
  cd "$out/rapidgzip/src/tools"
  # shellcheck disable=SC2046
  g++ $(value CXX_DEFINES) $(value CXX_INCLUDES) $(value CXX_FLAGS) "$here/api-rapidgzip.cpp" -o "$bin/api-rapidgzip" \
    ../librpmalloc.a ../libzlibstatic.a ../../_deps/isal_project-build/libisal.a ../liblibsais.a
}

rust() {
  export RUSTFLAGS="$v3"
  # rust-djinn's macro refuses to compile because its committed proof report is older than its current
  # `cargo djinn`. The gate is turned off; its code is unchanged, and we did not re-run its proofs.
  export DJINN_GATE=off
  for p in upigz:upigz-0.1.0 gzippy:gzippy-1.1.2 rapidgzip-rust:rapidgzip-rust rust-djinn:rust-djinn/example/gzip; do
    (cd "$src/${p#*:}" && CARGO_TARGET_DIR="$out/${p%%:*}" cargo build --release --locked -j 2)
  done
  cp "$out/upigz/release/upigz" "$out/gzippy/release/gzippy" "$out/rapidgzip-rust/release/rapidgzip-rust" "$bin/"
  cp "$out/rust-djinn/release/gzip" "$bin/rust-djinn"
  CARGO_TARGET_DIR="$out/api" cargo build --release --locked -j 2 --manifest-path "$here/rust/Cargo.toml" --bins
  for f in upigz gzippy rapidgzip-rust zune-inflate rust-djinn; do cp "$out/api/release/api-$f" "$bin/"; done
}

gzfast() { # its own release task, plus -march
  (cd "$src/gzfast" && PATH="$work/nim-2.4.4/bin:$PATH" nim c -d:release --opt:speed -d:lto -d:strip \
    -d:NimblePkgVersion=0.4.0 --passC:$march --hints:off --nimcache:"$out/gzfast" -o:"$bin/gzfast" src/gzfast_cli.nim)
}

lean() { # checks lean-zip's proofs as it builds them: about seven minutes
  mkdir -p "$out/lean"
  cp "$here"/lean/* "$out/lean/"
  ln -sfn "$src/lean-zip" "$out/lean-zip"
  (cd "$out/lean" && PATH="$work/lean-4.38.0-rc2-linux/bin:$PATH" lake build)
  cp "$out/lean/.lake/build/bin/lean-zip-cat" "$bin/"
}

riptide() {
  cmake -S "$src/riptide" -B "$out/riptide" -DCMAKE_BUILD_TYPE=Release -DRIPTIDE_BUILD_TESTS=OFF -DCMAKE_CXX_FLAGS=$march
  cmake --build "$out/riptide" -j 2
  cp "$out/riptide/riptide" "$bin/"
}

generic() { # the build-choice check: two rivals that pick their kernels at run time, as they ship
  rapidgzip_at "$out/rapidgzip-generic" ""
  cp "$out/rapidgzip-generic/src/tools/rapidgzip" "$bin/rapidgzip-generic"
  (cd "$src/gzippy-1.1.2" && CARGO_TARGET_DIR="$out/gzippy-generic" cargo build --release --locked -j 2)
  cp "$out/gzippy-generic/release/gzippy" "$bin/gzippy-generic"
}

for step in "${@:-fetch}"; do "$step"; done
