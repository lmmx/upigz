// One complete gzip member, one libdeflate call in a new process.
#define _POSIX_C_SOURCE 200809L
#include "libdeflate.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

static long long now(void) {
    struct timespec t;
    if (clock_gettime(CLOCK_MONOTONIC, &t)) exit(2);
    return t.tv_sec * 1000000000LL + t.tv_nsec;
}

int main(int argc, char **argv) {
    if (argc != 4) return 2;
    FILE *f = fopen(argv[1], "rb");
    if (!f || fseek(f, 0, SEEK_END)) return 2;
    long len = ftell(f);
    if (len < 18 || fseek(f, 0, SEEK_SET)) return 2;
    unsigned char *in = malloc(len);
    if (!in || fread(in, 1, len, f) != (size_t)len || fclose(f)) return 2;
    struct libdeflate_decompressor *d = libdeflate_alloc_decompressor();
    if (!d) return 2;
    size_t used, written;
    size_t n = strtoul(argv[2], NULL, 10);
    int check = !strcmp(argv[3], "check");
    long long start = check ? 0 : now();
    void *out = malloc(n);
    if (!out) return 2;
    enum libdeflate_result rc = libdeflate_gzip_decompress_ex(
        d, in, len, out, n, &used, &written);
    long long elapsed = check ? 0 : now() - start;
    if (rc != LIBDEFLATE_SUCCESS || written != n || used != (size_t)len) return 1;
    if (check) {
        if (fwrite(out, 1, n, stdout) != n || fflush(stdout)) return 2;
    } else {
        fprintf(stderr, "%zu %lld\n", written, elapsed);
    }
    free(out);
    libdeflate_free_decompressor(d);
    free(in);
    return 0;
}
