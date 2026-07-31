// boardsupport.c -- what Embench calls "the board": a pair of brackets around
// the timed region, plus the handful of library functions its benchmarks call
// that libcold does not already have.
//
// Embench's own board files start and stop a timer, because on real hardware
// somebody has to. Here the simulator counts the cycles, so the triggers only
// have to say where the region of interest begins and ends -- which is the
// same measurement without the calibration, the warm-up or the stopwatch.
#include "cold.h"
#include "support.h"

void initialise_board(void) {
  // Nothing to initialise: the linker script placed the stack and the heap,
  // crt0 zeroed .bss, and there are no caches to warm.
}

void start_trigger(void) { cold_roi_begin(); }
void stop_trigger(void) { cold_roi_end(); }

// ---------------------------------------------------------------------------
// The library Embench expects to find. libcold has the memory and string
// functions already; these are the rest, and they are here rather than in
// libcold because nothing else in this repository has ever wanted them.
// ---------------------------------------------------------------------------

int printf(const char *fmt, ...) {
  va_list ap;
  va_start(ap, fmt);
  int n = cold_vprintf(fmt, ap);
  va_end(ap);
  return n;
}

int puts(const char *s) {
  cold_puts(s);
  cold_putchar('\n');
  return 0;
}

int putchar(int c) {
  cold_putchar(c);
  return c;
}

// Reached only from a benchmark that has decided its own data is wrong. Exit
// code 70 is the one libcold's trap handler uses for "the program gave up",
// and `cold bench` reports any non-zero code as a failure.
void abort(void) { cold_exit(70); }

char *strchr(const char *s, int c) {
  for (;; s++) {
    if (*s == (char)c) return (char *)s;
    if (*s == '\0') return 0;
  }
}

int tolower(int c) { return (c >= 'A' && c <= 'Z') ? c + ('a' - 'A') : c; }
int toupper(int c) { return (c >= 'a' && c <= 'z') ? c - ('a' - 'A') : c; }
int isdigit(int c) { return c >= '0' && c <= '9'; }
int isspace(int c) { return c == ' ' || (c >= '\t' && c <= '\r'); }
int isalpha(int c) { return (c | 32) >= 'a' && (c | 32) <= 'z'; }
int isalnum(int c) { return isalpha(c) || isdigit(c); }
int isxdigit(int c) { return isdigit(c) || ((c | 32) >= 'a' && (c | 32) <= 'f'); }
