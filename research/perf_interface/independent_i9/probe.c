// One child per observation. No decoder, external data or per-lock clocks.
#define _GNU_SOURCE
#include <pthread.h>
#include <sched.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/resource.h>
#include <time.h>

#define CHECK(x)                                                               \
  do {                                                                         \
    if (!(x)) {                                                                \
      fprintf(stderr, "check failed at %d: %s\n", __LINE__, #x);               \
      abort();                                                                 \
    }                                                                          \
  } while (0)
typedef unsigned long U;
enum { MAX = 20, JOBS = 800, HISTORY = 32768, HP = 2097152, BYTES = 40 * HP };
static int n, cpu[MAX], mode, size;
enum { SIGNAL, ALL, PRIVATE, LOCKED, ALLOC, CHASE, BASE, HUGE };
static pthread_barrier_t barrier;
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t work = PTHREAD_COND_INITIALIZER,
                      change = PTHREAD_COND_INITIALIZER;
static int head, tail, done, sleeping, next, stop, returns, starts;
static unsigned char *mapping, source[JOBS][HISTORY], target[JOBS][HISTORY];
static U result[JOBS], sums[MAX], *chain[MAX], counts[MAX];

static U ns(clockid_t id) {
  struct timespec t;
  CHECK(!clock_gettime(id, &t));
  return t.tv_sec * 1000000000ul + t.tv_nsec;
}
static struct rusage usage(void) {
  struct rusage r;
  CHECK(!getrusage(RUSAGE_SELF, &r));
  return r;
}
static void sync_all(void) {
  int r = pthread_barrier_wait(&barrier);
  CHECK(!r || r == PTHREAD_BARRIER_SERIAL_THREAD);
}
static void pin(int c) {
  cpu_set_t s;
  CPU_ZERO(&s);
  CPU_SET(c, &s);
  CHECK(!sched_setaffinity(0, sizeof s, &s));
  CHECK(sched_getcpu() == c);
}
static U product(U x) {
  for (int i = 0; i < size; i++)
    __asm__ volatile("imulq $3, %0" : "+r"(x) : : "cc");
  return x;
}
// Keep the allocation observable even under optimization.
__attribute__((noinline)) static void save(int j, unsigned char *p) {
  memcpy(p, source[j], HISTORY);
  __asm__ volatile("" : : "r"(p) : "memory");
  memcpy(target[j], p, HISTORY);
}
static void jobs(void) {
  unsigned char scratch[HISTORY];
  CHECK(!pthread_mutex_lock(&lock));
  for (;;) {
    while (head == tail && !stop) {
      ++sleeping;
      if (sleeping == n)
        CHECK(!pthread_cond_signal(&change));
      CHECK(!pthread_cond_wait(&work, &lock));
      --sleeping;
      ++returns;
    }
    if (stop)
      break;
    int j = head++;
    CHECK(!pthread_mutex_unlock(&lock));
    U v = product(j + 1);
    if (mode == PRIVATE)
      save(j, scratch);
    CHECK(!pthread_mutex_lock(&lock));
    CHECK(!result[j]);
    result[j] = v;
    // A completion can drain several ready jobs, strictly in ticket order.
    while (next < tail && result[next]) {
      if (mode == LOCKED)
        save(next, scratch);
      if (mode == ALLOC) {
        unsigned char *p = malloc(HISTORY);
        CHECK(p);
        save(next, p);
        free(p);
      }
      next++;
    }
    done++;
  }
  CHECK(!pthread_mutex_unlock(&lock));
}
static void wait_idle(void) {
  while (sleeping != n)
    CHECK(!pthread_cond_wait(&change, &lock));
}
static void issue(void) {
  // Enter with the mutex and all workers waiting. Restore that state per burst.
  while (tail < JOBS) {
    tail += mode < PRIVATE ? 1 : n;
    if (mode == SIGNAL)
      CHECK(!pthread_cond_signal(&work));
    else
      CHECK(!pthread_cond_broadcast(&work));
    starts++;
    while (done != tail || sleeping != n)
      CHECK(!pthread_cond_wait(&change, &lock));
  }
}
static void init_chain(int id) {
  // Random single cycle by insertion. Each node occupies one cache line.
  U nodes = size * 1024ul / 64, seed = id + 17;
  U *a = chain[id] = aligned_alloc(64, nodes * 64);
  CHECK(a);
  a[0] = 0;
  for (U j = 1; j < nodes; j++) {
    seed = seed * 6364136223846793005ul + 1;
    U k = (seed >> 16) % j;
    a[j * 8] = a[k * 8];
    a[k * 8] = j * 8;
  }
  U x = 0;
  for (U i = 1; i <= nodes; i++) {
    x = a[x];
    CHECK((x == 0) == (i == nodes));
  }
}
static void *worker(void *arg) {
  int id = (int)(intptr_t)arg;
  pin(cpu[id]);
  if (mode == -1) {
    U begin = ns(CLOCK_MONOTONIC);
    while (ns(CLOCK_MONOTONIC) - begin < 100000000ul) {
    }
    return NULL;
  }
  if (mode < CHASE) {
    jobs();
    return NULL;
  }
  if (mode == CHASE)
    init_chain(id);
  sync_all();
  for (int phase = 1; phase <= (mode == CHASE ? 1 : 2); phase++) {
    sync_all();
    if (mode == CHASE) {
      U x = 0, steps = 1048576;
      volatile U *a = chain[id];
      for (U j = 0; j < steps; j++)
        x = a[x];
      sums[id] = x;
      counts[id] = steps;
    } else {
      U bytes = BYTES / n;
      if (size == 0)
        memset(mapping + id * bytes, phase, bytes);
      else
        for (U off = id * 4096; off < BYTES; off += 4096 * n)
          memset(mapping + off, phase, 4096);
      counts[id] += bytes;
    }
    sync_all();
  }
  sync_all();
  CHECK(sched_getcpu() == cpu[id]);
  return NULL;
}
static U huge_kib(void) {
  FILE *f = fopen("/proc/self/smaps", "r");
  CHECK(f);
  char buf[512];
  U lo, hi, k;
  int found = 0;
  while (fgets(buf, sizeof buf, f)) {
    if (sscanf(buf, "%lx-%lx", &lo, &hi) == 2)
      found = lo == (U)mapping && hi == lo + BYTES;
    if (found && sscanf(buf, "AnonHugePages: %lu kB", &k) == 1) {
      CHECK(!fclose(f));
      return k;
    }
  }
  abort();
}
static void reserve(void) {
  // Keep PROT_NONE guards so smaps identifies exactly this VMA.
  void *p =
      mmap(NULL, BYTES + 3 * HP, PROT_NONE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
  CHECK(p != MAP_FAILED);
  mapping = (unsigned char *)(((U)p + HP) & ~(HP - 1ul));
  CHECK(!mprotect(mapping, BYTES, PROT_READ | PROT_WRITE));
  CHECK(
      !madvise(mapping, BYTES, mode == HUGE ? MADV_HUGEPAGE : MADV_NOHUGEPAGE));
  CHECK(!huge_kib());
}
static U micros(struct timeval t) { return t.tv_sec * 1000000ul + t.tv_usec; }
static void measure(int phase) {
  struct rusage a = usage();
  U c = ns(CLOCK_PROCESS_CPUTIME_ID), w = ns(CLOCK_MONOTONIC),
    r = ns(CLOCK_MONOTONIC_RAW);
  if (phase == 3)
    CHECK(!munmap(mapping, BYTES));
  else if (mode < CHASE)
    issue();
  else {
    sync_all();
    sync_all();
  }
  r = ns(CLOCK_MONOTONIC_RAW) - r;
  w = ns(CLOCK_MONOTONIC) - w;
  c = ns(CLOCK_PROCESS_CPUTIME_ID) - c;
  struct rusage b = usage();
  printf("%lu %lu %lu %lu %ld %ld %ld %ld ", r, w, c,
         1000 * (micros(b.ru_utime) + micros(b.ru_stime) - micros(a.ru_utime) -
                 micros(a.ru_stime)),
         b.ru_minflt - a.ru_minflt, b.ru_majflt - a.ru_majflt,
         b.ru_nvcsw - a.ru_nvcsw, b.ru_nivcsw - a.ru_nivcsw);
}
int main(int argc, char **argv) {
  CHECK(argc >= 4 && argc <= MAX + 3);
  mode = atoi(argv[1]);
  size = atoi(argv[2]);
  n = argc - 3;
  CHECK(mode >= -1 && mode <= HUGE && JOBS % n == 0 && 40 % n == 0);
  CHECK(mode == -1 ||
        (mode == CHASE  ? (size == 128 || size == 1024 || size == 8192)
         : mode < CHASE ? (size == 4096 || size == 65536)
                        : (size == 0 || size == 1)));
  for (int i = 0; i < n; i++) {
    cpu[i] = atoi(argv[i + 3]);
    CHECK(cpu[i] >= 0 && cpu[i] < CPU_SETSIZE);
  }
  pin(cpu[0]);
  if (mode >= BASE)
    reserve();
  if (mode >= PRIVATE && mode <= ALLOC) {
    for (int j = 0; j < JOBS; j++)
      for (int k = 0; k < HISTORY; k++)
        source[j][k] = (j * 13 + k * 7 + j / 256) % 251;
    memset(target, 255, sizeof target);
  }
  CHECK(!pthread_barrier_init(&barrier, NULL, n + 1));
  pthread_t threads[MAX];
  for (int i = 0; i < n; i++)
    CHECK(!pthread_create(&threads[i], NULL, worker, (void *)(intptr_t)i));
  if (mode == -1) {
    for (int i = 0; i < n; i++)
      CHECK(!pthread_join(threads[i], NULL));
    return 0;
  }
  if (mode < CHASE) {
    CHECK(!pthread_mutex_lock(&lock));
    wait_idle();
    measure(1);
    CHECK(done == JOBS && next == JOBS && head == JOBS);
    int wakes = returns;
    stop = 1;
    CHECK(!pthread_cond_broadcast(&work));
    CHECK(!pthread_mutex_unlock(&lock));
    printf("%d %d %d ", next, starts, wakes);
  } else {
    sync_all();
    measure(1);
    if (mode >= BASE) {
      U first = huge_kib();
      for (U j = 0; j < BYTES; j++)
        CHECK(mapping[j] == 1);
      measure(2);
      for (U j = 0; j < BYTES; j++)
        CHECK(mapping[j] == 2);
      U second = huge_kib();
      measure(3);
      printf("%lu %lu ", first, second);
    }
    sync_all();
  }
  for (int i = 0; i < n; i++)
    CHECK(!pthread_join(threads[i], NULL));
  U sum = 0;
  if (mode < CHASE) {
    if (mode >= PRIVATE)
      CHECK(!memcmp(source, target, sizeof source));
    for (int j = 0; j < JOBS; j++) {
      CHECK(result[j] == product(j + 1));
      sum += result[j];
    }
  } else
    for (int i = 0; i < n; i++) {
      CHECK(!sums[i]);
      sum += counts[i];
    }
  printf("%lu\n", sum);
}
