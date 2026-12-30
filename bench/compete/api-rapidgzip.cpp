// C++ rapidgzip's own reader behind the contracts of rust/src/lib.rs, set up as its command does for
// a plain decompression with --verify: no index kept, CRC-32 checked, automatic backend.
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <ctime>
#include <exception>
#include <fstream>
#include <iterator>
#include <memory>
#include <stdexcept>
#include <string>
#include <vector>

#include <filereader/BufferView.hpp>
#include <rapidgzip/ParallelGzipReader.hpp>

static long long now(clockid_t clock) {
    timespec t{};
    clock_gettime(clock, &t);
    return t.tv_sec * 1000000000LL + t.tv_nsec;
}

int main(int argc, char** argv) try {
    if (argc != 5) return 2;
    std::ifstream f(argv[1], std::ios::binary | std::ios::ate);
    std::vector<unsigned char> in(static_cast<size_t>(f.tellg()));
    f.seekg(0).read(reinterpret_cast<char*>(in.data()), static_cast<std::streamsize>(in.size()));
    if (!f) return 2;
    const size_t threads = std::stoul(argv[2]);
    const bool streams = !std::strcmp(argv[3], "stream"), check = !std::strcmp(argv[4], "check");
    // Its buffer read stops at the size asked for, before the trailer. Asking for one byte more makes
    // it go on to check it, and any other count than the trailer's is this caller's error to raise.
    size_t size = 0;
    for (size_t i = 0; i < 4 && in.size() >= 4; ++i) size |= size_t{in[in.size() - 4 + i]} << 8 * i;

    const auto cpu = now(CLOCK_PROCESS_CPUTIME_ID), start = now(CLOCK_MONOTONIC);
    std::unique_ptr<char, decltype(&std::free)> out{nullptr, &std::free};
    size_t n = 0;
    {
        rapidgzip::ParallelGzipReader<> reader(
            std::make_unique<rapidgzip::BufferViewFileReader>(in), threads);
        reader.setCRC32Enabled(true);
        reader.setKeepIndex(false);
        if (streams) {
            n = reader.read(1);
        } else {
            out.reset(static_cast<char*>(std::malloc(size + 1)));
            if (!out) return 2;
            n = reader.read(out.get(), size + 1);
            if (n != size) throw std::runtime_error("the output is not the trailer's length");
        }
    }
    const auto elapsed = now(CLOCK_MONOTONIC) - start, used = now(CLOCK_PROCESS_CPUTIME_ID) - cpu;
    if (!check) std::fprintf(stderr, "%zu %lld %lld\n", n, elapsed, used);
    else if (!streams && std::fwrite(out.get(), 1, n, stdout) != n) return 2;
    return std::fflush(stdout) ? 2 : 0;
} catch (const std::exception& e) {
    std::fprintf(stderr, "error: %s\n", e.what());
    return 1;
}
