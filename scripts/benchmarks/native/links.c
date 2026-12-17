#include "checked.h"

enum { link_count = 65536 };

static inline size_t index_of(int64_t n) {
#ifndef ASTRA_BOUNDED_CONTROL
    if ((uint64_t)n >= link_count) {
        fputs("vector index out of bounds\n", stderr);
        exit(EXIT_FAILURE);
    }
#endif
    return (size_t)n;
}

int main(void) {
    int64_t *links = NULL;
    size_t capacity = 0;
    for (int64_t i = 0; i < link_count; ++i) {
        if ((size_t)i == capacity) {
            capacity = capacity ? capacity * 2 : 4;  // never exceeds link_count
            int64_t *next = realloc(links, capacity * sizeof *links);
            if (!next) { free(links); return EXIT_FAILURE; }
            links = next;
        }
        links[i] = i;
    }
    int64_t seed = 12345;
    for (int64_t i = link_count - 1; i > 0; --i) {
        seed = rem(mul(seed, 48271), 2147483647);
        size_t j = index_of(rem(seed, i));
        int64_t old = links[i];
        links[i] = links[j];
        links[j] = old;
    }
    int64_t cursor = 0, total = 0;
    for (int64_t step = 0; step < 4000000; ++step) {
        cursor = links[index_of(cursor)];
        total = add(total, cursor);
    }
    free(links);
    return answer(add(total, cursor));
}
