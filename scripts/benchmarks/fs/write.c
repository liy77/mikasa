#define _POSIX_C_SOURCE 200809L
#include <fcntl.h>
#include <stdio.h>
#include <unistd.h>
int main(void) {
    const char data[] = "Mikasa filesystem benchmark: atomic file replacement.\n";
    for (int i = 0; i < 10; ++i) {
        int fd = open("staged.tmp", O_WRONLY | O_CREAT | O_EXCL, 0600);
        if (fd < 0) return 1;
        size_t done = 0;
        while (done < sizeof(data) - 1) {
            ssize_t n = write(fd, data + done, sizeof(data) - 1 - done);
            if (n <= 0) return 1;
            done += (size_t)n;
        }
        if (fsync(fd) || close(fd) || rename("staged.tmp", "output.txt")) return 1;
    }
    return puts("ok") < 0;
}
