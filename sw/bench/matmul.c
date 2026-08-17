#include "bench.h"

#define N 32

static int32_t a[N][N];
static int32_t b[N][N];
static int32_t c[N][N];

int main(void) {
  uint32_t s = 0xC0FFEEu;
  for (int i = 0; i < N; i++) {
    for (int j = 0; j < N; j++) {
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
