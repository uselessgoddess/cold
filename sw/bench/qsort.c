#include "bench.h"

#define N 2048

static uint32_t v[N];

static void swap(uint32_t *x, uint32_t *y) {
  uint32_t t = *x;
  *x = *y;
  *y = t;
}

static void insertion(uint32_t *p, int32_t lo, int32_t hi) {
  for (int32_t i = lo + 1; i <= hi; i++) {
    uint32_t key = p[i];
    int32_t  j = i - 1;
    while (j >= lo && p[j] > key) {
      p[j + 1] = p[j];
      j--;
    }
    p[j + 1] = key;
  }
}

static void quicksort(uint32_t *p, int32_t lo, int32_t hi) {
  while (lo < hi) {
    if (hi - lo < 12) {
      insertion(p, lo, hi);
      return;
    }
    int32_t mid = lo + (hi - lo) / 2;
    if (p[mid] < p[lo]) swap(&p[mid], &p[lo]);
    if (p[hi] < p[lo]) swap(&p[hi], &p[lo]);
    if (p[hi] < p[mid]) swap(&p[hi], &p[mid]);
    uint32_t pivot = p[mid];

    int32_t i = lo, j = hi;
    while (i <= j) {
      while (p[i] < pivot) i++;
      while (p[j] > pivot) j--;
      if (i <= j) {
        swap(&p[i], &p[j]);
        i++;
        j--;
      }
    }
    
    if (j - lo < hi - i) {
      quicksort(p, lo, j);
      lo = i;
    } else {
      quicksort(p, i, hi);
      hi = j;
    }
  }
}

int main(void) {
  uint32_t s = 0xDEADBEEFu;
  for (int i = 0; i < N; i++) v[i] = bench_rand(&s);

  cold_roi_begin();
  quicksort(v, 0, N - 1);
  cold_roi_end();

  for (int i = 1; i < N; i++) COLD_CHECK(v[i - 1] <= v[i]);

  uint32_t sum = 0;
  for (int i = 0; i < N; i++) sum = bench_fold(sum, v[i]);
  return bench_result("qsort", sum, 0xEA2A427Au);
}
