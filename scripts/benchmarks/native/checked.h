// Standard C23: preserve the same signed i64 error semantics as native Astra
// and optimized Rust with overflow checks. No signed overflow or invalid %.
#include <inttypes.h>
#include <stdckdint.h>
#include <stdio.h>
#include <stdlib.h>

static inline void arithmetic_error(void) {
    fputs("integer overflow or division by zero\n", stderr);
    exit(EXIT_FAILURE);
}

static inline int64_t add(int64_t a, int64_t b) {
    int64_t out;
    if (ckd_add(&out, a, b)) arithmetic_error();
    return out;
}

static inline int64_t sub(int64_t a, int64_t b) {
    int64_t out;
    if (ckd_sub(&out, a, b)) arithmetic_error();
    return out;
}

static inline int64_t mul(int64_t a, int64_t b) {
    int64_t out;
    if (ckd_mul(&out, a, b)) arithmetic_error();
    return out;
}

static inline int64_t rem(int64_t a, int64_t b) {
    if (b == 0 || (a == INT64_MIN && b == -1)) arithmetic_error();
    return a % b;
}

static inline int answer(int64_t n) {
    return printf("%" PRId64 "\n", n) < 0 ? EXIT_FAILURE : EXIT_SUCCESS;
}
