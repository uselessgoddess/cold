// strsearch -- naive substring search over a four-letter alphabet.
//
// A small alphabet means partial matches happen constantly, so the inner loop
// is entered often and left after an unpredictable number of steps. Byte loads
// throughout, and the outer loop restarts the inner one from a fresh offset,
// which is the pattern a fetch pipeline with few credits handles worst.
#include "bench.h"

#define TEXT_LEN    8192
#define NEEDLE_LEN  6
#define NEEDLES     6

static char text[TEXT_LEN + 1];
static char needle[NEEDLE_LEN + 1];

static uint32_t count_matches(const char *hay, uint32_t hay_len, const char *pat,
                              uint32_t pat_len) {
  uint32_t found = 0;
  for (uint32_t i = 0; i + pat_len <= hay_len; i++) {
    uint32_t j = 0;
    while (j < pat_len && hay[i + j] == pat[j]) j++;
    if (j == pat_len) found++;
  }
  return found;
}

int main(void) {
  uint32_t s = 0x5EED1234u;
  for (uint32_t i = 0; i < TEXT_LEN; i++) text[i] = (char)('a' + (bench_rand(&s) >> 30));
  text[TEXT_LEN] = 0;
  needle[NEEDLE_LEN] = 0;

  uint32_t sum = 0, total = 0;
  cold_roi_begin();
  for (uint32_t n = 0; n < NEEDLES; n++) {
    // the needles come out of the same alphabet, so most of them really occur
    for (uint32_t i = 0; i < NEEDLE_LEN; i++) needle[i] = (char)('a' + (bench_rand(&s) >> 30));
    uint32_t found = count_matches(text, TEXT_LEN, needle, NEEDLE_LEN);
    total += found;
    sum = bench_fold(sum, found);
  }
  cold_roi_end();

  // a four-letter alphabet and a six-letter needle: about 8192/4096 = 2 hits
  // each, so a run that finds none means the search is broken, not lucky
  COLD_CHECK(total > 0);

  return bench_result("strsearch", sum, 0x3EBF7DC1u);
}
