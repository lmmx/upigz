// No decoder and no input files. Each trial touches previously unmapped pages.
// k=0 means distinct huge pages. k=1 means disjoint addresses in the same page.
#define _GNU_SOURCE
#include <assert.h>
#include <errno.h>
#include <inttypes.h>
#include <pthread.h>
#include <sched.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/mman.h>
#include <sys/resource.h>
#include <time.h>

enum { HP = 2 << 20, STEPS = 32, ROUNDS = 7, MAXT = 4 };
static int cpus[MAXT];
static const int offsets[] = { 0, 16, 32, 48, 64, 80, 96, 128, 160, 192, 256, 384, 512 };
static pthread_barrier_t sync_point;
static atomic_uint_fast64_t next;
static int team, shared, delay;
static volatile unsigned char *output;

struct result {
    uint64_t start, elapsed;
    long faults;
};
static struct result records[MAXT][STEPS];

static uint64_t now(void) {
    struct timespec t;
    if (clock_gettime(CLOCK_MONOTONIC_RAW, &t)) abort();
    return t.tv_sec * 1000000000ull + t.tv_nsec;
}

static long faults(void) {
    struct rusage u;
    if (getrusage(RUSAGE_THREAD, &u)) abort();
    return u.ru_minflt;
}

static void wait_at_barrier(void) {
    int v = pthread_barrier_wait(&sync_point);
    if (v != 0 && v != PTHREAD_BARRIER_SERIAL_THREAD) abort();
}

static void *write_pages(void *arg) {
    int id = *(int *)arg;
    cpu_set_t set;
    CPU_ZERO(&set);
    CPU_SET(cpus[id], &set);
    if (sched_setaffinity(0, sizeof(set), &set)) abort();
    faults();
    now();
    for (int i = 0; i < STEPS; ++i) {
        int page = shared ? i : i*team+id;
        size_t off = (size_t)page*HP + (size_t)id*HP/MAXT;
        wait_at_barrier();
        if (!id) atomic_store(&next, now()+50000);
        wait_at_barrier();
        uint64_t deadline = atomic_load(&next) + (id ? delay*1000 : 0);
        long f = faults();
        uint64_t a;
        do { a = now(); } while (a < deadline);
        output[off] = (unsigned char)(id + 1);
        uint64_t b = now();
        records[id][i] = (struct result){a, b-a, faults()-f};
    }
    return NULL;
}

static long huge_kib(void) {
    FILE *f = fopen("/proc/self/smaps_rollup", "r");
    if (!f) abort();
    char line[512];
    long x = -1;
    while (fgets(line, sizeof(line), f))
        if (sscanf(line, "AnonHugePages: %ld kB", &x) == 1) break;
    fclose(f);
    if (x < 0) abort();
    return x;
}

static void experiment(int rep, int n, int common, int us) {
    team = n;
    shared = common;
    delay = us;
    size_t bytes = (common ? 1 : n)*(size_t)STEPS*HP;
    void *p = mmap(NULL, bytes+HP, PROT_READ|PROT_WRITE, MAP_PRIVATE|MAP_ANONYMOUS, -1, 0);
    if (p == MAP_FAILED) abort();
    uintptr_t aligned = ((uintptr_t)p + HP-1) & ~(uintptr_t)(HP-1);
    if (madvise((void *)aligned, bytes, MADV_HUGEPAGE)) abort();
    output = (volatile unsigned char *)aligned;
    long before = huge_kib();
    if (pthread_barrier_init(&sync_point, NULL, team)) abort();
    pthread_t threads[MAXT];
    int ids[MAXT] = {0,1,2,3};
    for (int j = 0; j < n; ++j)
        if (pthread_create(&threads[j], NULL, write_pages, ids+j)) abort();
    for (int j = 0; j < n; ++j)
        if (pthread_join(threads[j], NULL)) abort();
    if (pthread_barrier_destroy(&sync_point)) abort();
    long acquired = huge_kib()-before;
    for (int i = 0; i < STEPS; ++i) {
        for (int j = 0; j < n; ++j) {
            size_t page = common ? i : i*n+j;
            assert(output[page*HP+(size_t)j*HP/MAXT] == j+1);
            struct result x = records[j][i];
            printf("%d %d %d %d %d %d %ld %" PRId64 " %" PRIu64 " %ld\n",
                   rep, n, common, us, i, j, acquired, (int64_t)x.start-(int64_t)records[0][i].start,
                   x.elapsed, x.faults);
        }
    }
    if (munmap(p, bytes+HP)) abort();
}

int main(int argc, char **argv) {
    if (argc != MAXT+1) return 2;
    for (int i = 0; i < MAXT; ++i) {
        cpus[i] = atoi(argv[i+1]);
        if (cpus[i] < 0 || cpus[i] >= CPU_SETSIZE) return 2;
        for (int j = 0; j < i; ++j) if (cpus[i] == cpus[j]) return 2;
    }
    const int k = sizeof(offsets)/sizeof(*offsets);
    for (int r = 0; r < ROUNDS; ++r) {
        experiment(r, 1, 0, 0);
        for (int t = 0; t < MAXT-1; ++t) {
            int n = 2+(t+r)%(MAXT-1);
            experiment(r, n, 0, 0);
            for (int j = 0; j < k; ++j) {
                int ix = ((r%2 ? k-1-j : j)+5*r)%k;
                experiment(r, n, 1, offsets[ix]);
            }
        }
    }
    return fflush(stdout) == 0 ? 0 : 1;
}
