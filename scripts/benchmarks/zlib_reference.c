/* Independent zlib reference for scripts/bench_zlib_native.sh. */
#include <stdio.h>
#include <string.h>
#include <zlib.h>

static unsigned char input[400001];
static unsigned char output[484736];

int main(int argc, char **argv) {
    if (argc != 2 || (strcmp(argv[1], "c") != 0 && strcmp(argv[1], "d") != 0)) {
        fputs("usage: zlib-reference c|d\n", stderr);
        return 2;
    }
    const size_t len = fread(input, 1, sizeof input, stdin);
    if (ferror(stdin) || len == sizeof input) {
        fputs("zlib-reference: input exceeds 400000 bytes or unreadable\n", stderr);
        return 2;
    }
    unsigned long size = sizeof output;
    unsigned long consumed = len;
    const int status = argv[1][0] == 'c'
        ? compress2(output, &size, input, consumed, Z_BEST_SPEED)
        : uncompress2(output, &size, input, &consumed);
    if (status != Z_OK || consumed != len) {
        fprintf(stderr, "zlib-reference: codec failure %d\n", status);
        return 2;
    }
    return fwrite(output, 1, size, stdout) == size && fflush(stdout) == 0 ? 0 : 2;
}
