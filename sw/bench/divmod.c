// divmod -- digit sums and Collatz steps, the divider's benchmark.
//
// Division is the one operation on this core that takes a variable and large
// number of cycles, and the only benchmark where DIV_BITS moves the result
// more than anything else does. The divisors are data-dependent, so nothing
// can be strength-reduced into a multiply behind the harness's back.
#include "bench.h"

#define NUMBERS 3000

static uint32_t digit_sum(uint32_t v) {
  uint32_t sum = 0;
  while (v) {
    sum += v % 10u;
    v /= 10u;
  }
  return sum;
}

int main(void) {
  uint32_t s = 0xA5A5A5A5u;
  uint32_t sum = 0;

  cold_roi_begin();
  for (uint32_t i = 0; i < NUMBERS; i++) {
    uint32_t v = bench_rand(&s);
    uint32_t d = digit_sum(v);
    // a modulus that changes every iteration, then a division by it
    uint32_t m = (d | 1u) + 2u;
    sum = bench_fold(sum, (v % m) + (v / m) + d);
  }
  cold_roi_end();

  return bench_result("divmod", sum, 0x896C8FBAu);
}
