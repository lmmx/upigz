/* Supplemental resource counters for the release caller. Its only two
 * minflt reads bracket the decode, in a single-call process. */
#include <stdio.h>
#define upigz_proc_minflt unused_minflt
#include "proc_metrics.c"
#undef upigz_proc_minflt

static long long micros(struct timeval t) {
    return (long long)t.tv_sec * 1000000 + t.tv_usec;
}

uint64_t upigz_proc_minflt(void) {
    static int armed;
    static struct rusage start;
    struct rusage now;
    if (getrusage(RUSAGE_SELF, &now) != 0) return 0;
    if (!armed) {
        start = now;
        armed = 1;
    } else {
        fprintf(stderr, "usage_us %lld %lld\n",
                micros(now.ru_utime) - micros(start.ru_utime),
                micros(now.ru_stime) - micros(start.ru_stime));
    }
    return now.ru_minflt;
}
