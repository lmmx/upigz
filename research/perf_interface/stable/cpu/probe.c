// Accounting controls for Linux/x86-64. Build with -O2 -std=gnu11 -pthread.
// Usage: probe raw|yield|park plain|exit|both iterations waves workers cpu...
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <sched.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/eventfd.h>
#include <sys/resource.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

#define CHECK(expr) do { if (!(expr)) { \
    fprintf(stderr, "failure at %d: %s\n", __LINE__, #expr); exit(2); \
} } while (0)

typedef unsigned long U;
_Static_assert(sizeof(U) == 8, "need 64 bit unsigned long");
enum { LANES = 20, WAVES = 64 };
enum { RAW, YIELD, PARK } boundary;
enum { PLAIN, EXIT, BOTH } observer;
static U iterations;

struct job {
    U span, entry, leave, product;
    int cpu, gate;
    _Atomic int waiting;
};
static struct job jobs[LANES * WAVES];

static U ns(clockid_t clock) {
    struct timespec t;
    CHECK(!clock_gettime(clock, &t));
    return (U)t.tv_sec * 1000000000 + t.tv_nsec;
}
static struct rusage self(void) {
    struct rusage r;
    CHECK(!getrusage(RUSAGE_SELF, &r));
    return r;
}
static U usage_ns(struct rusage r) {
    return (r.ru_utime.tv_sec + r.ru_stime.tv_sec) * 1000000000ul +
           (r.ru_utime.tv_usec + r.ru_stime.tv_usec) * 1000ul;
}
static U number(const char *s, U min, U max) {
    char *end;
    errno = 0;
    U x = strtoul(s, &end, 10);
    CHECK(s[0] && !errno && !*end && s[0] >= '0' && s[0] <= '9');
    CHECK(min <= x && x <= max);
    return x;
}

static void *work(void *arg) {
    struct job *job = arg;
    CHECK(sched_getcpu() == job->cpu);
    U x = 1;
    if (observer == BOTH) job->entry = ns(CLOCK_THREAD_CPUTIME_ID);
    U start = ns(CLOCK_MONOTONIC_RAW);
    for (U i = 0; i < iterations; ++i)
        __asm__ volatile(".rept 4\n\timulq $3, %0\n\t.endr" : "+r"(x) : : "cc");
    job->span = ns(CLOCK_MONOTONIC_RAW) - start;
    if (observer != PLAIN) job->leave = ns(CLOCK_THREAD_CPUTIME_ID);
    job->product = x;
    CHECK(sched_getcpu() == job->cpu);
    if (boundary == YIELD) CHECK(!sched_yield());
    if (boundary == PARK) {
        // One eventfd per lane. Do not publish readiness until the loop ended.
        atomic_store(&job->waiting, (int)syscall(SYS_gettid));
        eventfd_t ticket;
        CHECK(!eventfd_read(job->gate, &ticket) && ticket == 1);
    }
    return NULL;
}

// Readiness alone can race with entry to eventfd_read. Require the issuer to
// see each task asleep before releasing any permit. Charge the entire check.
static void release(struct job *wave, unsigned count) {
    U deadline = ns(CLOCK_MONOTONIC_RAW) + 1000000000;
    for (unsigned i = 0; i < count; ++i) {
        int tid;
        while (!(tid = atomic_load(&wave[i].waiting))) {
            CHECK(ns(CLOCK_MONOTONIC_RAW) < deadline);
            CHECK(!sched_yield());
        }
        char path[80], status[1024];
        snprintf(path, sizeof path, "/proc/self/task/%d/stat", tid);
        int fd = open(path, O_RDONLY | O_CLOEXEC);
        CHECK(fd >= 0);
        for (;;) {
            ssize_t len = pread(fd, status, sizeof status - 1, 0);
            CHECK(len > 0);
            status[len] = 0;
            char *p = strrchr(status, ')');
            CHECK(p && p[1] == ' ' && p[2]);
            if (p[2] == 'S') break;
            CHECK(ns(CLOCK_MONOTONIC_RAW) < deadline);
            CHECK(!sched_yield());
        }
        CHECK(!close(fd));
    }
    for (unsigned i = 0; i < count; ++i) CHECK(!eventfd_write(wave[i].gate, 1));
}

int main(int argc, char **argv) {
    CHECK(argc >= 7);
    if (!strcmp(argv[1], "raw")) boundary = RAW;
    else if (!strcmp(argv[1], "yield")) boundary = YIELD;
    else if (!strcmp(argv[1], "park")) boundary = PARK;
    else return 2;
    if (!strcmp(argv[2], "plain")) observer = PLAIN;
    else if (!strcmp(argv[2], "exit")) observer = EXIT;
    else if (!strcmp(argv[2], "both")) observer = BOTH;
    else return 2;
    iterations = number(argv[3], 4096, 1ul << 24);
    unsigned waves = number(argv[4], 1, WAVES);
    unsigned workers = number(argv[5], 0, LANES);
    unsigned count = workers ? workers : 1, total = waves * count;
    CHECK((unsigned)argc == 6 + count && (workers || boundary != PARK));

    cpu_set_t allowed, lane[LANES];
    pthread_attr_t attr[LANES];
    CHECK(!sched_getaffinity(0, sizeof allowed, &allowed));
    for (unsigned i = 0; i < count; ++i) {
        int cpu = number(argv[6+i], 0, CPU_SETSIZE - 1);
        CHECK(CPU_ISSET(cpu, &allowed));
        CPU_CLR(cpu, &allowed); // reject duplicates
        CPU_ZERO(&lane[i]);
        CPU_SET(cpu, &lane[i]);
        CHECK(!pthread_attr_init(&attr[i]));
        CHECK(!pthread_attr_setaffinity_np(&attr[i], sizeof lane[i], &lane[i]));
        int gate = boundary == PARK ? eventfd(0, EFD_CLOEXEC) : -1;
        CHECK(boundary != PARK || gate >= 0);
        for (unsigned j = i; j < total; j += count) {
            jobs[j].cpu = cpu;
            jobs[j].gate = gate;
        }
    }
    CHECK(!sched_setaffinity(0, sizeof lane[0], &lane[0]));
    CHECK(sched_getcpu() == jobs[0].cpu);

    (void)ns(CLOCK_THREAD_CPUTIME_ID);
    struct rusage before = self();
    U cpu = ns(CLOCK_PROCESS_CPUTIME_ID), issuer = ns(CLOCK_THREAD_CPUTIME_ID);
    U mono = ns(CLOCK_MONOTONIC), wall = ns(CLOCK_MONOTONIC_RAW);
    for (unsigned offset = 0; offset < total; offset += count) {
        if (!workers) {
            work(&jobs[offset]);
            continue;
        }
        pthread_t ids[LANES];
        // The issuer shares lane 0. Launch that worker last.
        for (unsigned j = count; j-- > 0;)
            CHECK(!pthread_create(&ids[j], &attr[j], work, &jobs[offset+j]));
        if (boundary == PARK) release(&jobs[offset], count);
        for (unsigned j = 0; j < count; ++j)
            CHECK(!pthread_join(ids[j], NULL));
    }
    wall = ns(CLOCK_MONOTONIC_RAW) - wall;
    mono = ns(CLOCK_MONOTONIC) - mono;
    issuer = ns(CLOCK_THREAD_CPUTIME_ID) - issuer;
    cpu = ns(CLOCK_PROCESS_CPUTIME_ID) - cpu;
    struct rusage after = self();

    for (unsigned i = 0; i < count; ++i) {
        CHECK(!pthread_attr_destroy(&attr[i]));
        if (boundary == PARK) CHECK(!close(jobs[i].gate));
    }
    U product = 1, base = 81, loops = 0, threads = 0;
    for (U k = iterations; k; k >>= 1, base *= base)
        if (k & 1) product *= base;
    for (unsigned j = 0; j < total; ++j) {
        CHECK(jobs[j].product == product && jobs[j].span > 0);
        loops += jobs[j].span;
        if (observer == BOTH) {
            CHECK(jobs[j].leave > jobs[j].entry);
            threads += jobs[j].leave - jobs[j].entry;
        }
    }
    printf("{\"wall\":%lu,\"mono\":%lu,\"cpu\":%lu,\"usage\":%lu,"
           "\"minor\":%ld,\"major\":%ld,\"voluntary\":%ld,\"involuntary\":%ld,"
           "\"issuer\":%lu,\"loops\":%lu,\"threads\":%lu,\"product\":%lu,"
           "\"jobs\":%u,\"parked\":%u", wall, mono, cpu, usage_ns(after)-usage_ns(before),
           after.ru_minflt-before.ru_minflt, after.ru_majflt-before.ru_majflt,
           after.ru_nvcsw-before.ru_nvcsw, after.ru_nivcsw-before.ru_nivcsw,
           issuer, loops, threads, product, total, boundary == PARK ? total : 0);
    const char *fields[] = {"spans", "entry", "leave", "processors"};
    for (unsigned k = 0; k < 4; ++k) {
        printf(",\"%s\":[", fields[k]);
        for (unsigned j = 0; j < total; ++j) {
            struct job *r = jobs+j;
            U value[] = {r->span, r->entry, r->leave, (U)r->cpu};
            printf("%s%lu", j ? "," : "", value[k]);
        }
        putchar(']');
    }
    puts("}");
    return 0;
}
