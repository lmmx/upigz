// Independent development control S3: separate cross-CPU wake fraction,
// same-core sibling vs cross-core wake, policy (signal/broadcast/direct),
// and oversubscription on a 4-vCPU host with explicit issuer CPU placement.
#define _GNU_SOURCE
#include <errno.h>
#include <pthread.h>
#include <sched.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>
#include <time.h>

#define MUST(expr) do { if (!(expr)) { \
    fprintf(stderr, "signal_ctrl.c:%d: %s\n", __LINE__, #expr); exit(2); \
} } while (0)

typedef unsigned long U;
_Static_assert(sizeof(U) == 8, "64-bit words required");

enum { MAX_W = 20, MAX_JOBS = 65536, EVERY = 200 };
enum policy_t { POL_SIGNAL, POL_BROADCAST, POL_DIRECT };

static enum policy_t policy;
static int n, iterations, lanes, warm, issuer_cpu, lane[MAX_W];
static pthread_mutex_t mutex = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t change = PTHREAD_COND_INITIALIZER;
static pthread_cond_t work[MAX_W];
static int waiting, head, tail, done, committed, stop;
static U returns_cnt, bursts, claims[MAX_W], result[2 * MAX_JOBS];

static int integer(const char *arg, int lo, int hi) {
    MUST(*arg && !arg[strspn(arg, "0123456789")]);
    errno = 0;
    unsigned long val = strtoul(arg, NULL, 10);
    MUST(!errno && val >= (U)lo && val <= (U)hi);
    return (int)val;
}

static U now(clockid_t id) {
    struct timespec t;
    MUST(!clock_gettime(id, &t));
    return (U)t.tv_sec * 1000000000ul + t.tv_nsec;
}

static U usage_ns(struct rusage r) {
    return 1000ul * ((r.ru_utime.tv_sec + r.ru_stime.tv_sec) * 1000000ul +
                     r.ru_utime.tv_usec + r.ru_stime.tv_usec);
}

static void pin_cpu(int c) {
    cpu_set_t mask;
    CPU_ZERO(&mask);
    CPU_SET(c, &mask);
    MUST(!sched_setaffinity(0, sizeof mask, &mask));
    MUST(sched_getcpu() == c);
}

static U seed_val(int j) { return j < warm ? (U)(j + 1) : (U)(j + 1 - warm); }

static void *worker(void *arg) {
    int id = (int)(intptr_t)arg;
    int cpu = lane[id % lanes];
    pin_cpu(cpu);
    pthread_cond_t *cv = &work[policy == POL_DIRECT ? id : 0];
    MUST(!pthread_mutex_lock(&mutex));
    for (;;) {
        while (!stop && (head == tail || (policy == POL_DIRECT && head % n != id))) {
            if (++waiting == n) MUST(!pthread_cond_signal(&change));
            MUST(!pthread_cond_wait(cv, &mutex));
            --waiting;
            ++returns_cnt;
        }
        if (stop) break;
        int j = head++;
        MUST(!pthread_mutex_unlock(&mutex));
        U val = seed_val(j);
        for (int i = 0; i < iterations; ++i)
            __asm__ volatile("imulq $3, %0" : "+r"(val) : : "cc");
        MUST(!pthread_mutex_lock(&mutex));
        MUST(!result[j]);
        result[j] = val;
        while (committed < tail && result[committed]) ++committed;
        ++done;
        ++claims[id];
    }
    MUST(!pthread_mutex_unlock(&mutex));
    MUST(sched_getcpu() == cpu);
    return NULL;
}

static void issue_to(int end) {
    while (tail < end) {
        int j = tail++;
        if (policy == POL_BROADCAST) MUST(!pthread_cond_broadcast(&work[0]));
        else MUST(!pthread_cond_signal(&work[policy == POL_DIRECT ? j % n : 0]));
        ++bursts;
        while (done != tail || waiting != n)
            MUST(!pthread_cond_wait(&change, &mutex));
    }
}

// Usage: signal_ctrl signal|broadcast|direct K N JOBS WARM OBS ISSUER_CPU WORKER_CPU...
int main(int argc, char **argv) {
    MUST(argc >= 9 && argc <= MAX_W + 8);
    if (!strcmp(argv[1], "signal")) policy = POL_SIGNAL;
    else if (!strcmp(argv[1], "broadcast")) policy = POL_BROADCAST;
    else {
        MUST(!strcmp(argv[1], "direct"));
        policy = POL_DIRECT;
    }
    iterations = integer(argv[2], 1, 1 << 20);
    n = integer(argv[3], 1, MAX_W);
    int count = integer(argv[4], 1, MAX_JOBS);
    warm = integer(argv[5], 0, MAX_JOBS);
    int observer = integer(argv[6], 0, 1);
    issuer_cpu = integer(argv[7], 0, CPU_SETSIZE - 1);
    lanes = argc - 8;
    MUST(lanes >= 1 && lanes <= n);

    cpu_set_t avail;
    MUST(!sched_getaffinity(0, sizeof avail, &avail));
    MUST(CPU_ISSET(issuer_cpu, &avail));
    cpu_set_t worker_seen;
    CPU_ZERO(&worker_seen);
    for (int i = 0; i < lanes; ++i) {
        lane[i] = integer(argv[8 + i], 0, CPU_SETSIZE - 1);
        MUST(CPU_ISSET(lane[i], &avail) && !CPU_ISSET(lane[i], &worker_seen));
        CPU_SET(lane[i], &worker_seen);
    }
    pin_cpu(issuer_cpu);

    int total = warm + count;
    memset(result, 0, (size_t)total * sizeof result[0]);
    int queues = policy == POL_DIRECT ? n : 1;
    for (int i = 0; i < queues; ++i) MUST(!pthread_cond_init(&work[i], NULL));
    pthread_t threads[MAX_W];
    for (int i = 0; i < n; ++i)
        MUST(!pthread_create(&threads[i], NULL, worker, (void *)(intptr_t)i));

    MUST(!pthread_mutex_lock(&mutex));
    while (waiting != n) MUST(!pthread_cond_wait(&change, &mutex));
    issue_to(warm);
    MUST(head == warm && committed == warm && bursts == (U)warm && returns_cnt >= (U)warm);
    returns_cnt = bursts = 0;
    memset(claims, 0, sizeof claims);

    struct rusage a, b;
    U stamps = 0, longest = 0;
    MUST(!getrusage(RUSAGE_SELF, &a));
    U c = now(CLOCK_PROCESS_CPUTIME_ID);
    U ic = now(CLOCK_THREAD_CPUTIME_ID);
    U m = now(CLOCK_MONOTONIC);
    U w = now(CLOCK_MONOTONIC_RAW);
    if (!observer) {
        issue_to(total);
    } else {
        U prev = w;
        while (tail < total) {
            int target = tail + EVERY;
            issue_to(target < total ? target : total);
            U stamp = now(CLOCK_MONOTONIC_RAW);
            ++stamps;
            if (stamp - prev > longest) longest = stamp - prev;
            prev = stamp;
        }
    }
    w = now(CLOCK_MONOTONIC_RAW) - w;
    m = now(CLOCK_MONOTONIC) - m;
    ic = now(CLOCK_THREAD_CPUTIME_ID) - ic;
    c = now(CLOCK_PROCESS_CPUTIME_ID) - c;
    MUST(!getrusage(RUSAGE_SELF, &b));
    U wakes_out = returns_cnt;
    MUST(head == total && done == total && committed == total && waiting == n);
    MUST(bursts == (U)count && wakes_out >= bursts && longest <= w && ic <= c);

    stop = 1;
    for (int i = 0; i < queues; ++i) MUST(!pthread_cond_broadcast(&work[i]));
    MUST(!pthread_mutex_unlock(&mutex));
    MUST(sched_getcpu() == issuer_cpu);

    U claims_sum = 0;
    for (int i = 0; i < n; ++i) {
        MUST(!pthread_join(threads[i], NULL));
        claims_sum += claims[i];
    }
    for (int i = 0; i < queues; ++i) MUST(!pthread_cond_destroy(&work[i]));
    MUST(claims_sum == (U)count);
    U factor = 1;
    for (U x = 3, k = (U)iterations; k; x *= x, k >>= 1)
        if (k & 1) factor *= x;
    U checksum = 0;
    for (int j = 0; j < total; ++j) {
        MUST(result[j] == seed_val(j) * factor);
        if (j >= warm) checksum += result[j];
    }
    MUST(usage_ns(b) >= usage_ns(a));
    printf("%lu %lu %lu %lu %ld %ld %ld %ld %d %lu %lu %lu %lu %lu %lu",
           w, m, c, usage_ns(b) - usage_ns(a),
           b.ru_minflt - a.ru_minflt, b.ru_majflt - a.ru_majflt,
           b.ru_nvcsw - a.ru_nvcsw, b.ru_nivcsw - a.ru_nivcsw,
           count, bursts, wakes_out, checksum, stamps, longest, ic);
    for (int i = 0; i < n; ++i) printf(" %lu", claims[i]);
    puts("");
    return 0;
}
