// Same protocol as child.rs. Build twice to isolate rapidgzip's private ISA-L
// ABI.
#include <chrono>
#include <cstdio>
#include <cstring>
#include <fstream>
#include <iostream>
#include <memory>
#include <stdexcept>
#include <sys/resource.h>
#include <vector>
#ifdef RAPID
#include <filereader/BufferView.hpp>
#include <rapidgzip/rapidgzip.hpp>
#else
#include <igzip_lib.h>
#include <libdeflate.h>
#define ZLIB_CONST
#include <zlib.h>
#undef Z_NULL
#include <zlib-ng.h>
#endif

using Clock = std::chrono::steady_clock;
using BytePtr = std::unique_ptr<unsigned char[]>;
using namespace std;
static void check(bool ok, const char *why) {
  if (!ok)
    throw runtime_error(why);
}
static long cpu() {
  rusage r{};
  check(getrusage(RUSAGE_SELF, &r) == 0, "getrusage");
  return (r.ru_utime.tv_sec + r.ru_stime.tv_sec) * 1000000 +
         r.ru_utime.tv_usec + r.ru_stime.tv_usec;
}
static long elapsed(Clock::time_point t) {
  return chrono::duration_cast<chrono::nanoseconds>(Clock::now() - t).count();
}
static void emit(const void *p, size_t n) {
  check(fwrite(p, 1, n, stdout) == n, "output");
}

int main(int argc, char **argv) try {
  check(argc == 7, "arguments");
  const string name = argv[1], mode = argv[2];
  const auto threads = stoul(argv[3]), chunk = stoul(argv[4]) * 1024,
             raw = stoul(argv[6]);
  const bool fresh = mode == "fresh";
  check(fresh || mode == "stream" || mode == "reuse", "mode");
  ifstream file(argv[5], ios::binary | ios::ate);
  const size_t size = file.tellg();
  check(size > 0 && size < UINT32_MAX && raw > 0 && raw < UINT32_MAX, "size");
  vector<unsigned char> data(size);
  check(bool(file.seekg(0).read(reinterpret_cast<char *>(data.data()), size)),
        "input");
  BytePtr scratch, output;
  auto decode = [&](bool copy) {
    size_t total = 0;
    auto consume = [&](const void *p, size_t n) {
      check(n <= raw - total, "excess output");
      if (copy)
        emit(p, n);
      total += n;
    };
    if (fresh)
      output.reset(new unsigned char[raw + 1]);
#ifdef RAPID
    check(name == "rapidgzip" && threads && chunk, "rapidgzip arguments");
    using namespace rapidgzip;
    ParallelGzipReader<> reader(make_unique<BufferViewFileReader>(data),
                                threads, chunk);
    reader.setCRC32Enabled(true);
    reader.setKeepIndex(false);
    if (fresh) {
      total = reader.read(reinterpret_cast<char *>(output.get()), raw + 1);
    } else {
      // A nonempty callback forces actual decoding even when the sink counts.
      auto n = reader.read([&](const auto &block, size_t offset,
                               size_t length) {
        for (auto it = deflate::DecodedData::Iterator(*block, offset, length);
             it; ++it) {
          const auto &[p, len] = *it;
          consume(p, len);
        }
      });
      check(n == total, "reader count");
    }
    check(reader.eof(), "missing EOF");
#else
    check(threads == 1 && chunk == 0, "serial arguments");
    constexpr size_t buf = 1024 * 1024;
    if (!fresh && !scratch)
      scratch.reset(new unsigned char[buf]);
    auto *dst = fresh ? output.get() : scratch.get();
    const unsigned cap = fresh ? raw + 1 : buf;
    if (name == "libdeflate") {
      check(fresh, "libdeflate requires contiguous output");
      auto *d = libdeflate_alloc_decompressor();
      check(d, "allocation");
      size_t used = 0;
      const auto result = libdeflate_gzip_decompress_ex(
          d, data.data(), size, dst, cap, &used, &total);
      libdeflate_free_decompressor(d);
      check(result == LIBDEFLATE_SUCCESS && used == size, "libdeflate gzip");
    } else if (name == "isal") {
      inflate_state s;
      isal_inflate_init(&s);
      s.crc_flag = ISAL_GZIP;
      s.next_in = data.data();
      s.avail_in = size;
      do {
        s.next_out = dst;
        s.avail_out = cap;
        int rc = fresh ? isal_inflate_stateless(&s) : isal_inflate(&s);
        check(rc == ISAL_DECOMP_OK, "ISA-L gzip");
        consume(dst, cap - s.avail_out);
        if (s.block_state == ISAL_BLOCK_FINISH)
          break;
        check(!fresh && s.avail_out == 0, "ISA-L unfinished");
      } while (true);
      check(s.avail_in == 0 && s.total_out == total, "ISA-L length");
    } else {
      auto inflate_member = [&](auto &s, auto step, auto end) {
        s.next_in = data.data();
        s.avail_in = size;
        int rc;
        do {
          s.next_out = dst;
          s.avail_out = cap;
          rc = step(&s, Z_NO_FLUSH);
          consume(dst, cap - s.avail_out);
        } while (!fresh && rc == Z_OK && !s.avail_out);
        check(end(&s) == Z_OK && rc == Z_STREAM_END && !s.avail_in,
              "zlib gzip");
      };
      if (name == "zlib") {
        z_stream s{};
        check(inflateInit2(&s, 31) == Z_OK, "init");
        inflate_member(s, inflate, inflateEnd);
      } else {
        check(name == "zlib-ng", "decoder");
        zng_stream s{};
        check(zng_inflateInit2(&s, 31) == Z_OK, "init");
        inflate_member(s, zng_inflate, zng_inflateEnd);
      }
    }
#endif
    check(total == raw, "output length");
  };
  if (mode == "reuse")
    decode(false);
  auto before = cpu();
  auto t = Clock::now();
  decode(false);
  auto ns = elapsed(t), used = cpu() - before;
  long release = 0;
  if (fresh) {
    emit(output.get(), raw);
    t = Clock::now();
    output.reset();
    release = elapsed(t);
  } else
    decode(true);
  check(fflush(stdout) == 0, "flush");
  cerr << "{\"ns\":" << ns << ",\"cpu_us\":" << used
       << ",\"release_ns\":" << release << ",\"chunks\":0,\"bytes\":" << raw
       << "}\n";
} catch (const exception &e) {
  cerr << "decode failed: " << e.what() << "\n";
  return 2;
}
