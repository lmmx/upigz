#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
here=$PWD
out=$PWD/target
mkdir -p "$out"
exec > >(tee "$out/build.log") 2>&1
set -x
export LC_ALL=C
ref=d669270d4873a3ba7db249c6c55794c9358200c3
git cat-file -e "$ref^{commit}" || git fetch origin "$ref"
test "$(git rev-parse "$ref:research/m3a_repaired")" = f5514a396b074a06e1acfd4d7acbabce458b1f3e
test "$(git rev-parse "$ref:research/integration_candidate")" = 8214dcd680ab678a146ca40c05cb01e6cdfd2cc3
test "$(git rev-parse "$ref:research/w5_candidate")" = 2489e911ca014cb21ed9cf23f42ccc74ce19f220
cd "$out"
rm -f build.sha256
rm -rf src bin
mkdir src bin
cd src
git -C "$here/../.." archive "$ref" research/{m3a_repaired,integration_candidate,w5_candidate} .cargo rust-toolchain.toml | tar xf -
while read -r sha dir url; do
    file="$out/$dir.tgz"
    if ! test -s "$file"; then
        curl -fsSL --retry 3 "$url" -o "$file.part"
        mv "$file.part" "$file"
    fi
    echo "$sha  $file" | sha256sum -c -
    mkdir "$dir"
    tar xf "$file" --strip-components=1 -C "$dir"
done < "$here/sources.lock"
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS CFLAGS CXXFLAGS LDFLAGS
g++ --version
cmake --version
nasm -v
rustc -Vv
cmake_build() {
    local dir=$1
    shift
    cmake -S "$dir" -B "$dir/b" -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF \
        -DCMAKE_C_FLAGS=-march=x86-64-v3 "$@"
    cmake --build "$dir/b" -j4
}
cmake_build isa -DISAL_BUILD_IGZIP_CLI=ON -DISAL_BUILD_TESTS=OFF \
    -DISAL_BUILD_PERF_TESTS=OFF -DISAL_BUILD_ISAL_SHIM=OFF
cmake_build def -DLIBDEFLATE_BUILD_SHARED_LIB=OFF
cmake_build ng -DZLIB_ENABLE_TESTS=OFF -DZLIBNG_ENABLE_TESTS=OFF
(cd z && CFLAGS='-O3 -march=x86-64-v3' ./configure --static && make -j4 libz.a)
cp isa/b/programs/igzip def/b/programs/libdeflate-gzip "$out/bin"
ln -s libdeflate-gzip "$out/bin/libdeflate-gunzip"
(cd gnu && CFLAGS='-O3 -march=x86-64-v3' ./configure && make -j4)
make -C pig -j4 CFLAGS='-O3 -march=x86-64-v3 -I../z' LIBS='-lm -lpthread ../z/libz.a' pigz
cp gnu/gzip pig/pigz "$out/bin"
"$here/compile.sh"

cd "$here"
sha256sum build.sh compile.sh child.rs child.toml child.lock native.cpp sources.lock rapid_isal.py target/bin/* > target/build.sha256
