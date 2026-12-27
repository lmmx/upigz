// Independent Linux microbenchmarks for time, MLP, bandwidth, spawn/wake and first touch.
// No decoder or corpus. Compile with -O3 -pthread -march=x86-64-v3 on Linux x86-64.
#define _GNU_SOURCE
#include <assert.h>
#include <immintrin.h>
#include <pthread.h>
#include <sched.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/resource.h>
#include <time.h>

#define MIB (1024UL * 1024)
#define HP (2 * MIB)
#define MAXT 32

static uint64_t ns(void) {
    struct timespec t;
    if (clock_gettime(CLOCK_MONOTONIC_RAW, &t)) abort();
    return t.tv_sec * 1000000000ull + t.tv_nsec;
}

static void pin(int core) {
    cpu_set_t cpus;
    CPU_ZERO(&cpus);
    CPU_SET(core, &cpus);
    if (sched_setaffinity(0, sizeof(cpus), &cpus)) abort();
}

static volatile uint64_t result;
static void clock_probe(void) {
    // Two independent dependency chains, assumed latencies 1 cycle and 3 cycles.
    uint64_t x = 19;
    const int n = 50000;
    uint64_t a = ns();
    for (int i = 0; i < n; i++) {
        __asm__ volatile(".rept 256\n addq $13, %0\n .endr" : "+r"(x) : : "cc");
    }
    uint64_t b = ns();
    for (int i = 0; i < n; i++) {
        __asm__ volatile(".rept 128\n imulq $13, %0, %0\n .endr" : "+r"(x) : : "cc");
    }
    uint64_t c = ns();
    result = x;
    printf("clock 1 1 %.6f %.6f\n", n * 256.0 / (b-a), n * 384.0 / (c-b));
}

typedef struct line {
    struct line *next;
    uint8_t padding[64 - sizeof(struct line *)];
} line;

static void latency_probe(size_t kib) {
    size_t n = kib * 16;
    line *buf = aligned_alloc(64, n * sizeof(*buf));
    size_t *order = malloc(n * sizeof(*order));
    assert(buf && order);
    for (size_t i = 0; i < n; ++i) order[i] = i;
    unsigned seed = 531;
    for (size_t i = n-1; i; --i) {
        size_t j = rand_r(&seed) % (i+1);
        size_t x = order[j];
        order[j] = order[i];
        order[i] = x;
    }
    for (size_t i = 0; i < n; ++i) buf[order[i]].next = &buf[order[(i+1)%n]];
    // Independent walkers start equally spaced on a single random cycle. One lap collectively.
    for (int lanes = 1; lanes <= 16; lanes *= 2) {
        line *p[16];
        for (int j = 0; j < lanes; ++j) p[j] = &buf[order[j * n / lanes]];
        size_t steps = (n < 262144 ? 262144 : n) / lanes;
        uint64_t start = ns();
        for (size_t i = 0; i < steps; ++i) {
            for (int j = 0; j < lanes; j++) p[j] = p[j]->next;
        }
        uint64_t stop = ns();
        for (int j = 0; j < lanes; ++j) result ^= (uintptr_t)p[j];
        printf("chase %zu %d %.5f\n", kib, lanes, (double)(stop-start)/(lanes * steps));
    }
    free(order);
    free(buf);
}

static void *empty(void *arg) { return arg; }

static void spawn_probe(int t) {
    pthread_t th[MAXT];
    uint64_t a = ns();
    for (int i = 0; i < t; ++i) if (pthread_create(&th[i], NULL, empty, NULL)) abort();
    uint64_t b = ns();
    for (int i = 0; i < t; ++i) if (pthread_join(th[i], NULL)) abort();
    uint64_t c = ns();
    printf("spawn 0 %d %lu %lu\n", t, b-a, c-b);
}

static pthread_mutex_t mutex = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t workers = PTHREAD_COND_INITIALIZER;
static pthread_cond_t parent = PTHREAD_COND_INITIALIZER;
static int ready, pending, done;

static void *waiter(void *arg) {
    pthread_mutex_lock(&mutex);
    ++ready;
    pthread_cond_signal(&parent);
    while (!done) {
        while (!pending && !done) pthread_cond_wait(&workers, &mutex);
        if (!done) {
            pending = 0;
            pthread_cond_signal(&parent);
        }
    }
    pthread_mutex_unlock(&mutex);
    return arg;
}

static void wake_probe(int t, int broadcast) {
    pthread_t th[MAXT];
    ready = pending = done = 0;
    for (int i = 0; i < t; ++i) if (pthread_create(&th[i], NULL, waiter, NULL)) abort();
    pthread_mutex_lock(&mutex);
    while (ready != t) pthread_cond_wait(&parent, &mutex);
    // One runnable task, t parked workers. Both cases include the same acknowledgement.
    const int n = 500;
    uint64_t a = ns();
    for (int i = 0; i < n; ++i) {
        pending = 1;
        if (broadcast) pthread_cond_broadcast(&workers);
        else pthread_cond_signal(&workers);
        while (pending) pthread_cond_wait(&parent, &mutex);
    }
    uint64_t b = ns();
    done = 1;
    pthread_cond_broadcast(&workers);
    pthread_mutex_unlock(&mutex);
    for (int i = 0; i < t; ++i) if (pthread_join(th[i], NULL)) abort();
    printf("wake %d %d %.4f\n", broadcast, t, (double)(b-a)/n);
}

static _Alignas(64) atomic_int flag;
static void *ping(void *arg) {
    pin(*(int *)arg);
    for (int i = 0; i < 100000; ++i) {
        while (!atomic_load_explicit(&flag, memory_order_acquire)) _mm_pause();
        atomic_store_explicit(&flag, 0, memory_order_release);
    }
    return arg;
}

static void handoff_probe(int core) {
    pthread_t th;
    if (pthread_create(&th, NULL, ping, &core)) abort();
    uint64_t a = ns();
    for (int i = 0; i < 100000; ++i) {
        atomic_store_explicit(&flag, 1, memory_order_release);
        while (atomic_load_explicit(&flag, memory_order_acquire)) _mm_pause();
    }
    uint64_t b = ns();
    if (pthread_join(th, NULL)) abort();
    printf("handoff 0 %d %.5f\n", core, (double)(b-a)/200000);
}

typedef struct {
    uint8_t *ptr;
    size_t bytes;
    uint64_t elapsed[3], sum;
    long faults;
} job;
static pthread_barrier_t barrier;

static long faults(void) {
    struct rusage u;
    if (getrusage(RUSAGE_THREAD, &u)) abort();
    return u.ru_minflt;
}

static void *fill(void *arg) {
    job *j = arg;
    for (int pass = 0; pass < 3; pass++) {
        uint64_t sum = 0;
        long before = faults();
        pthread_barrier_wait(&barrier);
        uint64_t a = ns();
        if (pass < 2) {
            // Ordinary cached stores. REP MOVSB or libc's non-temporal memset would
            // make the second pass a different bandwidth experiment.
            __m256i x = _mm256_set1_epi8(3 + pass);
            for (size_t i = 0; i < j->bytes; i += 32) _mm256_storeu_si256((__m256i *)(j->ptr+i), x);
            __asm__ volatile("" : : "r"(j->ptr) : "memory");
        } else {
            const uint64_t *q = (uint64_t *)j->ptr;
            for (size_t i = 0; i < j->bytes/8; ++i) sum += q[i];
            j->sum = sum;
        }
        j->elapsed[pass] = ns()-a;
        if (!pass) j->faults = faults()-before;
    }
    return NULL;
}

static void pages(size_t mib, int t, int huge) {
    size_t n = mib * MIB, adv = (n + HP-1) & ~(HP-1);
    size_t total = huge ? adv + HP : n;
    uint8_t *base = mmap(NULL, total, PROT_READ|PROT_WRITE, MAP_ANONYMOUS|MAP_PRIVATE, -1, 0);
    assert(base != MAP_FAILED);
    uint8_t *p = huge ? (uint8_t *)(((uintptr_t)base + HP-1) & ~(HP-1)) : base;
    if (madvise(p, huge ? adv : n, huge ? MADV_HUGEPAGE : MADV_NOHUGEPAGE)) abort();
    job jobs[MAXT] = {0};
    pthread_t th[MAXT];
    if (pthread_barrier_init(&barrier, NULL, t)) abort();
    for (int i = 0; i < t; ++i) {
        size_t l = n/4096*i/t*4096, r = n/4096*(i+1)/t*4096;
        jobs[i].ptr = p+l;
        jobs[i].bytes = r-l;
        if (pthread_create(&th[i], NULL, fill, &jobs[i])) abort();
    }
    long count = 0;
    uint64_t peak[3] = {0};
    for (int i = 0; i < t; ++i) {
        if (pthread_join(th[i], NULL)) abort();
        count += jobs[i].faults;
        result ^= jobs[i].sum;
        for (int j=0; j < 3; j++)
            if (peak[j] < jobs[i].elapsed[j]) peak[j] = jobs[i].elapsed[j];
    }
    pthread_barrier_destroy(&barrier);
    uint64_t a = ns();
    if (munmap(base, total)) abort();
    uint64_t b = ns();
    printf("%s %zu %d %lu %lu %lu %lu %ld\n", huge ? "thp" : "base", mib, t,
           peak[0], peak[1], peak[2], b-a, count);
}

int main(int argc, char **argv) {
    if (argc != 4 || sizeof(line) != 64) return 2;
    int first = atoi(argv[1]), other = atoi(argv[2]), reps = atoi(argv[3]);
    cpu_set_t original;
    if (sched_getaffinity(0, sizeof(original), &original)) return 3;
    int counts[] = {1,2,3,4,6,10,20};
    for (int rep = 0; rep < reps; rep++) {
        pin(first);
        clock_probe();
        handoff_probe(other);
        for (size_t size = 16; size <= 65536; size *= 8) latency_probe(size);
        if (sched_setaffinity(0, sizeof(original), &original)) abort();
        for (size_t k = 0; k < sizeof(counts)/sizeof(counts[0]); k++) {
            int t = counts[k];
            for (int i = 0; i < 5; ++i) spawn_probe(t);
            for (int mode = 0; mode < 2; ++mode) {
                int h = (mode + rep) % 2;
                wake_probe(t, h);
                pages(2, t, h);
                pages(16, t, h);
                pages(96, t, h);
            }
        }
        fflush(stdout);
    }
}
