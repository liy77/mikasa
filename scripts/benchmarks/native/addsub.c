#include "checked.h"

int main(void) {
    int64_t x = 17, acc = 0;
    for (int64_t i = 0; i < 12000000; ++i) {
        if (x > 1048576) x = sub(x, 1048576);
        else x = add(x, 8191);
        acc = add(acc, x);
    }
    return answer(acc);
}
