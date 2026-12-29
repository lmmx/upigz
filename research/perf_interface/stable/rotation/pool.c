// One warm queue, keeping worker code and condition predicates identical.
#define main original_handoff
#include "../signal/probe.c"
#undef main

enum { WINDOWS = 18, COUNT = 1200, FIELD_COUNT = 14 + MAX_WORKERS };
static U output[WINDOWS][FIELD_COUNT], lifetime[MAX_WORKERS];

static void *account(void *arg) {
  worker(arg);
  lifetime[(int)(intptr_t)arg] = now(CLOCK_THREAD_CPUTIME_ID);
  return NULL;
}

static void verify_and_reset(int count, U factor) {
  MUST(committed == count && head == tail && tail == done &&
       done == count && waiting == n && bursts == (U)count && returns >= bursts);
  for (int j = 0; j < count; ++j) {
    MUST(result[j] == (j+1)*factor);
    result[j] = 0;
  }
  head = tail = done = committed = 0;
  returns = bursts = 0;
  memset(jobs, 0, sizeof jobs);
}

static void record(U *row, int observer, U factor) {
  struct rusage a,b;
  U longest = 0, stamps = 0;
  MUST(!getrusage(RUSAGE_SELF, &a));
  U c = now(CLOCK_PROCESS_CPUTIME_ID), m = now(CLOCK_MONOTONIC);
  U w = now(CLOCK_MONOTONIC_RAW);
  if (observer) {
    U prev = w;
    for (int j = EVERY; j <= COUNT; j += EVERY) {
      issue(j);
      U tick = now(CLOCK_MONOTONIC_RAW);
      if (tick-prev > longest) longest = tick-prev;
      prev = tick;
      ++stamps;
    }
  } else {
    issue(COUNT);
  }
  w = now(CLOCK_MONOTONIC_RAW)-w;
  m = now(CLOCK_MONOTONIC)-m;
  c = now(CLOCK_PROCESS_CPUTIME_ID)-c;
  MUST(!getrusage(RUSAGE_SELF, &b));
  U sum = 0;
  for (int j = 0; j < COUNT; ++j) sum += result[j];
  U fields[] = {w,m,c,1000*(micros(b)-micros(a)),b.ru_minflt-a.ru_minflt,
      b.ru_majflt-a.ru_majflt,b.ru_nvcsw-a.ru_nvcsw,b.ru_nivcsw-a.ru_nivcsw,
      done,bursts,returns,sum,stamps,longest};
  memcpy(row, fields, sizeof fields);
  memcpy(row+14, jobs, sizeof jobs);
  verify_and_reset(COUNT,factor);
}

int main(int argc,char **argv) {
  MUST(argc == 4 && strlen(argv[2]) == WINDOWS);
  mode = !strcmp(argv[1],"signal") ? SIGNAL : BROADCAST;
  MUST(mode == SIGNAL || !strcmp(argv[1],"broadcast"));
  lanes = 4;
  n = 20;
  iterations = 16384;
  warm = 800;
  U factor = 1;
  for (U k = iterations,x = 3; k; k>>=1,x*=x)
    if (k&1) factor *= x;
  for (int i = 0; i < lanes; ++i) lane[i] = i;
  int caller = !strcmp(argv[3], "dedicated") ? 4 : 0;
  MUST(caller || !strcmp(argv[3], "shared"));
  pin(caller);
  pthread_t threads[MAX_WORKERS];
  MUST(!pthread_cond_init(&work[0],NULL));
  struct rusage a,b;
  MUST(!getrusage(RUSAGE_SELF, &a));
  U c = now(CLOCK_PROCESS_CPUTIME_ID), issuer = now(CLOCK_THREAD_CPUTIME_ID);
  U m = now(CLOCK_MONOTONIC), w = now(CLOCK_MONOTONIC_RAW);
  for (int i = 0; i < n; ++i)
    MUST(!pthread_create(&threads[i],NULL,account,(void *)(intptr_t)i));
  MUST(!pthread_mutex_lock(&mutex));
  while (waiting != n) MUST(!pthread_cond_wait(&change,&mutex));
  issue(warm);
  verify_and_reset(warm,factor);
  warm = 0; // under the lock after every warm ticket is done
  int counts[3] = {0};
  const char *letters = "ABO";
  for (int i = 0; i < WINDOWS; ++i) {
    const char *arm = strchr(letters,argv[2][i]);
    MUST(arm && ++counts[arm-letters] <= 6);
    record(output[i], *arm == 'O',factor);
  }
  stop = 1;
  MUST(!pthread_cond_broadcast(&work[0]));
  MUST(!pthread_mutex_unlock(&mutex));
  for (int j = 0; j < n; ++j) MUST(!pthread_join(threads[j],NULL));
  w = now(CLOCK_MONOTONIC_RAW)-w;
  m = now(CLOCK_MONOTONIC)-m;
  issuer = now(CLOCK_THREAD_CPUTIME_ID)-issuer;
  c = now(CLOCK_PROCESS_CPUTIME_ID)-c;
  MUST(!getrusage(RUSAGE_SELF,&b));
  MUST(sched_getcpu()==caller);
  for (int i = 0; i < WINDOWS; ++i)
    for (int j = 0; j < FIELD_COUNT; ++j)
      printf("%lu%c",output[i][j], j+1==FIELD_COUNT ? '\n' : ' ');
  printf("%lu %lu %lu %lu %ld %ld %lu",w,m,c,1000*(micros(b)-micros(a)),
         b.ru_minflt-a.ru_minflt,b.ru_majflt-a.ru_majflt,issuer);
  for (int j = 0; j < n; ++j) printf(" %lu",lifetime[j]);
  puts("");
  return 0;
}
