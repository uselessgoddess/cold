// sieve -- Eratosthenes to 16384 over a byte array.
//
// This one is almost entirely stores, and the inner loop strides by the prime,
// so consecutive stores land further and further apart. It is the benchmark
// that responds to the data memory latency knob (`cold bench --dmem-latency`)
// while barely noticing what happened to the ALU.
#include "bench.h"

#define LIMIT 16384

static uint8_t composite[LIMIT];

int main(void) {
  uint32_t primes = 0, sum = 0;

  cold_roi_begin();
  for (uint32_t i = 0; i < LIMIT; i++) composite[i] = 0;
  for (uint32_t p = 2; p * p < LIMIT; p++) {
    if (composite[p]) continue;
    for (uint32_t q = p * p; q < LIMIT; q += p) composite[q] = 1;
  }
  for (uint32_t i = 2; i < LIMIT; i++) {
    if (!composite[i]) {
      primes++;
      sum = bench_fold(sum, i);
    }
  }
  cold_roi_end();

  // pi(16384) = 1900, another number that is true independently of this code
  COLD_CHECK(primes == 1900u);

  return bench_result("sieve", sum, 0xB70A93EBu);
}
