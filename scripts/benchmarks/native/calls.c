#include "checked.h"

static int64_t advance(int64_t x, int64_t i) {
    return rem(add(mul(x, 31), i), 1000003);
}

static int64_t pair(int64_t x, int64_t i) {
    return advance(advance(x, i), i);
}

int main(void) {
    int64_t x = 17;
    for (int64_t i = 0; i < 12000000; ++i) x = pair(x, i);
    return answer(x);
}
