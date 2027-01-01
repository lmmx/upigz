/* Diagnostic only. Same interface and call positions as the published
 * qualification counter. Retain the snapshots for printing at exit. */
#define upigz_proc_minflt original_minflt
#include "../../bench/qual_0_1_4_v2/proc_metrics.c"
#undef upigz_proc_minflt
#include <stdio.h>
#include <stdlib.h>

static struct rusage snapshots[2];
static int count;

uint64_t upigz_proc_minflt(void) {
    if (count >= 2) abort();
    struct rusage *r = &snapshots[count++];
    if (getrusage(RUSAGE_SELF, r) != 0) abort();
    return r->ru_minflt > 0 ? (uint64_t)r->ru_minflt : 0;
}

static long long us(struct timeval t) {
    return t.tv_sec * 1000000LL + t.tv_usec;
}

__attribute__((destructor)) static void report(void) {
    if (count != 2) abort();
    struct rusage *a = &snapshots[0], *b = &snapshots[1];
    fprintf(stderr, "split %lld %lld %ld %ld %ld\n",
            us(b->ru_utime) - us(a->ru_utime), us(b->ru_stime) - us(a->ru_stime),
            b->ru_nvcsw - a->ru_nvcsw, b->ru_nivcsw - a->ru_nivcsw,
            b->ru_minflt - a->ru_minflt);
}
