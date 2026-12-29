// Single-ticket handoffs adapted from a736602b's independent_i9/probe.c.
// Linux/x86-64. The process and all workers stay alive through both clocks.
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

#define MUST(expr)                                                             \
  do {                                                                         \
    if (!(expr)) {                                                             \
      fprintf(stderr, "signal check at %d failed: %s\n", __LINE__, #expr);      \
      exit(1);                                                                 \
    }                                                                          \
  } while (0)

typedef unsigned long U;
_Static_assert(sizeof(U) == 8, "64-bit words required");
enum { MAX_WORKERS = 20, MAX_TICKETS = 65536, EVERY = 200 };
enum policy { SIGNAL, BROADCAST, DIRECT };
static enum policy mode;
static int n, iterations, lane[MAX_WORKERS], lanes, warm;
static pthread_mutex_t mutex = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t change = PTHREAD_COND_INITIALIZER;
static pthread_cond_t work[MAX_WORKERS];

// Protected by mutex except after join. 'waiting' counts calls into
// pthread_cond_wait which have not returned with the mutex. It includes
// waiters in the process of reacquiring the mutex after a broadcast.
static int waiting, head, tail, done, committed, stop;
static U returns, bursts, jobs[MAX_WORKERS], result[2 * MAX_TICKETS];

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
  return t.tv_sec * 1000000000ul + t.tv_nsec;
}

static U micros(struct rusage r) {
  return (r.ru_utime.tv_sec + r.ru_stime.tv_sec) * 1000000ul +
         r.ru_utime.tv_usec + r.ru_stime.tv_usec;
}

static void pin(int c) {
  cpu_set_t mask;
  CPU_ZERO(&mask);
  CPU_SET(c, &mask);
  MUST(!sched_setaffinity(0, sizeof mask, &mask));
  MUST(sched_getcpu() == c);
}

static U seed(int j) { return j < warm ? j + 1 : j + 1 - warm; }

static void *worker(void *arg) {
  int id = (int)(intptr_t)arg;
  int cpu = lane[id % lanes];
  pin(cpu);
  pthread_cond_t *cv = &work[mode == DIRECT ? id : 0];
  MUST(!pthread_mutex_lock(&mutex));
  for (;;) {
    while (!stop && (head == tail || (mode == DIRECT && head % n != id))) {
      if (++waiting == n)
        MUST(!pthread_cond_signal(&change));
      MUST(!pthread_cond_wait(cv, &mutex));
      --waiting;
      ++returns;
    }
    if (stop)
      break;
    int j = head++;
    MUST(!pthread_mutex_unlock(&mutex));
    U value = seed(j);
    for (int i = 0; i < iterations; ++i)
      __asm__ volatile("imulq $3, %0" : "+r"(value) : : "cc");
    MUST(!pthread_mutex_lock(&mutex));
    MUST(!result[j]);
    result[j] = value;
    while (committed < tail && result[committed])
      ++committed;
    ++done;
    ++jobs[id];
  }
  MUST(!pthread_mutex_unlock(&mutex));
  MUST(sched_getcpu() == cpu);
  return NULL;
}

// One outstanding ticket. The issuer holds mutex at entry and return.
static void issue(int end) {
  while (tail < end) {
    int j = tail++;
    if (mode == BROADCAST)
      MUST(!pthread_cond_broadcast(&work[0]));
    else
      MUST(!pthread_cond_signal(&work[mode == DIRECT ? j % n : 0]));
    ++bursts;
    while (done != tail || waiting != n)
      MUST(!pthread_cond_wait(&change, &mutex));
  }
}

int main(int argc, char **argv) {
  MUST(argc >= 8 && argc <= MAX_WORKERS + 7);
  if (!strcmp(argv[1], "signal"))
    mode = SIGNAL;
  else if (!strcmp(argv[1], "broadcast"))
    mode = BROADCAST;
  else {
    MUST(!strcmp(argv[1], "direct")); // distinct targeted-wakeup diagnostic
    mode = DIRECT;
  }
  iterations = integer(argv[2], 1, 1 << 20);
  n = integer(argv[3], 1, MAX_WORKERS);
  int count = integer(argv[4], 1, MAX_TICKETS);
  warm = integer(argv[5], 0, MAX_TICKETS);
  int observer = integer(argv[6], 0, 2);
  lanes = argc - 7;
  MUST(lanes <= n);
  cpu_set_t available;
  MUST(!sched_getaffinity(0, sizeof available, &available));
  for (int i = 0; i < lanes; ++i) {
    lane[i] = integer(argv[i + 7], 0, CPU_SETSIZE - 1);
    MUST(CPU_ISSET(lane[i], &available));
    CPU_CLR(lane[i], &available);
  }
  pin(lane[0]);
  int total = warm + count;
  memset(result, 0, total * sizeof result[0]);
  pthread_t threads[MAX_WORKERS];
  int queues = mode == DIRECT ? n : 1;
  for (int i = 0; i < queues; ++i)
    MUST(!pthread_cond_init(&work[i], NULL));
  for (int i = 0; i < n; ++i)
    MUST(!pthread_create(&threads[i], NULL, worker, (void *)(intptr_t)i));
  MUST(!pthread_mutex_lock(&mutex));
  while (waiting != n)
    MUST(!pthread_cond_wait(&change, &mutex));
  issue(warm);
  MUST(head == warm && committed == warm && bursts == (U)warm &&
       returns >= (U)warm);
  returns = bursts = 0;
  memset(jobs, 0, sizeof jobs);

  struct rusage a, b;
  U stamps = 0, longest = 0;
  MUST(!getrusage(RUSAGE_SELF, &a));
  U c = now(CLOCK_PROCESS_CPUTIME_ID);
  U m = now(CLOCK_MONOTONIC);
  U w = now(CLOCK_MONOTONIC_RAW);
  if (!observer)
    issue(total);
  else {
    U previous = w;
    int step = observer == 1 ? EVERY : 1;
    while (tail < total) {
      int target = tail + step;
      issue(target < total ? target : total);
      U stamp = now(CLOCK_MONOTONIC_RAW);
      ++stamps;
      if (stamp - previous > longest)
        longest = stamp - previous;
      previous = stamp;
    }
  }
  w = now(CLOCK_MONOTONIC_RAW) - w;
  m = now(CLOCK_MONOTONIC) - m;
  c = now(CLOCK_PROCESS_CPUTIME_ID) - c;
  MUST(!getrusage(RUSAGE_SELF, &b));
  U wakes = returns;
  MUST(head == total && done == total && committed == total && waiting == n);
  MUST(bursts == (U)count && wakes >= bursts && longest <= w);
  stop = 1;
  for (int i = 0; i < queues; ++i)
    MUST(!pthread_cond_broadcast(&work[i]));
  MUST(!pthread_mutex_unlock(&mutex));
  MUST(sched_getcpu() == lane[0]);
  U claims = 0;
  for (int i = 0; i < n; ++i) {
    MUST(!pthread_join(threads[i], NULL));
    claims += jobs[i];
  }
  MUST(claims == (U)count);
  // Independent modular exponentiation, including warmup tickets.
  U factor = 1;
  for (U x = 3, k = iterations; k; x *= x, k >>= 1)
    if (k & 1)
      factor *= x;
  U checksum = 0;
  for (int j = 0; j < total; ++j) {
    MUST(result[j] == seed(j) * factor);
    if (j >= warm)
      checksum += result[j];
  }
  printf("%lu %lu %lu %lu %ld %ld %ld %ld %d %lu %lu %lu %lu %lu",
         w, m, c, 1000 * (micros(b) - micros(a)), b.ru_minflt - a.ru_minflt,
         b.ru_majflt - a.ru_majflt, b.ru_nvcsw - a.ru_nvcsw,
         b.ru_nivcsw - a.ru_nivcsw, count, bursts, wakes, checksum, stamps,
         longest);
  for (int i = 0; i < n; ++i)
    printf(" %lu", jobs[i]);
  puts("");
  return 0;
}
