/* High-resolution process CPU time (CLOCK_PROCESS_CPUTIME_ID across all threads) and
 * minor page fault count (RUSAGE_SELF) for exact call-window instrumentation in driver.rs. */
#define _GNU_SOURCE
#include <stdint.h>
#include <sys/resource.h>
#include <time.h>

uint64_t upigz_proc_cpu_ns(void) {
    struct timespec ts;
    if (clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &ts) != 0) return 0;
    return (uint64_t)ts.tv_sec * 1000000000ULL + (uint64_t)ts.tv_nsec;
}

uint64_t upigz_proc_minflt(void) {
    struct rusage ru;
    if (getrusage(RUSAGE_SELF, &ru) != 0) return 0;
    return ru.ru_minflt > 0 ? (uint64_t)ru.ru_minflt : 0;
}
