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

static void put_uns(unsigned long v, unsigned base, int width, char pad) {
  char buf[32];
  int n = 0;
  do {
    unsigned d = (unsigned)(v % base);
    buf[n++] = (char)(d < 10 ? '0' + d : 'a' + d - 10);
    v /= base;
  } while (v && n < (int)sizeof(buf));
  for (int i = n; i < width; i++) cold_putchar(pad);
  while (n--) cold_putchar(buf[n]);
}

// Enough printf for CoreMark and no more: it uses %d, %u, %lu, %s and %04x,
// and a wider implementation would be code nobody in this repository calls.
int ee_printf(const char *fmt, ...) {
  // CoreMark reports a wrong CRC by printing it and carrying on -- see
  // portable_fini for why that matters and what this flag does about it.
  for (const char *p = fmt; *p; p++) {
    if ((p[0] == 'E' && p[1] == 'R' && p[2] == 'R' && p[3] == 'O' && p[4] == 'R') ||
        (p[0] == 'E' && p[1] == 'r' && p[2] == 'r' && p[3] == 'o' && p[4] == 'r')) {
      saw_error = 1;
      break;
    }
  }

  va_list ap;
  va_start(ap, fmt);
  for (const char *p = fmt; *p; p++) {
    if (*p != '%') {
      cold_putchar(*p);
      continue;
    }
    p++;
    char pad = ' ';
    int width = 0;
    if (*p == '0') {
      pad = '0';
      p++;
    }
    while (*p >= '0' && *p <= '9') width = width * 10 + (*p++ - '0');
    // CoreMark writes %lu for its sizes; the length is irrelevant on a 32-bit
    // target but the letter still has to be consumed.
    int is_long = 0;
    while (*p == 'l' || *p == 'h' || *p == 'z') {
      is_long |= (*p == 'l');
      p++;
    }
    switch (*p) {
      case 'd': {
        long v = is_long ? va_arg(ap, long) : va_arg(ap, int);
        if (v < 0) {
          cold_putchar('-');
          v = -v;
        }
        put_uns((unsigned long)v, 10, width, pad);
        break;
      }
      case 'u': put_uns(is_long ? va_arg(ap, unsigned long) : va_arg(ap, unsigned), 10, width, pad); break;
      case 'x': put_uns(is_long ? va_arg(ap, unsigned long) : va_arg(ap, unsigned), 16, width, pad); break;
      case 'c': cold_putchar(va_arg(ap, int)); break;
      case 's': cold_puts(va_arg(ap, const char *)); break;
      case '%': cold_putchar('%'); break;
      // An unknown conversion means this port is out of date with the
      // benchmark, and silently printing nothing would hide it.
      default:
        cold_puts("<%");
        cold_putchar(*p ? *p : '?');
        cold_puts(" unsupported>");
        break;
    }
    if (!*p) break;
  }
  va_end(ap);
  return 0;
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
