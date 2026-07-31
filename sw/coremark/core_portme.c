// core_portme.c -- the four things CoreMark needs from a platform: seeds, a
// clock, a console and a verdict.
//
// The clock is the core's own cycle counter, which is the honest unit here: a
// simulated core has no seconds until someone states a frequency, and stating
// one inside the benchmark would bake a guess into the program. So one CoreMark
// tick is one cycle, EE_TICKS_PER_SEC is 1, and the line CoreMark prints as
// "Total time (secs)" is a cycle count. Seconds, MHz and joules are `cold
// bench`'s business, where they are labelled as the model they are.
#include "coremark.h"

#include <stdarg.h>

#include "cold.h"
#include "core_portme.h"

// The 2K performance profile. seed4 is the iteration count CoreMark reads
// through a volatile so the compiler cannot fold the benchmark away.
volatile ee_s32 seed1_volatile = 0x0;
volatile ee_s32 seed2_volatile = 0x0;
volatile ee_s32 seed3_volatile = 0x66;
volatile ee_s32 seed4_volatile = ITERATIONS;
volatile ee_s32 seed5_volatile = 0;

ee_u32 default_num_contexts = 1;

static CORETIMETYPE start_cycles, stop_cycles;

// Set by ee_printf when CoreMark prints a complaint about its own results.
static int saw_error;

// start_time and stop_time bracket exactly the code CoreMark wants timed, so
// they are also the right place for the region-of-interest markers: the
// harness then reports the kernels separately from the setup and the printing.
void start_time(void) {
  cold_roi_begin();
  start_cycles = cold_cycles();
}

void stop_time(void) {
  stop_cycles = cold_cycles();
  cold_roi_end();
}

CORE_TICKS get_time(void) { return (CORE_TICKS)(stop_cycles - start_cycles); }

// One tick per second, i.e. the identity: see the note at the top.
secs_ret time_in_secs(CORE_TICKS ticks) { return (secs_ret)ticks; }

// One 2000-byte block, taken before the timed region and never given back, so
// the allocator is not part of what is being measured. See core_portme.h for
// why the benchmark's own static block cannot be used instead.
void *portable_malloc(ee_size_t size) { return cold_malloc(size); }
void portable_free(void *p) { (void)p; }

// CoreMark prints through this and nothing else; the formatting is libcold's,
// which Dhrystone's port uses too. What is specific to CoreMark is the sniffing
// below: the benchmark reports a wrong CRC by printing it and carrying on -- see
// portable_fini for why that matters and what this flag does about it.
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
  // CoreMark's main returns zero whatever happened: a wrong CRC is printed and
  // then forgotten. A harness that reported that run as a fast one would be
  // rewarding a broken core for skipping work, so the port fails the program
  // instead. This is the last thing main does, so the output is complete.
  if (saw_error) {
    cold_puts("coremark: the run above reported an error, so this is a failure\n");
    cold_exit(1);
  }
}
