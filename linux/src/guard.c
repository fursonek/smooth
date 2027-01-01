// Keep only the daemon's pidfd resident between startup and recovery.
// The launcher validates the session token before changing any dock settings.
#include <errno.h>
#include <limits.h>
#include <poll.h>
#include <stdlib.h>
#include <unistd.h>

int main(int argc, char **argv) {
    if (argc != 4 || argv[2][0] != '/' || argv[3][0] == '\0') return 2;
    for (const char *p = argv[3]; *p; p++) {
        if (!((*p >= '0' && *p <= '9') || (*p >= 'a' && *p <= 'f'))) return 2;
    }
    char *end;
    long fd = strtol(argv[1], &end, 10);
    if (end == argv[1] || *end || fd < 3 || fd > INT_MAX) return 2;

    struct pollfd watch = {.fd = (int)fd, .events = POLLIN};
    while (poll(&watch, 1, -1) < 0 && errno == EINTR) {}
    close(watch.fd);

    // Use the installed path even if an upgrade replaced the directory.
    execl(argv[2], "smooth", "--recover", argv[3], (char *)NULL);
    return 1;
}
