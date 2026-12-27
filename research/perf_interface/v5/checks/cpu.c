/* Local clock diagnostic only. No decoder, traffic or price input. */
#define _GNU_SOURCE
#include <inttypes.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>
#include <time.h>

struct lane {
    uint64_t loops, result, wall, cpu;
    int64_t usage;
};

static uint64_t now_ns(clockid_t which) {
    struct timespec t;
    if (clock_gettime(which, &t)) abort();
    return (uint64_t)t.tv_sec * 1000000000 + t.tv_nsec;
}

static int64_t usage_us(int which, long *switches) {
    struct rusage r;
    if (getrusage(which, &r)) abort();
    if (switches) *switches = r.ru_nivcsw;
    return (r.ru_utime.tv_sec + r.ru_stime.tv_sec) * INT64_C(1000000)
         + r.ru_utime.tv_usec + r.ru_stime.tv_usec;
}

static void *work(void *p) {
    struct lane *l = p;
    uint64_t value = 1;
    uint64_t start = now_ns(CLOCK_MONOTONIC);
    int64_t before = usage_us(RUSAGE_THREAD, NULL);
    uint64_t cpu = now_ns(CLOCK_THREAD_CPUTIME_ID);
    for (uint64_t i = 0; i < l->loops; i++) {
        __asm__ volatile(".rept 4\n\timulq $3, %0\n\t.endr" : "+r"(value) : : "cc");
    }
    l->cpu = now_ns(CLOCK_THREAD_CPUTIME_ID) - cpu;
    l->usage = usage_us(RUSAGE_THREAD, NULL) - before;
    l->wall = now_ns(CLOCK_MONOTONIC) - start;
    l->result = value;
    return NULL;
}

int main(int argc, char **argv) {
    if (argc != 3) return 2;
    unsigned caller = !strcmp(argv[1], "caller");
    unsigned single = !strcmp(argv[1], "one");
    unsigned twice = !strcmp(argv[1], "twice");
    if (!(caller || single || twice || !strcmp(argv[1], "four"))) return 2;
    unsigned lanes = caller || single ? 1 : 4;
    unsigned phases = twice ? 2 : 1;
    uint64_t n = strtoull(argv[2], NULL, 10);
    if (n < 65536 || n > 16777216 || (n & (n - 1))) return 2;
    struct lane l[8] = {0};
    for (unsigned j = 0; j < lanes * phases; j++) l[j].loops = n / phases;

    long a, b;
    int64_t before = usage_us(RUSAGE_SELF, &a);
    uint64_t process = now_ns(CLOCK_PROCESS_CPUTIME_ID);
    uint64_t start = now_ns(CLOCK_MONOTONIC);
    if (caller) {
        work(l);
    } else {
        for (unsigned i = 0; i < phases; i++) {
            pthread_t threads[4];
            for (unsigned j = 0; j < lanes; j++) {
                if (pthread_create(&threads[j], NULL, work, l + i * lanes + j)) abort();
            }
            for (unsigned j = 0; j < lanes; j++) {
                if (pthread_join(threads[j], NULL)) abort();
            }
        }
    }
    uint64_t wall = now_ns(CLOCK_MONOTONIC) - start;
    process = now_ns(CLOCK_PROCESS_CPUTIME_ID) - process;
    int64_t self = usage_us(RUSAGE_SELF, &b) - before;
    int64_t usage = 0;
    uint64_t local = 0, elapsed = 0;
    for (unsigned j = 0; j < lanes * phases; j++) {
        if (l[j].result != l[0].result) abort();
        usage += l[j].usage;
        local += l[j].cpu;
        elapsed += l[j].wall;
    }
    printf("%" PRIu64 " %" PRId64 " %" PRIu64 " %" PRId64 " %" PRIu64 " %" PRIu64
           " %ld %" PRIu64 "\n", wall, self, process, usage, local, elapsed, b-a, l[0].result);
    return 0;
}
