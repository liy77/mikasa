#include "checked.h"

int main(void) {
    int64_t x = -17, acc = 0;
    for (int64_t i = 0; i < 12000000; ++i) {
        x = rem(sub(i, mul(x, 73)), 1000003);
        acc = add(acc, rem(x, 256));
    }
    return answer(acc);
}
