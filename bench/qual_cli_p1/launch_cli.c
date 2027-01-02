// launch_cli MODE IN OUT ERR PROGRAM [ARG...]
//
// MODE = io:
//   Runs PROGRAM with stdin=IN (a file path or /dev/null), stdout=OUT, stderr=ERR.
//   Prints: "exit wall_ns cpu_us max_rss_kib minflt"
//
// MODE = ttfb:
//   Runs PROGRAM with stdin=IN, stdout piped to this process, stderr=ERR.
//   Records CLOCK_MONOTONIC before posix_spawn and immediately on the first non-zero
//   read() from stdout, then drains all output (writing to OUT unless OUT is /dev/null).
//   Prints: "exit ttfb_ns wall_ns cpu_us max_rss_kib minflt bytes_out"
//
// A small C spawner avoids inheriting Python's peak RSS as a floor on child ru_maxrss
// and avoids interpreter overhead in first-byte latency measurements.
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <spawn.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/resource.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

extern char **environ;

static long long elapsed_ns(struct timespec a, struct timespec b) {
    return (b.tv_sec - a.tv_sec) * 1000000000LL + (b.tv_nsec - a.tv_nsec);
}

static int write_all(int fd, const unsigned char *buf, size_t n) {
    size_t off = 0;
    while (off < n) {
        ssize_t w = write(fd, buf + off, n - off);
        if (w < 0) {
            if (errno == EINTR) continue;
            return -1;
        }
        off += (size_t)w;
    }
    return 0;
}

static int run_io(const char *in_path, const char *out_path, const char *err_path, char **prog) {
    posix_spawn_file_actions_t io;
    if (posix_spawn_file_actions_init(&io) ||
        posix_spawn_file_actions_addopen(&io, 0, in_path, O_RDONLY, 0) ||
        posix_spawn_file_actions_addopen(&io, 1, out_path, O_WRONLY | O_CREAT | O_TRUNC, 0644) ||
        posix_spawn_file_actions_addopen(&io, 2, err_path, O_WRONLY | O_CREAT | O_TRUNC, 0644))
        return 2;

    struct timespec a, b;
    struct rusage r;
    pid_t pid;
    int status;
    clock_gettime(CLOCK_MONOTONIC, &a);
    int spawn_rc = posix_spawn(&pid, prog[0], &io, NULL, prog, environ);
    posix_spawn_file_actions_destroy(&io);
    if (spawn_rc != 0) {
        errno = spawn_rc;
        perror(prog[0]);
        return 2;
    }

    while (wait4(pid, &status, 0, &r) < 0)
        if (errno != EINTR) return 2;
    clock_gettime(CLOCK_MONOTONIC, &b);

    long long wall = elapsed_ns(a, b);
    long long cpu = (r.ru_utime.tv_sec + r.ru_stime.tv_sec) * 1000000LL +
                    r.ru_utime.tv_usec + r.ru_stime.tv_usec;
    printf("%d %lld %lld %ld %ld\n",
           WIFEXITED(status) ? WEXITSTATUS(status) : 128 + WTERMSIG(status),
           wall, cpu, r.ru_maxrss, r.ru_minflt);
    return 0;
}

static int run_ttfb(const char *in_path, const char *out_path, const char *err_path, char **prog) {
    int pfd[2];
    if (pipe2(pfd, O_CLOEXEC) != 0) {
        perror("pipe2");
        return 2;
    }
    int save_out = strcmp(out_path, "/dev/null") != 0;
    int out_fd = -1;
    if (save_out) {
        out_fd = open(out_path, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0644);
        if (out_fd < 0) {
            perror(out_path);
            close(pfd[0]);
            close(pfd[1]);
            return 2;
        }
    }

    posix_spawn_file_actions_t io;
    if (posix_spawn_file_actions_init(&io) ||
        posix_spawn_file_actions_addopen(&io, 0, in_path, O_RDONLY, 0) ||
        posix_spawn_file_actions_adddup2(&io, pfd[1], 1) ||
        posix_spawn_file_actions_addopen(&io, 2, err_path, O_WRONLY | O_CREAT | O_TRUNC, 0644)) {
        close(pfd[0]);
        close(pfd[1]);
        if (out_fd >= 0) close(out_fd);
        return 2;
    }

    struct timespec a, first, b;
    struct rusage r;
    pid_t pid;
    int status;
    clock_gettime(CLOCK_MONOTONIC, &a);
    int spawn_rc = posix_spawn(&pid, prog[0], &io, NULL, prog, environ);
    posix_spawn_file_actions_destroy(&io);
    close(pfd[1]);
    if (spawn_rc != 0) {
        errno = spawn_rc;
        perror(prog[0]);
        close(pfd[0]);
        if (out_fd >= 0) close(out_fd);
        return 2;
    }

    unsigned char buf[65536];
    int saw_first = 0;
    uint64_t total = 0;
    for (;;) {
        ssize_t n = read(pfd[0], buf, sizeof(buf));
        if (n < 0) {
            if (errno == EINTR) continue;
            perror("read");
            close(pfd[0]);
            if (out_fd >= 0) close(out_fd);
            return 2;
        }
        if (n == 0) break;
        if (!saw_first) {
            clock_gettime(CLOCK_MONOTONIC, &first);
            saw_first = 1;
        }
        total += (uint64_t)n;
        if (out_fd >= 0 && write_all(out_fd, buf, (size_t)n) != 0) {
            perror("write");
            close(pfd[0]);
            close(out_fd);
            return 2;
        }
    }
    close(pfd[0]);
    if (out_fd >= 0 && close(out_fd) != 0) {
        perror("close");
        return 2;
    }

    while (wait4(pid, &status, 0, &r) < 0)
        if (errno != EINTR) return 2;
    clock_gettime(CLOCK_MONOTONIC, &b);

    long long wall = elapsed_ns(a, b);
    long long ttfb = saw_first ? elapsed_ns(a, first) : wall;
    long long cpu = (r.ru_utime.tv_sec + r.ru_stime.tv_sec) * 1000000LL +
                    r.ru_utime.tv_usec + r.ru_stime.tv_usec;
    printf("%d %lld %lld %lld %ld %ld %llu\n",
           WIFEXITED(status) ? WEXITSTATUS(status) : 128 + WTERMSIG(status),
           ttfb, wall, cpu, r.ru_maxrss, r.ru_minflt, (unsigned long long)total);
    return 0;
}

int main(int argc, char **argv) {
    if (argc < 6) return 2;
    if (strcmp(argv[1], "io") == 0) return run_io(argv[2], argv[3], argv[4], argv + 5);
    if (strcmp(argv[1], "ttfb") == 0) return run_ttfb(argv[2], argv[3], argv[4], argv + 5);
    return 2;
}
