// Untimed independent oracle for RFC 1951 block boundaries and lengths.
// Z_BLOCK returns after the gzip header and each block, including the final one.
#include <limits.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <zlib.h>

int main(int argc, char **argv) {
    if (argc != 2) return 2;
    FILE *f = fopen(argv[1], "rb");
    if (!f || fseek(f, 0, SEEK_END)) return 3;
    long n = ftell(f);
    if (n < 18 || n > INT_MAX) return 3;
    rewind(f);
    unsigned char *data = malloc(n);
    if (!data || fread(data, 1, n, f) != (size_t)n) return 3;
    fclose(f);
    unsigned char buf[65536];
    z_stream s = {0};
    if (inflateInit2(&s, 16 + MAX_WBITS) != Z_OK) return 4;
    s.next_in = data;
    s.avail_in = n;
    unsigned long first = 0, total = 0;
    int rc, last = 0;
    do {
        s.next_out = buf;
        s.avail_out = sizeof(buf);
        rc = inflate(&s, Z_BLOCK);
        if (rc != Z_OK && rc != Z_STREAM_END) return 5;
        if (!(s.data_type & 128)) continue;
        unsigned long bit = s.total_in * 8 - (s.data_type & 63);
        if (first) {
            if (last || first / 8 + 1 >= (unsigned long)n || first >= bit) return 6;
            unsigned h = (data[first / 8] | (data[first / 8 + 1] << 8)) >> (first % 8);
            last = h & 1;
            printf("%lu %lu %lu %lu %u\n", first, bit, total, s.total_out, (h >> 1) & 3);
        }
        first = bit;
        total = s.total_out;
    } while (rc != Z_STREAM_END);
    int valid = last && !s.avail_in && total == s.total_out;
    inflateEnd(&s);
    free(data);
    if (!valid) fputs("Only complete single-member inputs are supported\n", stderr);
    return valid ? 0 : 7;
}
