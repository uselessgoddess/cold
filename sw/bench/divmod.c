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
    uint32_t m = (d | 1u) + 2u;
    sum = bench_fold(sum, (v % m) + (v / m) + d);
  }
  cold_roi_end();

  return bench_result("divmod", sum, 0x896C8FBAu);
}
