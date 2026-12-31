// launch OUT ERR PROGRAM [ARG...]: runs one program with stdout in OUT (a path or /dev/null) and
// stderr in ERR, printing "exit wall_ns cpu_us max_rss_kib minflt". A tiny C spawner avoids
// inheriting Python's own peak RSS as a floor on child ru_maxrss.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <spawn.h>
#include <stdio.h>
#include <sys/resource.h>
#include <sys/wait.h>
#include <time.h>

extern char **environ;

int main(int argc, char **argv) {
    if (argc < 4) return 2;
    posix_spawn_file_actions_t io;
    if (posix_spawn_file_actions_init(&io) ||
        posix_spawn_file_actions_addopen(&io, 0, "/dev/null", O_RDONLY, 0) ||
        posix_spawn_file_actions_addopen(&io, 1, argv[1], O_WRONLY | O_CREAT | O_TRUNC, 0644) ||
        posix_spawn_file_actions_addopen(&io, 2, argv[2], O_WRONLY | O_CREAT | O_TRUNC, 0644))
        return 2;

    struct timespec a, b;
    struct rusage r;
    pid_t pid;
    int status;
    clock_gettime(CLOCK_MONOTONIC, &a);
    int spawn_rc = posix_spawn(&pid, argv[3], &io, NULL, argv + 3, environ);
    posix_spawn_file_actions_destroy(&io);
    if (spawn_rc != 0) {
        errno = spawn_rc;
        perror(argv[3]);
        return 2;
    }

    while (wait4(pid, &status, 0, &r) < 0)
        if (errno != EINTR) return 2;
    clock_gettime(CLOCK_MONOTONIC, &b);

    long long wall = (b.tv_sec - a.tv_sec) * 1000000000LL + b.tv_nsec - a.tv_nsec;
    long long cpu = (r.ru_utime.tv_sec + r.ru_stime.tv_sec) * 1000000LL + r.ru_utime.tv_usec + r.ru_stime.tv_usec;
    printf("%d %lld %lld %ld %ld\n",
           WIFEXITED(status) ? WEXITSTATUS(status) : 128 + WTERMSIG(status),
           wall, cpu, r.ru_maxrss, r.ru_minflt);
    return 0;
}
