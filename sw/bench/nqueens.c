#include "bench.h"

#define QUEENS 9

static uint32_t solve(uint32_t all, uint32_t cols, uint32_t diag, uint32_t anti) {
  if (cols == all) return 1;
  uint32_t count = 0;
  uint32_t free_squares = all & ~(cols | diag | anti);
  while (free_squares) {
    uint32_t bit = free_squares & (uint32_t)(-(int32_t)free_squares); 
    free_squares ^= bit;
    count += solve(all, cols | bit, ((diag | bit) << 1) & all, (anti | bit) >> 1);
  }
  return count;
}

int main(void) {
  uint32_t all = (1u << QUEENS) - 1u;

  cold_roi_begin();
  uint32_t solutions = solve(all, 0, 0, 0);
  cold_roi_end();

  COLD_CHECK(solutions == 352u);

  return bench_result("nqueens", bench_fold(0, solutions), 0x9E377B19u);
}
