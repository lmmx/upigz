// launch OUT ERR PROGRAM [ARG...]: runs one program with stdout in OUT (a path, /dev/null, or
// "@pipe" for a real OS pipe drained in 64 KiB reads by this parent) and stderr in ERR, printing
// "exit wall_ns cpu_us max_rss_kib pipe_bytes". A tiny C spawner avoids inheriting Python's own
// peak RSS as a floor on child ru_maxrss and measures pipe backpressure without spawning `cat`.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <spawn.h>
#include <stdio.h>
#include <string.h>
#include <sys/resource.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

extern char **environ;

int main(int argc, char **argv) {
    if (argc < 4) return 2;
    int use_pipe = strcmp(argv[1], "@pipe") == 0;
    int pfd[2] = {-1, -1};
    posix_spawn_file_actions_t io;
    if (posix_spawn_file_actions_init(&io) ||
        posix_spawn_file_actions_addopen(&io, 0, "/dev/null", O_RDONLY, 0) ||
        posix_spawn_file_actions_addopen(&io, 2, argv[2], O_WRONLY | O_CREAT | O_TRUNC, 0644))
        return 2;
    if (use_pipe) {
        if (pipe(pfd) != 0) {
            perror("pipe");
            return 2;
        }
        if (posix_spawn_file_actions_adddup2(&io, pfd[1], 1) ||
            posix_spawn_file_actions_addclose(&io, pfd[0]) ||
            (pfd[1] != 1 && posix_spawn_file_actions_addclose(&io, pfd[1])))
            return 2;
    } else {
        if (posix_spawn_file_actions_addopen(&io, 1, argv[1], O_WRONLY | O_CREAT | O_TRUNC, 0644))
            return 2;
    }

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
        if (use_pipe) {
            close(pfd[0]);
            close(pfd[1]);
        }
        return 2;
    }

    unsigned long long pipe_bytes = 0;
    int read_err = 0;
    if (use_pipe) {
        close(pfd[1]);
        static unsigned char drain[65536];
        for (;;) {
            ssize_t n = read(pfd[0], drain, sizeof(drain));
            if (n > 0) {
                pipe_bytes += (unsigned long long)n;
            } else if (n == 0) {
                break;
            } else if (errno != EINTR) {
                perror("read");
                read_err = 1;
                break;
            }
        }
        close(pfd[0]);
    }

    while (wait4(pid, &status, 0, &r) < 0)
        if (errno != EINTR) return 2;
    if (read_err) return 2;
    clock_gettime(CLOCK_MONOTONIC, &b);

    long long wall = (b.tv_sec - a.tv_sec) * 1000000000LL + b.tv_nsec - a.tv_nsec;
    long long cpu = (r.ru_utime.tv_sec + r.ru_stime.tv_sec) * 1000000LL + r.ru_utime.tv_usec + r.ru_stime.tv_usec;
    printf("%d %lld %lld %ld %llu\n",
           WIFEXITED(status) ? WEXITSTATUS(status) : 128 + WTERMSIG(status),
           wall, cpu, r.ru_maxrss, pipe_bytes);
    return 0;
}
