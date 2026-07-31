// bench.h -- the shape every coldbench kernel shares.
//
// A benchmark here is a pure function of a fixed seed: it builds its input,
// runs the kernel between the two region-of-interest markers, and folds the
// answer into one 32-bit checksum. The checksum is not decoration. The same
// source also compiles for the host (experiments/bench_ref.sh), so the number
// a simulated cold core produces is checked against the number an x86 produces
// from identical C. A benchmark whose output nobody checks measures nothing:
// a core that drops every other store would still post an excellent time.
//
// Everything before cold_roi_begin() and after cold_roi_end() -- filling
// buffers, printing the checksum -- is reported separately by the harness, so
// the numbers being compared are the kernel and nothing else.
#ifndef COLD_BENCH_H
#define COLD_BENCH_H

#ifdef COLD_HOST

// The host build exists only to produce the reference checksum, so the runtime
// it needs is four stubs and a printf.
#include <stdint.h>
#include <stddef.h>
#include <stdio.h>

static inline void cold_roi_begin(void) {}
static inline void cold_roi_end(void) {}
static inline void cold_puts(const char *s) { fputs(s, stdout); }
static inline void cold_putchar(int c) { putchar(c); }
static inline void cold_put_hex(uint32_t v) { printf("%08x", v); }
static inline void cold_put_udec(uint32_t v) { printf("%u", v); }

#define COLD_CHECK(cond)                                                       \
  do {                                                                         \
    if (!(cond)) {                                                             \
      printf("check failed: %s at %s\n", #cond, __FILE__);                     \
      return 1;                                                                \
    }                                                                          \
  } while (0)

#else
#include "cold.h"
#endif

// xorshift32: three shifts and two xors, so building the input never shows up
// in the profile of the kernel it feeds.
static inline uint32_t bench_rand(uint32_t *s) {
  uint32_t x = *s;
  x ^= x << 13;
  x ^= x >> 17;
  x ^= x << 5;
  *s = x;
  return x;
}

static inline void bench_fill(uint8_t *p, uint32_t n, uint32_t seed) {
  uint32_t s = seed;
  for (uint32_t i = 0; i < n; i++) p[i] = (uint8_t)(bench_rand(&s) >> 24);
}

// A cheap order-sensitive fold, so that swapping two results is a different
// checksum. Used by every kernel that produces an array rather than a number.
static inline uint32_t bench_fold(uint32_t acc, uint32_t v) {
  return (acc * 1000003u) ^ (v + 0x9e3779b9u);
}

// The one line every benchmark ends with. Returns the exit code: zero when the
// kernel produced the reference answer, and on a cold core the mismatch stops
// the program the same way a failed test does.
static inline int bench_result(const char *name, uint32_t got, uint32_t want) {
#ifdef COLD_HOST
  printf("%-10s 0x%08x  reference 0x%08x  %s\n", name, got, want,
         got == want ? "ok" : "MISMATCH");
  return got == want ? 0 : 1;
#else
  cold_puts(name);
  cold_puts(": checksum 0x");
  cold_put_hex(got);
  cold_putchar('\n');
  COLD_CHECK_EQ(got, want);
  return 0;
#endif
}

#endif
