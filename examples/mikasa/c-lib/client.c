#include <inttypes.h>
#include <stdio.h>
#include "counter.h"

int main(void) {
    const int64_t n = 8;
    printf("%" PRId64 " -> %" PRId64 " (%s)\n", n,
           mika_counter_triangular(n), mika_counter_even(n) ? "even" : "odd");
    return 0;
}
