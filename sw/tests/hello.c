// hello.c -- the smoke test: C, the runtime, the console and a clean exit.
#include "cold.h"

static char buf[64];

int main(void) {
  cold_puts("hello from a cold core\n");

  strcpy(buf, "the quick brown fox");
  COLD_CHECK(strlen(buf) == 19);
  COLD_CHECK(strcmp(buf, "the quick brown fox") == 0);

  memset(buf + 3, '.', 6);
  COLD_CHECK(memcmp(buf, "the...... brown fox", 19) == 0);

  char other[32];
  memcpy(other, buf, 20);
  COLD_CHECK(memcmp(other, buf, 20) == 0);

  int32_t sum = 0;
  for (int32_t i = 1; i <= 100; i++) sum += i;
  COLD_CHECK_EQ(sum, 5050);

  // the two counters have to move, and cycles cannot run behind instructions
  uint32_t c0 = cold_cycles(), i0 = cold_instret();
  for (volatile int i = 0; i < 20; i++) {
  }
  uint32_t c1 = cold_cycles(), i1 = cold_instret();
  COLD_CHECK(c1 - c0 >= i1 - i0);
  COLD_CHECK(i1 > i0);

  cold_puts("counters: cycles=");
  cold_put_udec(c1 - c0);
  cold_puts(" instret=");
  cold_put_udec(i1 - i0);
  cold_putchar('\n');

  return 0;
}
