// The C libraries behind the contracts of rust/src/lib.rs. One call per process.
// api-<lib> FILE THREADS fresh|stream check|time   (THREADS is ignored: all of these are serial)
// Build with exactly one of -DUSE_LIBDEFLATE, -DUSE_ZLIB (zlib's API: zlib-ng, zlib-rs), -DUSE_ISAL.
#define _POSIX_C_SOURCE 200809L
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#define OUT_CHUNK (256u << 10)  // the output buffer of a bounded stream
#define IN_MAX (1u << 30)       // zlib and ISA-L count input in 32 bits

static void need(int ok, const char *what) {
    if (!ok) {
        fprintf(stderr, "error: %s\n", what);
        exit(1);
    }
}

static long long now(clockid_t clock) {
    struct timespec t;
    need(!clock_gettime(clock, &t), "clock");
    return t.tv_sec * 1000000000LL + t.tv_nsec;
}

static void put(const unsigned char *p, size_t n) {
    while (n) {
        ssize_t w = write(1, p, n);
        need(w > 0, "write");
        p += w;
        n -= (size_t)w;
    }
}

// Every decoder takes exactly one member, verifies CRC-32 and ISIZE, and fails on anything after it.
#if defined(USE_LIBDEFLATE)
#include "libdeflate.h"
static size_t fresh(const unsigned char *in, size_t len, unsigned char **out, size_t n) {
    struct libdeflate_decompressor *d = libdeflate_alloc_decompressor();
    size_t used, wrote;
    *out = malloc(n + !n);
    need(d && *out, "memory");
    need(libdeflate_gzip_decompress_ex(d, in, len, *out, n, &used, &wrote) == LIBDEFLATE_SUCCESS, "gzip");
    need(used == len, "trailing bytes");
    libdeflate_free_decompressor(d);
    return wrote;
}
static size_t stream(const unsigned char *in, size_t len) {
    (void)in, (void)len;
    need(0, "no streaming API");
    return 0;
}
#elif defined(USE_ZLIB)
#include "zlib.h"
static size_t inflate_all(const unsigned char *in, size_t len, unsigned char *out, size_t cap, int writes) {
    z_stream z;
    memset(&z, 0, sizeof z);
    need(inflateInit2(&z, 16 + 15) == Z_OK, "init");
    size_t left = len, total = 0;
    int rc = Z_OK;
    z.next_in = (unsigned char *)in;
    while (rc != Z_STREAM_END) {
        if (!z.avail_in) {
            z.avail_in = left < IN_MAX ? (unsigned)left : IN_MAX;
            left -= z.avail_in;
        }
        size_t room = writes ? cap : cap - total;
        z.next_out = writes ? out : out + total;
        z.avail_out = room < IN_MAX ? (unsigned)room : IN_MAX;
        unsigned given = z.avail_out;
        rc = inflate(&z, Z_NO_FLUSH);
        need(rc == Z_OK || rc == Z_STREAM_END, "gzip");
        if (writes) put(out, given - z.avail_out);
        total += given - z.avail_out;
    }
    need(!left && !z.avail_in, "trailing bytes");
    need(inflateEnd(&z) == Z_OK, "end");
    return total;
}
#elif defined(USE_ISAL)
#include "igzip_lib.h"
static size_t inflate_all(const unsigned char *in, size_t len, unsigned char *out, size_t cap, int writes) {
    static struct inflate_state s;
    isal_inflate_init(&s);
    s.crc_flag = ISAL_GZIP;
    size_t left = len, total = 0;
    s.next_in = (unsigned char *)in;
    while (s.block_state != ISAL_BLOCK_FINISH) {
        if (!s.avail_in) {
            s.avail_in = left < IN_MAX ? (unsigned)left : IN_MAX;
            left -= s.avail_in;
        }
        size_t room = writes ? cap : cap - total;
        s.next_out = writes ? out : out + total;
        s.avail_out = room < IN_MAX ? (unsigned)room : IN_MAX;
        unsigned given = s.avail_out, had = s.avail_in;
        need(isal_inflate(&s) == ISAL_DECOMP_OK, "gzip");
        if (writes) put(out, given - s.avail_out);
        total += given - s.avail_out;
        need(s.block_state == ISAL_BLOCK_FINISH || given != s.avail_out || had != s.avail_in, "truncated");
    }
    need(!left && !s.avail_in, "trailing bytes");
    return total;
}
#endif

#if !defined(USE_LIBDEFLATE)
static size_t fresh(const unsigned char *in, size_t len, unsigned char **out, size_t n) {
    // (one spare byte: a trailer is only read while there is room for output)
    *out = malloc(n + 1);
    need(*out != NULL, "memory");
    return inflate_all(in, len, *out, n + 1, 0);
}
static size_t stream(const unsigned char *in, size_t len) {
    unsigned char *buf = malloc(OUT_CHUNK);
    need(buf != NULL, "memory");
    size_t n = inflate_all(in, len, buf, OUT_CHUNK, 1);
    free(buf);
    return n;
}
#endif

int main(int argc, char **argv) {
    need(argc == 5, "usage");
    FILE *f = fopen(argv[1], "rb");
    need(f && !fseek(f, 0, SEEK_END), "input");
    long len = ftell(f);
    need(len >= 0 && !fseek(f, 0, SEEK_SET), "input");
    unsigned char *in = malloc((size_t)len + 1), *out = NULL;
    need(in && fread(in, 1, (size_t)len, f) == (size_t)len && !fclose(f), "input");
    int check = !strcmp(argv[4], "check"), streams = !strcmp(argv[3], "stream");
    need(streams || !strcmp(argv[3], "fresh"), "unknown contract");
    size_t n = len < 4 ? 0 : in[len - 4] | in[len - 3] << 8 | in[len - 2] << 16 | (size_t)in[len - 1] << 24;
    long long cpu = now(CLOCK_PROCESS_CPUTIME_ID), start = now(CLOCK_MONOTONIC);
    n = streams ? stream(in, (size_t)len) : fresh(in, (size_t)len, &out, n);
    long long elapsed = now(CLOCK_MONOTONIC) - start;
    cpu = now(CLOCK_PROCESS_CPUTIME_ID) - cpu;
    if (!check) fprintf(stderr, "%zu %lld %lld\n", n, elapsed, cpu);
    else if (!streams) put(out, n);
    free(out);
    free(in);
    return 0;
}
