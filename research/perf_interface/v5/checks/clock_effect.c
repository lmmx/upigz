/* All treatments execute the same integer loop in the same binary. */
#define _GNU_SOURCE
#include <inttypes.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/resource.h>
#include <time.h>

enum reading { NONE, ENTRY, EXIT, THREAD, USAGE, BOTH, PROCESS };
struct work {
    uint64_t loops, wall, result;
    enum reading read;
};

static uint64_t ns(clockid_t clock) {
    struct timespec t;
    if (clock_gettime(clock, &t)) abort();
    return (uint64_t)t.tv_sec * 1000000000 + t.tv_nsec;
}

static int64_t us(int who) {
    struct rusage r;
    if (getrusage(who, &r)) abort();
    return (r.ru_utime.tv_sec + r.ru_stime.tv_sec) * INT64_C(1000000)
         + r.ru_utime.tv_usec + r.ru_stime.tv_usec;
}

static void *loop(void *arg) {
    struct work *job = arg;
    uint64_t x = 1;
    enum reading r = job->read;
    if (r == USAGE || r == BOTH) us(RUSAGE_THREAD);
    if (r == ENTRY || r == THREAD || r == BOTH) ns(CLOCK_THREAD_CPUTIME_ID);
    uint64_t t = ns(CLOCK_MONOTONIC);
    for (uint64_t i = 0; i < job->loops; i++) {
        __asm__ volatile(".rept 4\n\timulq $3, %0\n\t.endr" : "+r"(x) : : "cc");
    }
    job->wall = ns(CLOCK_MONOTONIC) - t;
    if (r == EXIT || r == THREAD || r == BOTH) ns(CLOCK_THREAD_CPUTIME_ID);
    if (r == USAGE || r == BOTH) us(RUSAGE_THREAD);
    if (r == PROCESS) ns(CLOCK_PROCESS_CPUTIME_ID);
    job->result = x;
    return NULL;
}

int main(int argc, char **argv) {
    if (argc != 4) return 2;
    unsigned mode = strtoul(argv[1], NULL, 10);
    unsigned workers = strtoul(argv[2], NULL, 10);
    unsigned n = strtoul(argv[3], NULL, 10);
    if (mode > PROCESS || (workers != 0 && workers != 1 && workers != 4) ||
        n < 65536 || n > 4194304 || (n & (n-1))) return 2;
    struct work jobs[8] = {0};
    unsigned count = workers ? workers : 1;
    for (unsigned j = 0; j < 2*count; j++) {
        jobs[j].loops = n/2;
        jobs[j].read = mode;
    }
    uint64_t process = ns(CLOCK_PROCESS_CPUTIME_ID);
    int64_t before = us(RUSAGE_SELF);
    uint64_t start = ns(CLOCK_MONOTONIC);
    for (unsigned i = 0; i < 2; i++) {
        if (workers) {
            pthread_t threads[4];
            for (unsigned j = 0; j < workers; j++) {
                if (pthread_create(&threads[j], NULL, loop, &jobs[i*count+j])) abort();
            }
            for (unsigned j = 0; j < workers; j++) {
                if (pthread_join(threads[j], NULL)) abort();
            }
        } else {
            loop(&jobs[i]);
        }
    }
    uint64_t elapsed = ns(CLOCK_MONOTONIC)-start;
    int64_t self = us(RUSAGE_SELF)-before;
    process = ns(CLOCK_PROCESS_CPUTIME_ID)-process;
    uint64_t sum = 0;
    for (unsigned j = 0; j < 2*count; j++) {
        if (jobs[j].result != jobs[0].result) abort();
        sum += jobs[j].wall;
    }
    printf("%" PRIu64 " %" PRId64 " %" PRIu64 " %" PRIu64 " %" PRIu64 "\n",
           elapsed, self, process, sum, jobs[0].result);
    return 0;
}
