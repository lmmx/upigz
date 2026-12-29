// Disjoint composition test. Reuse the verified cache cycle without a second
// implementation or changes to the development binary.
#define main standalone_cache_main
#include "cache/chase.c"
#undef main

// The issuer waits after one signal or one team-sized broadcast burst.
// The mutex also protects ordered publication. Keep every ticket observable.
enum { HISTORY = 32768, MAX_JOBS = 8192 };
enum policy { SINGLE, OUTSIDE, INSIDE, ALLOCATE };
static enum policy policy;
static int lanes, iterations, count, prime, done, head, tail, waiting, prefix, stop;
static U claims[MAX], products[MAX_JOBS], wakes, starts, completed;
static unsigned char (*src)[HISTORY], (*dst)[HISTORY];
static pthread_cond_t available = PTHREAD_COND_INITIALIZER;
static pthread_cond_t changed = PTHREAD_COND_INITIALIZER;
static pthread_mutex_t mutex = PTHREAD_MUTEX_INITIALIZER;

__attribute__((noinline)) static void save(int j, unsigned char *stage) {
    memcpy(stage, src[j], HISTORY);
    __asm__ volatile("" : : "r"(stage) : "memory");
    memcpy(dst[j], stage, HISTORY);
}

static void *serve(void *arg) {
    struct lane *p = arg;
    build(p);
    warm(p);
    unsigned char scratch[HISTORY];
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
        U val = j+1;
        for (int i = 0; i < iterations; ++i)
            __asm__ volatile("imulq $3, %0" : "+r"(val) : : "cc");
        const volatile U *chain = p->chain;
        U x = 0;
        U i = 0;
        for (; i < steps; ++i) x = chain[x];
        CHECK(x == 0);
        if (policy == OUTSIDE) save(j, scratch);
        CHECK(!pthread_mutex_lock(&mutex));
        CHECK(!products[j]);
        products[j] = val;
        while (prefix < tail && products[prefix]) {
            if (policy == INSIDE) save(prefix, scratch);
            if (policy == ALLOCATE) {
                unsigned char *mem = malloc(HISTORY);
                CHECK(mem);
                save(prefix, mem);
                free(mem);
            }
            ++prefix;
        }
        completed += i;
        ++claims[p->id];
        ++done;
    }
    CHECK(!pthread_mutex_unlock(&mutex));
    CHECK(sched_getcpu() == p->cpu);
    return NULL;
}

static void issue(int end) {
    while (tail < end) {
        ++starts;
        tail += policy == SINGLE ? 1 : n;
        if (policy == SINGLE) CHECK(!pthread_cond_signal(&available));
        else CHECK(!pthread_cond_broadcast(&available));
        while (done != tail || waiting != n)
            CHECK(!pthread_cond_wait(&changed, &mutex));
        CHECK(prefix == tail);
    }
}

// mix policy backing workers K measured warm seed tours CPU...
int main(int argc, char **argv) {
    CHECK(argc >= 10 && argc <= 9+MAX && sysconf(_SC_PAGESIZE) == 4096);
    if (!strcmp(argv[1], "single")) policy = SINGLE;
    else if (!strcmp(argv[1], "outside")) policy = OUTSIDE;
    else if (!strcmp(argv[1], "inside")) policy = INSIDE;
    else if (!strcmp(argv[1], "allocate")) policy = ALLOCATE;
    else return 2;
    huge = !strcmp(argv[2], "huge");
    CHECK(huge || !strcmp(argv[2], "base"));
    n = number(argv[3], MAX);
    iterations = number(argv[4], 1u<<20);
    count = number(argv[5], MAX_JOBS);
    prime = number(argv[6], MAX_JOBS);
    seed = number(argv[7], INT_MAX);
    nodes = 128 * 16;
    bytes = huge ? HP : 128 * 1024;
    steps = nodes * number(argv[8], 16);
    lanes = argc - 9;
    int total = count + prime;
    CHECK(n >= lanes && count && iterations && seed && total <= MAX_JOBS);
    CHECK(policy == SINGLE || (count % n == 0 && prime % n == 0));
    cpu_set_t allowed, mask;
    CHECK(!sched_getaffinity(0, sizeof allowed, &allowed));
    for (int i = 0; i < n; ++i) {
        team[i].id = i;
        int c = team[i].cpu = number(argv[9+i%lanes], CPU_SETSIZE-1);
        if (i < lanes) {
            CHECK(CPU_ISSET(c, &allowed));
            CPU_CLR(c, &allowed);
        }
    }
    CPU_ZERO(&mask);
    CPU_SET(team[0].cpu, &mask);
    CHECK(!sched_setaffinity(0, sizeof mask, &mask));
    if (policy != SINGLE) {
        src = malloc(total * sizeof *src);
        dst = malloc(total * sizeof *dst);
        CHECK(src && dst);
        for (int j = 0; j < total; ++j)
            for (int k = 0; k < HISTORY; ++k)
                src[j][k] = (j*13+k*7+j/256+seed)%251;
        memset(dst, 255, total*sizeof *dst);
    }
    pthread_t pool[MAX];
    for (int i = 0; i < n; ++i)
        CHECK(!pthread_create(&pool[i], NULL, serve, team+i));
    CHECK(!pthread_mutex_lock(&mutex));
    while (waiting < n) CHECK(!pthread_cond_wait(&changed, &mutex));
    U backing = check_backing();
    issue(prime);
    memset(claims, 0, sizeof claims);
    starts = completed = wakes = 0;
    struct rusage a, b;
    CHECK(!getrusage(RUSAGE_SELF, &a));
    U cpu = now(CLOCK_PROCESS_CPUTIME_ID), m = now(CLOCK_MONOTONIC);
    U w = now(CLOCK_MONOTONIC_RAW);
    issue(total);
    w = now(CLOCK_MONOTONIC_RAW) - w;
    m = now(CLOCK_MONOTONIC) - m;
    cpu = now(CLOCK_PROCESS_CPUTIME_ID) - cpu;
    CHECK(!getrusage(RUSAGE_SELF, &b));
    U returns = wakes;
    CHECK(head == total && prefix == total && waiting == n);
    CHECK(backing == check_backing() && sched_getcpu() == team[0].cpu);
    stop = 1;
    CHECK(!pthread_cond_broadcast(&available));
    CHECK(!pthread_mutex_unlock(&mutex));
    U jobs = 0, factor = 1, checksum = 0;
    for (int i = 0; i < n; ++i) {
        CHECK(!pthread_join(pool[i], NULL));
        jobs += claims[i];
        CHECK(!munmap(team[i].reservation, bytes+3*HP));
    }
    for (U k = iterations, x = 3; k; k >>= 1, x *= x)
        if (k&1) factor *= x;
    for (int j = 0; j < total; ++j) {
        CHECK(products[j] == (j+1)*factor);
        if (j >= prime) checksum += products[j];
    }
    if (policy != SINGLE) CHECK(!memcmp(src, dst, total*sizeof *src));
    free(src);
    free(dst);
    CHECK(jobs == (U)count && usage_ns(b) >= usage_ns(a));
    printf("%lu %lu %lu %lu %ld %ld %ld %ld %lu %lu %lu %lu %lu %lu",
           w, m, cpu, usage_ns(b)-usage_ns(a), b.ru_minflt-a.ru_minflt,
           b.ru_majflt-a.ru_majflt, b.ru_nvcsw-a.ru_nvcsw, b.ru_nivcsw-a.ru_nivcsw,
           jobs, starts, returns, checksum, completed, backing);
    for (int i = 0; i < n; ++i) printf(" %lu", claims[i]);
    puts("");
    return 0;
}
