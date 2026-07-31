// matmul -- 32x32 integer matrix multiply, the multiplier's benchmark.
//
// 32768 multiplies in a loop nest with a perfectly predictable branch and a
// strided load, which makes it the cleanest read on what a variant did to the
// multiplier: MUL_BITS=1 and MUL_BITS=32 are the same instruction count and
// very different cycle counts, and a core built without M ends up in the soft
// multiply in libcold.c and pays for it in instructions instead.
#include "bench.h"

#define N 32

static int32_t a[N][N];
static int32_t b[N][N];
static int32_t c[N][N];

int main(void) {
  uint32_t s = 0xC0FFEEu;
  for (int i = 0; i < N; i++) {
    for (int j = 0; j < N; j++) {
      // small values, so the products stay well inside 32 bits and the answer
      // does not depend on how the host happens to wrap
      a[i][j] = (int32_t)(bench_rand(&s) % 101u) - 50;
      b[i][j] = (int32_t)(bench_rand(&s) % 101u) - 50;
    }
  }

  cold_roi_begin();
  for (int i = 0; i < N; i++) {
    for (int j = 0; j < N; j++) {
      int32_t acc = 0;
      for (int k = 0; k < N; k++) acc += a[i][k] * b[k][j];
      c[i][j] = acc;
    }
  }
  cold_roi_end();

  uint32_t sum = 0;
  for (int i = 0; i < N; i++)
    for (int j = 0; j < N; j++) sum = bench_fold(sum, (uint32_t)c[i][j]);
  return bench_result("matmul", sum, 0x45379EDFu);
}
