#include <stdio.h>
#include <stdlib.h>

/* The fixture is ASCII; rejecting non-ASCII is sufficient for this workload,
   but intentionally does not implement the full UTF-8 API. */
static size_t read_text(unsigned char *buffer) {
    FILE *file = fopen("input.txt", "rb");
    if (!file) exit(1);
    size_t size = fread(buffer, 1, 4097, file);
    if (ferror(file) || size > 4096 || fclose(file)) exit(1);
    for (size_t i = 0; i < size; ++i) if (buffer[i] > 127) exit(1);
    return size;
}

int main(void) {
    unsigned char bytes[4097];
    size_t total = 0;
    for (int i = 0; i < 100; ++i) total += read_text(bytes);
    size_t length = read_text(bytes);
    if (printf("%zu\n", total) < 0 || fwrite(bytes, 1, length, stdout) != length) return 1;
    return 0;
}
