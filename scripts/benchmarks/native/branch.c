#include "checked.h"

int main(void) {
    int64_t x = 17;
    for (int64_t i = 0; i < 12000000; ++i) {
        if (rem(x, 4) < 2) x = rem(add(mul(x, 71), i), 1000003);
        else x = rem(add(mul(x, 53), i), 1000033);
    }
    return answer(x);
}
