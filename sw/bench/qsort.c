// qsort -- recursive quicksort over 2048 random words.
//
// The branch inside the partition loop is genuinely unpredictable: it follows
// the data, not the loop counter. That makes this the benchmark where a branch
// predictor earns its area, and the one where a bigger BHT stops helping.
// The recursion also keeps the stack busy, so stores and loads are not all
// striding neatly through an array.
#include "bench.h"

#define N 2048

static uint32_t v[N];

static void swap(uint32_t *x, uint32_t *y) {
  uint32_t t = *x;
  *x = *y;
  *y = t;
}

// Insertion sort below this size: quicksort's constant factor loses to it, and
// every real implementation does the same.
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
    // median of three, so an adversarial input cannot turn this into a
    // quadratic benchmark that measures nothing but patience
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
    // recurse into the smaller half and loop on the larger one, which bounds
    // the stack at log2(N) frames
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
