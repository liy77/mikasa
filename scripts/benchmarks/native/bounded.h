// Standalone control group ONLY for the proven-bounded workloads.
// The input bounds are derived in docs/astra-rust-c-benchmark.md.
// This header never participates in language codegen or in overflow probes.
#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#define ASTRA_BOUNDED_CONTROL 1

static inline int64_t add(int64_t a, int64_t b) { return a + b; }
static inline int64_t sub(int64_t a, int64_t b) { return a - b; }
static inline int64_t mul(int64_t a, int64_t b) { return a * b; }
static inline int64_t rem(int64_t a, int64_t b) { return a % b; }

static inline int answer(int64_t n) {
    return printf("%" PRId64 "\n", n) < 0 ? EXIT_FAILURE : EXIT_SUCCESS;
}
