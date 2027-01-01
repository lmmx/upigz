/* Negative control. Disable THP for this child and its descendants only. */
#include <sys/prctl.h>
#include <unistd.h>
#include <stdio.h>
int main(int argc, char **argv) {
    if (argc < 2) return 2;
    if (prctl(PR_SET_THP_DISABLE, 1L, 0L, 0L, 0L) ||
        prctl(PR_GET_THP_DISABLE, 0L, 0L, 0L, 0L) != 1) {
        perror("child THP control");
        return 1;
    }
    execvp(argv[1], argv + 1);
    perror("execvp");
    return 1;
}
