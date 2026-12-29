// Linux x86-64. One fresh process per observation, one pinned lane per CPU.
// The cycle ports mibz2@48b9d0e9 research/distillate/src/probe.rs (MIT,
// Copyright (c) 2026 Louis Maddox, same license as the repository root).
#define _GNU_SOURCE
#include <errno.h>
#include <limits.h>
#include <pthread.h>
#include <sched.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/resource.h>
#include <time.h>
#include <unistd.h>

#define CHECK(test) do { if (!(test)) { \
    fprintf(stderr, "chase.c:%d: %s\n", __LINE__, #test); exit(2); \
} } while (0)

typedef unsigned long U;
_Static_assert(sizeof(U) == 8, "64-bit words");
enum { MAX = 20, HP = 2 * 1024 * 1024, WORDS = 64 / sizeof(U) };
struct lane {
    _Alignas(64) int id, cpu;
    void *reservation;
    U *chain;
    U wall, effort, endpoint;
};
static struct lane team[MAX];
static pthread_barrier_t barrier;
static U nodes, bytes, steps, seed;
static int n, huge, observe;

static U number(const char *s, U limit) {
    CHECK(*s && strspn(s, "0123456789") == strlen(s));
    errno = 0;
    U x = strtoul(s, NULL, 10);
    CHECK(!errno && x <= limit);
    return x;
}

static U now(clockid_t id) {
    struct timespec ts;
    CHECK(!clock_gettime(id, &ts));
    return (U)ts.tv_sec * 1000000000 + ts.tv_nsec;
}

static U usage_ns(struct rusage ru) {
    return 1000ul * (ru.ru_utime.tv_usec + ru.ru_stime.tv_usec +
                     1000000ul * (ru.ru_utime.tv_sec + ru.ru_stime.tv_sec));
}

static void meet(void) {
    int r = pthread_barrier_wait(&barrier);
    CHECK(!r || r == PTHREAD_BARRIER_SERIAL_THREAD);
}

static U splitmix(U *s) {
    U z = (*s += 0x9e3779b97f4a7c15ul);
    z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9ul;
    z = (z ^ (z >> 27)) * 0x94d049bb133111ebul;
    return z ^ (z >> 31);
}

static void build(struct lane *p) {
    cpu_set_t mask;
    CPU_ZERO(&mask);
    CPU_SET(p->cpu, &mask);
    CHECK(!sched_setaffinity(0, sizeof mask, &mask));
    CHECK(sched_getcpu() == p->cpu);

    // Separate guarded VMA per lane so smaps cannot include unrelated pages.
    p->reservation = mmap(NULL, bytes + 3 * HP, PROT_NONE,
                          MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    CHECK(p->reservation != MAP_FAILED);
    p->chain = (U *)(((U)p->reservation + 2 * HP - 1) & ~(HP - 1ul));
    CHECK(!mprotect(p->chain, bytes, PROT_READ | PROT_WRITE));
    CHECK(!madvise(p->chain, bytes, huge ? MADV_HUGEPAGE : MADV_NOHUGEPAGE));

    U *order = malloc(nodes * sizeof(U));
    CHECK(order);
    for (U i = 0; i < nodes; ++i)
        order[i] = i;
    U state = seed + ((U)p->id << 32);
    for (U i = nodes - 1; i; --i) {
        U j = splitmix(&state) % (i + 1);
        U t = order[j];
        order[j] = order[i];
        order[i] = t;
    }
    for (U i = 0; i < nodes; ++i)
        p->chain[WORDS * order[i]] = WORDS * order[(i + 1) % nodes];
    free(order);
}

static U check_backing(void) {
    FILE *f = fopen("/proc/self/smaps", "r");
    CHECK(f);
    char buf[512];
    U lo, hi, kib, total = 0;
    int lane = -1, found[MAX] = {0};
    while (fgets(buf, sizeof buf, f)) {
        if (sscanf(buf, "%lx-%lx", &lo, &hi) == 2) {
            lane = -1;
            for (int j = 0; j < n; ++j)
                if (lo == (U)team[j].chain && hi == lo + bytes)
                    lane = j;
        } else if (lane >= 0 && sscanf(buf, "AnonHugePages: %lu kB", &kib) == 1) {
            CHECK(++found[lane] == 1 && kib == (huge ? bytes / 1024 : 0));
            total += kib;
        }
    }
    CHECK(!ferror(f));
    CHECK(!fclose(f));
    for (int j = 0; j < n; ++j)
        CHECK(found[j] == 1);
    return total;
}

static void warm(struct lane *p) {
    // No early return to zero plus closure proves this cycle covers every node.
    U x = 0;
    for (U i = 1; i <= nodes; ++i) {
        x = p->chain[x];
        CHECK(x % WORDS == 0 && x < nodes * WORDS && (!x) == (i == nodes));
    }
}

static void run(struct lane *p) {
    meet(); // timed release
    U w = 0, c = 0, x = 0;
    const volatile U *a = p->chain;
    if (observe) {
        w = now(CLOCK_MONOTONIC_RAW);
        c = now(CLOCK_THREAD_CPUTIME_ID);
    }
    for (U j = 0; j < steps; ++j)
        x = a[x];
    if (observe) {
        p->effort = now(CLOCK_THREAD_CPUTIME_ID) - c;
        p->wall = now(CLOCK_MONOTONIC_RAW) - w;
    }
    p->endpoint = x;
    meet(); // timed completion
}

static void *worker(void *arg) {
    struct lane *p = arg;
    build(p);
    meet();
    meet(); // backing inspected
    warm(p);
    meet(); // all tours verified
    run(p);
    meet(); // keep workers alive through process accounting
    CHECK(sched_getcpu() == p->cpu);
    return NULL;
}

int main(int argc, char **argv) {
    CHECK(argc >= 7 && argc <= MAX + 6 && sysconf(_SC_PAGESIZE) == 4096);
    n = argc - 6;
    huge = !strcmp(argv[1], "huge");
    CHECK(huge || !strcmp(argv[1], "base"));
    U kib = number(argv[2], 8192);
    CHECK(kib >= 64 && !(kib & (kib - 1)));
    nodes = kib * 1024 / 64;
    bytes = huge && kib < 2048 ? HP : kib * 1024;
    steps = number(argv[3], 1ul << 25);
    CHECK(steps >= (1ul << 18) && !(steps % nodes));
    seed = number(argv[4], INT_MAX);
    CHECK(seed);
    observe = number(argv[5], 1);
    cpu_set_t allowed;
    CHECK(!sched_getaffinity(0, sizeof allowed, &allowed));
    for (int i = 0; i < n; ++i) {
        team[i].id = i;
        team[i].cpu = number(argv[6 + i], CPU_SETSIZE - 1);
        CHECK(CPU_ISSET(team[i].cpu, &allowed));
        CPU_CLR(team[i].cpu, &allowed);
    }
    pthread_t threads[MAX];
    CHECK(!pthread_barrier_init(&barrier, NULL, n));
    for (int i = 1; i < n; ++i)
        CHECK(!pthread_create(&threads[i], NULL, worker, &team[i]));
    build(team);
    meet();
    U backing = check_backing();
    meet();
    warm(team);
    meet();

    struct rusage a, b;
    CHECK(!getrusage(RUSAGE_SELF, &a));
    U cpu = now(CLOCK_PROCESS_CPUTIME_ID);
    U mono = now(CLOCK_MONOTONIC);
    U wall = now(CLOCK_MONOTONIC_RAW);
    run(team); // caller also walks lane zero
    wall = now(CLOCK_MONOTONIC_RAW) - wall;
    mono = now(CLOCK_MONOTONIC) - mono;
    cpu = now(CLOCK_PROCESS_CPUTIME_ID) - cpu;
    CHECK(!getrusage(RUSAGE_SELF, &b));

    CHECK(sched_getcpu() == team[0].cpu);
    CHECK(backing == check_backing());
    meet();
    for (int i = 1; i < n; ++i)
        CHECK(!pthread_join(threads[i], NULL));
    CHECK(!pthread_barrier_destroy(&barrier));
    U sum_wall = 0, sum_cpu = 0;
    for (int i = 0; i < n; ++i) {
        struct lane *p = &team[i];
        CHECK(!p->endpoint);
        if (observe) {
            CHECK(p->wall && p->wall <= wall && p->effort);
            CHECK(p->effort <= p->wall * 1.1 + 50000);
        }
        sum_wall += p->wall;
        sum_cpu += p->effort;
        CHECK(!munmap(p->reservation, bytes + 3 * HP));
    }
    CHECK(usage_ns(b) >= usage_ns(a));
    printf("%lu %lu %lu %lu %ld %ld %ld %ld %lu %lu %lu %lu\n",
           wall, mono, cpu, usage_ns(b) - usage_ns(a),
           b.ru_minflt - a.ru_minflt, b.ru_majflt - a.ru_majflt,
           b.ru_nvcsw - a.ru_nvcsw, b.ru_nivcsw - a.ru_nivcsw,
           n * steps, backing, sum_wall, sum_cpu);
    return 0;
}
