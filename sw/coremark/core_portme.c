#include "coremark.h"

#include <stdarg.h>

#include "cold.h"
#include "core_portme.h"

volatile ee_s32 seed1_volatile = 0x0;
volatile ee_s32 seed2_volatile = 0x0;
volatile ee_s32 seed3_volatile = 0x66;
volatile ee_s32 seed4_volatile = ITERATIONS;
volatile ee_s32 seed5_volatile = 0;

ee_u32 default_num_contexts = 1;

static CORETIMETYPE start_cycles, stop_cycles;

static int saw_error;

void start_time(void) {
  cold_roi_begin();
  start_cycles = cold_cycles();
}

void stop_time(void) {
  stop_cycles = cold_cycles();
  cold_roi_end();
}

CORE_TICKS get_time(void) { return (CORE_TICKS)(stop_cycles - start_cycles); }

secs_ret time_in_secs(CORE_TICKS ticks) { return (secs_ret)ticks; }

void *portable_malloc(ee_size_t size) { return cold_malloc(size); }
void portable_free(void *p) { (void)p; }

int ee_printf(const char *fmt, ...) {
  for (const char *p = fmt; *p; p++) {
    if ((p[0] == 'E' && p[1] == 'R' && p[2] == 'R' && p[3] == 'O' && p[4] == 'R') ||
        (p[0] == 'E' && p[1] == 'r' && p[2] == 'r' && p[3] == 'o' && p[4] == 'r')) {
      saw_error = 1;
      break;
    }
  }

  va_list ap;
  va_start(ap, fmt);
  int n = cold_vprintf(fmt, ap);
  va_end(ap);
  return n;
}

void portable_init(core_portable *p, int *argc, char *argv[]) {
  (void)argc;
  (void)argv;

  cold_puts("coremark: one tick is one cycle, so the seconds below are cycles.\n");

  if (sizeof(ee_ptr_int) != sizeof(ee_u8 *)) {
    ee_printf("ERROR! ee_ptr_int is not the size of a pointer!\n");
  }
  if (sizeof(ee_u32) != 4) {
    ee_printf("ERROR! ee_u32 is not a 32-bit unsigned type!\n");
  }
  p->portable_id = 1;
}

void portable_fini(core_portable *p) {
  p->portable_id = 0;
  if (saw_error) {
    cold_puts("coremark: the run above reported an error, so this is a failure\n");
    cold_exit(1);
  }
}
