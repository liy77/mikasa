#include "checked.h"

int main(void) {
    int64_t x = 17;
    for (int64_t i = 0; i < 12000000; ++i)
        x = rem(add(mul(x, 1664525), 1013904223), 2147483647);
    return answer(x);
}
