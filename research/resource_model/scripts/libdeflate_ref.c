/* Minimal reference harness for system libdeflate (dlopen libdeflate.so.0) and zlib.
 * Usage: libdeflate_ref <libdeflate|zlib> <fresh|stream> <gz_path>
 * Prints: "<decoded_bytes> <wall_ns> <cpu_ns>" to stderr.
 */
#define _POSIX_C_SOURCE 200809L
#include <dlfcn.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <zlib.h>

typedef struct libdeflate_decompressor libdeflate_decompressor;
typedef libdeflate_decompressor *(*alloc_fn)(void);
typedef void (*free_fn)(libdeflate_decompressor *);
typedef int (*decomp_fn)(libdeflate_decompressor *, const void *, size_t, void *, size_t, size_t *);

static uint64_t mono_ns(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (uint64_t)ts.tv_sec * 1000000000ULL + (uint64_t)ts.tv_nsec;
}

static uint64_t cpu_ns(void) {
    struct timespec ts;
    clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &ts);
    return (uint64_t)ts.tv_sec * 1000000000ULL + (uint64_t)ts.tv_nsec;
}

static uint8_t *read_all(const char *path, size_t *out_len) {
    FILE *f = fopen(path, "rb");
    if (!f) { perror("fopen"); exit(1); }
    fseek(f, 0, SEEK_END);
    long sz = ftell(f);
    fseek(f, 0, SEEK_SET);
    uint8_t *buf = malloc((size_t)sz);
    if (!buf || fread(buf, 1, (size_t)sz, f) != (size_t)sz) { perror("fread"); exit(1); }
    fclose(f);
    *out_len = (size_t)sz;
    return buf;
}

int main(int argc, char **argv) {
    if (argc != 4) {
        fprintf(stderr, "usage: %s libdeflate|zlib fresh|stream FILE\n", argv[0]);
        return 2;
    }
    const char *lib = argv[1];
    const char *contract = argv[2];
    size_t gz_len = 0;
    uint8_t *gz = read_all(argv[3], &gz_len);
    if (gz_len < 18) return 1;
    uint32_t isize = 0;
    memcpy(&isize, gz + gz_len - 4, 4);

    if (strcmp(lib, "libdeflate") == 0) {
        void *dl = dlopen("libdeflate.so.0", RTLD_NOW);
        if (!dl) { fprintf(stderr, "dlopen: %s\n", dlerror()); return 1; }
        alloc_fn alloc_d = (alloc_fn)dlsym(dl, "libdeflate_alloc_decompressor");
        free_fn free_d = (free_fn)dlsym(dl, "libdeflate_free_decompressor");
        decomp_fn decomp = (decomp_fn)dlsym(dl, "libdeflate_gzip_decompress");
        libdeflate_decompressor *d = alloc_d();
        uint64_t c0 = cpu_ns(), t0 = mono_ns();
        uint8_t *out = malloc((size_t)isize);
        size_t actual = 0;
        int rc = decomp(d, gz, gz_len, out, (size_t)isize, &actual);
        uint64_t t1 = mono_ns(), c1 = cpu_ns();
        if (rc != 0 || actual != isize) { fprintf(stderr, "libdeflate err rc=%d\n", rc); return 1; }
        fprintf(stderr, "%zu %llu %llu\n", actual, (unsigned long long)(t1 - t0), (unsigned long long)(c1 - c0));
        free(out);
        free_d(d);
        dlclose(dl);
    } else if (strcmp(lib, "zlib") == 0) {
        uint64_t c0 = cpu_ns(), t0 = mono_ns();
        z_stream strm;
        memset(&strm, 0, sizeof(strm));
        if (inflateInit2(&strm, 16 + MAX_WBITS) != Z_OK) return 1;
        strm.next_in = gz;
        strm.avail_in = (uInt)gz_len;
        size_t total = 0;
        if (strcmp(contract, "fresh") == 0) {
            uint8_t *out = malloc((size_t)isize);
            strm.next_out = out;
            strm.avail_out = isize;
            int rc = inflate(&strm, Z_FINISH);
            total = strm.total_out;
            inflateEnd(&strm);
            uint64_t t1 = mono_ns(), c1 = cpu_ns();
            if (rc != Z_STREAM_END) { fprintf(stderr, "zlib err %d\n", rc); return 1; }
            fprintf(stderr, "%zu %llu %llu\n", total, (unsigned long long)(t1 - t0), (unsigned long long)(c1 - c0));
            free(out);
        } else {
            static uint8_t buf[256 * 1024];
            int rc = Z_OK;
            while (rc == Z_OK) {
                strm.next_out = buf;
                strm.avail_out = sizeof(buf);
                rc = inflate(&strm, Z_NO_FLUSH);
                total += sizeof(buf) - strm.avail_out;
            }
            inflateEnd(&strm);
            uint64_t t1 = mono_ns(), c1 = cpu_ns();
            if (rc != Z_STREAM_END) { fprintf(stderr, "zlib err %d\n", rc); return 1; }
            fprintf(stderr, "%zu %llu %llu\n", total, (unsigned long long)(t1 - t0), (unsigned long long)(c1 - c0));
        }
    }
    free(gz);
    return 0;
}
