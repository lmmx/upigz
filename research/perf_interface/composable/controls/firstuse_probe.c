// Independent development control S2: separate cache first-use capacity/reuse
// from 2 MiB hugepage set-index alignment conflict and lane sharing.
// Linux x86-64. Pure C11 + pthreads. One fresh process per observation.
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
    fprintf(stderr, "firstuse_probe.c:%d: %s\n", __LINE__, #test); exit(2); \
} } while (0)

typedef unsigned long U;
_Static_assert(sizeof(U) == 8, "64-bit words required");

enum {
    MAX_W = 20,
    MAX_JOBS = 8192,
    HP = 2 * 1024 * 1024,
    CHAIN_BYTES = 128 * 1024,
    NODES = CHAIN_BYTES / 64,
    WORDS = 64 / sizeof(U),
    SLOTS_PER_HP = HP / CHAIN_BYTES, // 16 disjoint 128 KiB slots per 2 MiB page
};

enum mode_t { MODE_ALIGNED, MODE_STAGGERED, MODE_LANE, MODE_WALK };

struct lane {
    _Alignas(64) int id;
    int cpu;
    int owner;
    U offset_bytes;
    void *reservation;
    void *vma_base;
    U *chain;
    U inner_wall;
    U inner_cpu;
    U endpoint;
};

static struct lane team[MAX_W];
static enum mode_t mode;
static int n, lanes, huge, iterations, count, prime, tours, observe;
static U seed, walk_steps;
static pthread_barrier_t barrier;
static pthread_mutex_t mutex = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t available = PTHREAD_COND_INITIALIZER;
static pthread_cond_t changed = PTHREAD_COND_INITIALIZER;
static int head, tail, done, waiting, prefix, stop;
static U wakes, bursts, completed, claims[MAX_W], products[MAX_JOBS];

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
    return (U)ts.tv_sec * 1000000000ul + ts.tv_nsec;
}

static U usage_ns(struct rusage ru) {
    return 1000ul * (ru.ru_utime.tv_usec + ru.ru_stime.tv_usec +
                     1000000ul * (ru.ru_utime.tv_sec + ru.ru_stime.tv_sec));
}

static U splitmix(U *s) {
    U z = (*s += 0x9e3779b97f4a7c15ul);
    z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9ul;
    z = (z ^ (z >> 27)) * 0x94d049bb133111ebul;
    return z ^ (z >> 31);
}

static void pin_cpu(int c) {
    cpu_set_t mask;
    CPU_ZERO(&mask);
    CPU_SET(c, &mask);
    CHECK(!sched_setaffinity(0, sizeof mask, &mask));
    CHECK(sched_getcpu() == c);
}

static void meet(void) {
    int r = pthread_barrier_wait(&barrier);
    CHECK(!r || r == PTHREAD_BARRIER_SERIAL_THREAD);
}

static void build_lane(struct lane *p) {
    pin_cpu(p->cpu);
    U vma_bytes = huge ? HP : (p->offset_bytes + CHAIN_BYTES);
    if (!huge && vma_bytes < HP) vma_bytes = HP; // uniform 2 MiB VMA across modes
    p->reservation = mmap(NULL, vma_bytes + 3 * HP, PROT_NONE,
                          MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    CHECK(p->reservation != MAP_FAILED);
    p->vma_base = (void *)(((U)p->reservation + 2 * HP - 1) & ~(HP - 1ul));
    CHECK(!mprotect(p->vma_base, vma_bytes, PROT_READ | PROT_WRITE));
    CHECK(!madvise(p->vma_base, vma_bytes, huge ? MADV_HUGEPAGE : MADV_NOHUGEPAGE));
    // Touch the start of the VMA so hugepage promotion covers the entire 2 MiB VMA cleanly
    ((volatile unsigned char *)p->vma_base)[0] = 1;
    p->chain = (U *)((unsigned char *)p->vma_base + p->offset_bytes);

    U *order = malloc(NODES * sizeof(U));
    CHECK(order);
    for (U i = 0; i < NODES; ++i) order[i] = i;
    U state = seed + ((U)p->id << 32);
    for (U i = NODES - 1; i; --i) {
        U j = splitmix(&state) % (i + 1);
        U t = order[j];
        order[j] = order[i];
        order[i] = t;
    }
    for (U i = 0; i < NODES; ++i)
        p->chain[WORDS * order[i]] = WORDS * order[(i + 1) % NODES];
    free(order);
}

static void verify_cycle(struct lane *p) {
    U x = 0;
    for (U i = 1; i <= NODES; ++i) {
        x = p->chain[x];
        CHECK(x % WORDS == 0 && x < NODES * WORDS && (!x) == (i == NODES));
    }
}

static U check_backing(void) {
    FILE *f = fopen("/proc/self/smaps", "r");
    CHECK(f);
    char buf[512];
    U lo, hi, kib, total = 0;
    int idx = -1, found[MAX_W] = {0};
    while (fgets(buf, sizeof buf, f)) {
        if (sscanf(buf, "%lx-%lx", &lo, &hi) == 2) {
            idx = -1;
            for (int j = 0; j < n; ++j)
                if (lo == (U)team[j].vma_base && hi == lo + HP)
                    idx = j;
        } else if (idx >= 0 && sscanf(buf, "AnonHugePages: %lu kB", &kib) == 1) {
            CHECK(++found[idx] == 1 && kib == (huge ? HP / 1024 : 0));
            total += kib;
        }
    }
    CHECK(!ferror(f) && !fclose(f));
    for (int j = 0; j < n; ++j) CHECK(found[j] == 1);
    return total;
}

static void *walk_worker(void *arg) {
    struct lane *p = arg;
    build_lane(p);
    meet();
    meet(); // backing checked
    verify_cycle(p);
    meet();
    meet(); // timed release
    U w = 0, c = 0, x = 0;
    const volatile U *a = p->chain;
    if (observe) {
        w = now(CLOCK_MONOTONIC_RAW);
        c = now(CLOCK_THREAD_CPUTIME_ID);
    }
    for (U i = 0; i < walk_steps; ++i) x = a[x];
    if (observe) {
        p->inner_cpu = now(CLOCK_THREAD_CPUTIME_ID) - c;
        p->inner_wall = now(CLOCK_MONOTONIC_RAW) - w;
    }
    p->endpoint = x;
    meet(); // timed end
    meet(); // keep alive through outer clock read
    CHECK(sched_getcpu() == p->cpu);
    return NULL;
}

static void *queue_worker(void *arg) {
    struct lane *p = arg;
    build_lane(p);
    verify_cycle(p);
    // Barrier ensures all chains are built and verified before any lane-shared dereference
    meet();
    U tour_steps = (U)tours * NODES;
    const volatile U *chain = team[p->owner].chain;
    CHECK(!pthread_mutex_lock(&mutex));
    for (;;) {
        while (head == tail && !stop) {
            if (++waiting == n) CHECK(!pthread_cond_signal(&changed));
            CHECK(!pthread_cond_wait(&available, &mutex));
            --waiting;
            ++wakes;
        }
        if (stop) break;
        int j = head++;
        CHECK(!pthread_mutex_unlock(&mutex));
        U val = (U)(j + 1);
        for (int i = 0; i < iterations; ++i)
            __asm__ volatile("imulq $3, %0" : "+r"(val) : : "cc");
        U x = 0;
        for (U i = 0; i < tour_steps; ++i) x = chain[x];
        CHECK(x == 0);
        CHECK(!pthread_mutex_lock(&mutex));
        CHECK(!products[j]);
        products[j] = val;
        while (prefix < tail && products[prefix]) ++prefix;
        completed += tour_steps;
        ++claims[p->id];
        ++done;
    }
    CHECK(!pthread_mutex_unlock(&mutex));
    CHECK(sched_getcpu() == p->cpu);
    return NULL;
}

static void issue_single(int end) {
    while (tail < end) {
        ++bursts;
        ++tail;
        CHECK(!pthread_cond_signal(&available));
        while (done != tail || waiting != n)
            CHECK(!pthread_cond_wait(&changed, &mutex));
        CHECK(prefix == tail);
    }
}

// Usage:
//   Queue modes: firstuse_probe aligned|staggered|lane huge|base N K JOBS WARM SEED TOURS CPU...
//   Walk mode:   firstuse_probe walk huge|base N STEPS SEED OBS CPU...
int main(int argc, char **argv) {
    CHECK(argc >= 8 && sysconf(_SC_PAGESIZE) == 4096);
    if (!strcmp(argv[1], "aligned")) mode = MODE_ALIGNED;
    else if (!strcmp(argv[1], "staggered")) mode = MODE_STAGGERED;
    else if (!strcmp(argv[1], "lane")) mode = MODE_LANE;
    else if (!strcmp(argv[1], "walk")) mode = MODE_WALK;
    else return 2;

    huge = !strcmp(argv[2], "huge");
    CHECK(huge || !strcmp(argv[2], "base"));
    n = (int)number(argv[3], MAX_W);
    CHECK(n >= 1);

    if (mode == MODE_WALK) {
        CHECK(argc == 7 + n);
        walk_steps = number(argv[4], 1ul << 25);
        CHECK(walk_steps >= (1ul << 16) && walk_steps % NODES == 0);
        seed = number(argv[5], INT_MAX);
        CHECK(seed > 0);
        observe = (int)number(argv[6], 1);
        cpu_set_t allowed;
        CHECK(!sched_getaffinity(0, sizeof allowed, &allowed));
        for (int i = 0; i < n; ++i) {
            team[i].id = i;
            team[i].owner = i;
            team[i].offset_bytes = (U)(i % SLOTS_PER_HP) * CHAIN_BYTES;
            team[i].cpu = (int)number(argv[7 + i], CPU_SETSIZE - 1);
            CHECK(CPU_ISSET(team[i].cpu, &allowed));
            CPU_CLR(team[i].cpu, &allowed);
        }
        pthread_t threads[MAX_W];
        CHECK(!pthread_barrier_init(&barrier, NULL, n));
        for (int i = 1; i < n; ++i)
            CHECK(!pthread_create(&threads[i], NULL, walk_worker, &team[i]));
        build_lane(&team[0]);
        meet();
        U backing = check_backing();
        meet();
        verify_cycle(&team[0]);
        meet();
        struct rusage a, b;
        CHECK(!getrusage(RUSAGE_SELF, &a));
        U cpu = now(CLOCK_PROCESS_CPUTIME_ID);
        U mono = now(CLOCK_MONOTONIC);
        U wall = now(CLOCK_MONOTONIC_RAW);
        meet(); // timed release
        U iw = 0, ic = 0, x = 0;
        const volatile U *arr = team[0].chain;
        if (observe) {
            iw = now(CLOCK_MONOTONIC_RAW);
            ic = now(CLOCK_THREAD_CPUTIME_ID);
        }
        for (U i = 0; i < walk_steps; ++i) x = arr[x];
        if (observe) {
            team[0].inner_cpu = now(CLOCK_THREAD_CPUTIME_ID) - ic;
            team[0].inner_wall = now(CLOCK_MONOTONIC_RAW) - iw;
        }
        team[0].endpoint = x;
        meet(); // timed end
        wall = now(CLOCK_MONOTONIC_RAW) - wall;
        mono = now(CLOCK_MONOTONIC) - mono;
        cpu = now(CLOCK_PROCESS_CPUTIME_ID) - cpu;
        CHECK(!getrusage(RUSAGE_SELF, &b));
        CHECK(sched_getcpu() == team[0].cpu && backing == check_backing());
        meet();
        for (int i = 1; i < n; ++i) CHECK(!pthread_join(threads[i], NULL));
        CHECK(!pthread_barrier_destroy(&barrier));
        U sum_w = 0, sum_c = 0;
        for (int i = 0; i < n; ++i) {
            CHECK(team[i].endpoint == 0);
            sum_w += team[i].inner_wall;
            sum_c += team[i].inner_cpu;
            CHECK(!munmap(team[i].reservation, HP + 3 * HP));
        }
        CHECK(usage_ns(b) >= usage_ns(a));
        printf("%lu %lu %lu %lu %ld %ld %ld %ld %lu %lu %lu %lu\n",
               wall, mono, cpu, usage_ns(b) - usage_ns(a),
               b.ru_minflt - a.ru_minflt, b.ru_majflt - a.ru_majflt,
               b.ru_nvcsw - a.ru_nvcsw, b.ru_nivcsw - a.ru_nivcsw,
               (U)n * walk_steps, backing, sum_w, sum_c);
        return 0;
    }

    CHECK(argc >= 10 && argc <= 9 + MAX_W);
    iterations = (int)number(argv[4], 1u << 20);
    count = (int)number(argv[5], MAX_JOBS);
    prime = (int)number(argv[6], MAX_JOBS);
    seed = number(argv[7], INT_MAX);
    tours = (int)number(argv[8], 16);
    lanes = argc - 9;
    int total = count + prime;
    CHECK(lanes >= 1 && lanes <= n && count > 0 && iterations > 0 && seed > 0 && total <= MAX_JOBS);

    cpu_set_t allowed;
    CHECK(!sched_getaffinity(0, sizeof allowed, &allowed));
    for (int i = 0; i < n; ++i) {
        team[i].id = i;
        int c = team[i].cpu = (int)number(argv[9 + (i % lanes)], CPU_SETSIZE - 1);
        if (i < lanes) {
            CHECK(CPU_ISSET(c, &allowed));
            CPU_CLR(c, &allowed);
        }
        if (mode == MODE_ALIGNED) {
            team[i].owner = i;
            team[i].offset_bytes = 0;
        } else if (mode == MODE_STAGGERED) {
            team[i].owner = i;
            team[i].offset_bytes = (U)(i % SLOTS_PER_HP) * CHAIN_BYTES;
        } else {
            team[i].owner = i % lanes;
            team[i].offset_bytes = (U)(i % SLOTS_PER_HP) * CHAIN_BYTES;
        }
    }
    pin_cpu(team[0].cpu);
    CHECK(!pthread_barrier_init(&barrier, NULL, n));
    pthread_t pool[MAX_W];
    for (int i = 0; i < n; ++i)
        CHECK(!pthread_create(&pool[i], NULL, queue_worker, &team[i]));

    CHECK(!pthread_mutex_lock(&mutex));
    while (waiting < n) CHECK(!pthread_cond_wait(&changed, &mutex));
    U backing = check_backing();
    issue_single(prime);
    memset(claims, 0, sizeof claims);
    bursts = completed = wakes = 0;

    struct rusage a, b;
    CHECK(!getrusage(RUSAGE_SELF, &a));
    U cpu = now(CLOCK_PROCESS_CPUTIME_ID);
    U mono = now(CLOCK_MONOTONIC);
    U wall = now(CLOCK_MONOTONIC_RAW);
    issue_single(total);
    wall = now(CLOCK_MONOTONIC_RAW) - wall;
    mono = now(CLOCK_MONOTONIC) - mono;
    cpu = now(CLOCK_PROCESS_CPUTIME_ID) - cpu;
    CHECK(!getrusage(RUSAGE_SELF, &b));
    U returns = wakes;
    CHECK(head == total && prefix == total && waiting == n);
    CHECK(backing == check_backing() && sched_getcpu() == team[0].cpu);
    stop = 1;
    CHECK(!pthread_cond_broadcast(&available));
    CHECK(!pthread_mutex_unlock(&mutex));

    U jobs_sum = 0;
    for (int i = 0; i < n; ++i) {
        CHECK(!pthread_join(pool[i], NULL));
        jobs_sum += claims[i];
        CHECK(!munmap(team[i].reservation, HP + 3 * HP));
    }
    CHECK(!pthread_barrier_destroy(&barrier));
    U factor = 1;
    for (U k = (U)iterations, x = 3; k; k >>= 1, x *= x)
        if (k & 1) factor *= x;
    U checksum = 0;
    for (int j = 0; j < total; ++j) {
        CHECK(products[j] == (U)(j + 1) * factor);
        if (j >= prime) checksum += products[j];
    }
    CHECK(jobs_sum == (U)count && bursts == (U)count && returns >= bursts);
    CHECK(completed == (U)count * (U)tours * NODES && usage_ns(b) >= usage_ns(a));
    printf("%lu %lu %lu %lu %ld %ld %ld %ld %lu %lu %lu %lu %lu %lu",
           wall, mono, cpu, usage_ns(b) - usage_ns(a),
           b.ru_minflt - a.ru_minflt, b.ru_majflt - a.ru_majflt,
           b.ru_nvcsw - a.ru_nvcsw, b.ru_nivcsw - a.ru_nivcsw,
           jobs_sum, bursts, returns, checksum, completed, backing);
    for (int i = 0; i < n; ++i) printf(" %lu", claims[i]);
    puts("");
    return 0;
}
