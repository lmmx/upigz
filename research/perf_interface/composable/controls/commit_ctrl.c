// Independent development control S4: separate inherent staging work,
// out-of-lock vs in-lock allocation, serialized commit exclusion,
// concurrent memory-bandwidth CPU inflation, and SMT sibling packing.
#define _GNU_SOURCE
#include <errno.h>
#include <limits.h>
#include <pthread.h>
#include <sched.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>
#include <time.h>

#define CHECK(test) do { if (!(test)) { \
    fprintf(stderr, "commit_ctrl.c:%d: %s\n", __LINE__, #test); exit(2); \
} } while (0)

typedef unsigned long U;
_Static_assert(sizeof(U) == 8, "64-bit words required");

enum { MAX_W = 8, MAX_JOBS = 4096, MAX_STAGE = 131072 };
enum policy_t { POL_OUTSIDE, POL_OUTSIDE_ALLOC, POL_INSIDE, POL_INSIDE_ALLOC };

static enum policy_t policy;
static int n, lanes, iterations, count, prime, lane[MAX_W];
static U stage_bytes, seed;
static unsigned char *src_buf, *dst_buf;
static pthread_mutex_t mutex = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t available = PTHREAD_COND_INITIALIZER;
static pthread_cond_t changed = PTHREAD_COND_INITIALIZER;
static int head, tail, done, waiting, prefix, stop;
static U wakes, bursts, allocs_done, claims[MAX_W], products[MAX_JOBS];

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

static void pin_cpu(int c) {
    cpu_set_t mask;
    CPU_ZERO(&mask);
    CPU_SET(c, &mask);
    CHECK(!sched_setaffinity(0, sizeof mask, &mask));
    CHECK(sched_getcpu() == c);
}

__attribute__((noinline)) static void copy_stage(int j, unsigned char *scratch) {
    if (!stage_bytes) return;
    unsigned char *s = src_buf + (size_t)j * stage_bytes;
    unsigned char *d = dst_buf + (size_t)j * stage_bytes;
    memcpy(scratch, s, stage_bytes);
    __asm__ volatile("" : : "r"(scratch) : "memory");
    memcpy(d, scratch, stage_bytes);
}

__attribute__((noinline)) static void alloc_and_stage(int j) {
    size_t sz = stage_bytes ? (size_t)stage_bytes : 64u;
    unsigned char *mem = malloc(sz);
    CHECK(mem);
    if (stage_bytes) {
        copy_stage(j, mem);
    } else {
        mem[0] = (unsigned char)(j & 0xff);
        __asm__ volatile("" : : "r"(mem) : "memory");
        CHECK(mem[0] == (unsigned char)(j & 0xff));
    }
    free(mem);
}

static void *worker(void *arg) {
    int id = (int)(intptr_t)arg;
    int cpu = lane[id % lanes];
    pin_cpu(cpu);
    unsigned char *scratch = malloc(stage_bytes ? (size_t)stage_bytes : 64u);
    CHECK(scratch);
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
        U local_alloc = 0;
        if (policy == POL_OUTSIDE) {
            copy_stage(j, scratch);
        } else if (policy == POL_OUTSIDE_ALLOC) {
            alloc_and_stage(j);
            local_alloc = 1;
        }
        CHECK(!pthread_mutex_lock(&mutex));
        CHECK(!products[j]);
        products[j] = val;
        allocs_done += local_alloc;
        while (prefix < tail && products[prefix]) {
            if (policy == POL_INSIDE) {
                copy_stage(prefix, scratch);
            } else if (policy == POL_INSIDE_ALLOC) {
                alloc_and_stage(prefix);
                ++allocs_done;
            }
            ++prefix;
        }
        ++claims[id];
        ++done;
    }
    CHECK(!pthread_mutex_unlock(&mutex));
    free(scratch);
    CHECK(sched_getcpu() == cpu);
    return NULL;
}

static void issue_bursts(int end) {
    while (tail < end) {
        ++bursts;
        tail += n;
        if (n == 1) CHECK(!pthread_cond_signal(&available));
        else CHECK(!pthread_cond_broadcast(&available));
        while (done != tail || waiting != n)
            CHECK(!pthread_cond_wait(&changed, &mutex));
        CHECK(prefix == tail);
    }
}

// Usage: commit_ctrl outside|outside_alloc|inside|inside_alloc N K STAGE_BYTES JOBS WARM SEED CPU...
int main(int argc, char **argv) {
    CHECK(argc >= 9 && argc <= 8 + MAX_W);
    if (!strcmp(argv[1], "outside")) policy = POL_OUTSIDE;
    else if (!strcmp(argv[1], "outside_alloc")) policy = POL_OUTSIDE_ALLOC;
    else if (!strcmp(argv[1], "inside")) policy = POL_INSIDE;
    else if (!strcmp(argv[1], "inside_alloc")) policy = POL_INSIDE_ALLOC;
    else return 2;

    n = (int)number(argv[2], MAX_W);
    iterations = (int)number(argv[3], 1u << 20);
    stage_bytes = number(argv[4], MAX_STAGE);
    count = (int)number(argv[5], MAX_JOBS);
    prime = (int)number(argv[6], MAX_JOBS);
    seed = number(argv[7], INT_MAX);
    lanes = argc - 8;
    int total = count + prime;
    CHECK(n >= 1 && lanes >= 1 && lanes <= n && iterations > 0 && seed > 0);
    CHECK(count > 0 && total <= MAX_JOBS && count % n == 0 && prime % n == 0);
    CHECK(stage_bytes == 0 || stage_bytes == 32768 || stage_bytes == 131072);

    cpu_set_t avail;
    CHECK(!sched_getaffinity(0, sizeof avail, &avail));
    for (int i = 0; i < lanes; ++i) {
        lane[i] = (int)number(argv[8 + i], CPU_SETSIZE - 1);
        CHECK(CPU_ISSET(lane[i], &avail));
        CPU_CLR(lane[i], &avail);
    }
    pin_cpu(lane[0]);

    if (stage_bytes) {
        src_buf = malloc((size_t)total * stage_bytes);
        dst_buf = malloc((size_t)total * stage_bytes);
        CHECK(src_buf && dst_buf);
        for (int j = 0; j < total; ++j) {
            unsigned char *row = src_buf + (size_t)j * stage_bytes;
            for (U k = 0; k < stage_bytes; ++k)
                row[k] = (unsigned char)((j * 13u + k * 7u + (U)(j / 256) + seed) % 251u);
        }
        memset(dst_buf, 255, (size_t)total * stage_bytes);
    }

    pthread_t pool[MAX_W];
    for (int i = 0; i < n; ++i)
        CHECK(!pthread_create(&pool[i], NULL, worker, (void *)(intptr_t)i));

    CHECK(!pthread_mutex_lock(&mutex));
    while (waiting < n) CHECK(!pthread_cond_wait(&changed, &mutex));
    issue_bursts(prime);
    memset(claims, 0, sizeof claims);
    bursts = wakes = allocs_done = 0;

    struct rusage a, b;
    CHECK(!getrusage(RUSAGE_SELF, &a));
    U cpu = now(CLOCK_PROCESS_CPUTIME_ID);
    U mono = now(CLOCK_MONOTONIC);
    U wall = now(CLOCK_MONOTONIC_RAW);
    issue_bursts(total);
    wall = now(CLOCK_MONOTONIC_RAW) - wall;
    mono = now(CLOCK_MONOTONIC) - mono;
    cpu = now(CLOCK_PROCESS_CPUTIME_ID) - cpu;
    CHECK(!getrusage(RUSAGE_SELF, &b));
    U returns_out = wakes;
    U allocs_out = allocs_done;
    CHECK(head == total && prefix == total && waiting == n && sched_getcpu() == lane[0]);

    stop = 1;
    CHECK(!pthread_cond_broadcast(&available));
    CHECK(!pthread_mutex_unlock(&mutex));

    U jobs_sum = 0;
    for (int i = 0; i < n; ++i) {
        CHECK(!pthread_join(pool[i], NULL));
        jobs_sum += claims[i];
    }
    U factor = 1;
    for (U k = (U)iterations, x = 3; k; k >>= 1, x *= x)
        if (k & 1) factor *= x;
    U checksum = 0;
    for (int j = 0; j < total; ++j) {
        CHECK(products[j] == (U)(j + 1) * factor);
        if (j >= prime) checksum += products[j];
    }
    if (stage_bytes) {
        CHECK(!memcmp(src_buf, dst_buf, (size_t)total * stage_bytes));
        free(src_buf);
        free(dst_buf);
    }
    U expected_allocs = (policy == POL_OUTSIDE_ALLOC || policy == POL_INSIDE_ALLOC) ? (U)count : 0;
    CHECK(jobs_sum == (U)count && bursts == (U)(count / n) && returns_out >= bursts);
    CHECK(allocs_out == expected_allocs && usage_ns(b) >= usage_ns(a));

    printf("%lu %lu %lu %lu %ld %ld %ld %ld %lu %lu %lu %lu %lu",
           wall, mono, cpu, usage_ns(b) - usage_ns(a),
           b.ru_minflt - a.ru_minflt, b.ru_majflt - a.ru_majflt,
           b.ru_nvcsw - a.ru_nvcsw, b.ru_nivcsw - a.ru_nivcsw,
           jobs_sum, bursts, returns_out, checksum, allocs_out);
    for (int i = 0; i < n; ++i) printf(" %lu", claims[i]);
    puts("");
    return 0;
}
