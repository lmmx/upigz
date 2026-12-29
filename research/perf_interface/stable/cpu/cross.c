// Exercise the *same* thread-launch implementation in both schedule arms.
#define main run_slice
#include "probe.c"
#undef main

int main(int argc, char **argv) {
    CHECK(argc == 8 && strlen(argv[3]) == 32);
    U it = number(argv[1], 1ul << 17, 1ul << 21), waves = number(argv[2], 4, 24);
    CHECK((it == (1ul << 17) && waves == 24) || (it == (1ul << 21) && waves == 4));
    cpu_set_t allowed;
    CHECK(!sched_getaffinity(0, sizeof allowed, &allowed));
    char *args[] = {argv[0], "yield", NULL, argv[1], argv[2], "4",
                    argv[4], argv[5], argv[6], argv[7], NULL};
    unsigned counts[4] = {0};
    const char *letters = "ABEX";
    (void)ns(CLOCK_THREAD_CPUTIME_ID);
    struct rusage before = self();
    U cpu = ns(CLOCK_PROCESS_CPUTIME_ID), mono = ns(CLOCK_MONOTONIC);
    U wall = ns(CLOCK_MONOTONIC_RAW);
    for (int i = 0; i < 32; ++i) {
        const char *arm = strchr(letters, argv[3][i]);
        CHECK(arm && ++counts[arm - letters] <= 8);
        args[2] = *arm == 'X' ? "both" : *arm == 'E' ? "exit" : "plain";
        // Previous worker threads have all been joined. Restore launch state
        // while outside the arm clocks but inside the enclosing process cost.
        memset(jobs, 0, sizeof jobs);
        CHECK(!sched_setaffinity(0, sizeof allowed, &allowed));
        CHECK(!run_slice(10, args));
    }
    CHECK(!fflush(stdout));
    wall = ns(CLOCK_MONOTONIC_RAW) - wall;
    mono = ns(CLOCK_MONOTONIC) - mono;
    cpu = ns(CLOCK_PROCESS_CPUTIME_ID) - cpu;
    struct rusage after = self();
    printf("{\"wall\":%lu,\"mono\":%lu,\"cpu\":%lu,\"usage\":%lu,\"major\":%ld}\n",
           wall, mono, cpu, usage_ns(after) - usage_ns(before),
           after.ru_majflt - before.ru_majflt);
    return 0;
}
