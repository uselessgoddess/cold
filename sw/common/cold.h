// cold.h -- the whole runtime a program on a cold core gets.
//
// There is no operating system and no libc: printing, stopping and marking the
// region of interest are three stores to the simulator's MMIO device.
#pragma once

#include <stdarg.h>
#include <stdint.h>
#include <stddef.h>

#include "mmio.h"

static inline void cold_mmio_write(uint32_t addr, uint32_t value) {
  *(volatile uint32_t *)(uintptr_t)addr = value;
}

static inline void cold_putchar(int c) {
  cold_mmio_write(COLD_MMIO_PUTC, (uint32_t)c);
}

__attribute__((noreturn)) static inline void cold_exit(int code) {
  cold_mmio_write(COLD_MMIO_EXIT, (uint32_t)code);
  __builtin_unreachable();
}

// Everything between these two calls is reported separately, so a benchmark can
// exclude its own setup and printing from the numbers being compared.
static inline void cold_roi_begin(void) { cold_mmio_write(COLD_MMIO_ROI, 1); }
static inline void cold_roi_end(void) { cold_mmio_write(COLD_MMIO_ROI, 0); }

// The core's own counters; these are what a real chip would give you.
static inline uint32_t cold_cycles(void) {
  uint32_t v;
  __asm__ volatile("csrr %0, cycle" : "=r"(v));
  return v;
}

static inline uint32_t cold_instret(void) {
  uint32_t v;
  __asm__ volatile("csrr %0, instret" : "=r"(v));
  return v;
}

void cold_puts(const char *s);
void cold_put_dec(int32_t v);
void cold_put_udec(uint32_t v);
void cold_put_hex(uint32_t v);
void cold_report(const char *name, uint32_t cycles, uint32_t instret);

// %d %i %u %x %c %s %% with an optional width and zero pad, and nothing else.
// Programs written for this repository should prefer the calls above; this is
// here for the benchmarks that arrived from elsewhere already printing.
int cold_printf(const char *fmt, ...);
int cold_vprintf(const char *fmt, va_list ap);

// Called from the trap vector. Prints the cause and stops with exit code 70.
__attribute__((noreturn)) void cold_trap(uint32_t cause, uint32_t epc, uint32_t tval);

// A failed check stops the program with a non-zero exit code, which is all the
// harness needs to call the test a failure.
#define COLD_CHECK(cond)                                                       \
  do {                                                                         \
    if (!(cond)) {                                                             \
      cold_puts("check failed: " #cond " at " __FILE__ "\n");                  \
      cold_exit(1);                                                            \
    }                                                                          \
  } while (0)

#define COLD_CHECK_EQ(got, want)                                               \
  do {                                                                         \
    uint32_t g_ = (uint32_t)(got), w_ = (uint32_t)(want);                       \
    if (g_ != w_) {                                                            \
      cold_puts("check failed: " #got " == " #want " (got 0x");                \
      cold_put_hex(g_);                                                        \
      cold_puts(", want 0x");                                                  \
      cold_put_hex(w_);                                                        \
      cold_puts(") at " __FILE__ "\n");                                        \
      cold_exit(1);                                                            \
    }                                                                          \
  } while (0)

void *memcpy(void *dst, const void *src, size_t n);
void *memset(void *dst, int c, size_t n);
void *memmove(void *dst, const void *src, size_t n);
int   memcmp(const void *a, const void *b, size_t n);
size_t strlen(const char *s);
int   strcmp(const char *a, const char *b);
char *strcpy(char *dst, const char *src);
void *cold_malloc(size_t n);
