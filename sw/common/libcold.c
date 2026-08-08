// libcold.c -- the few library functions a bare-metal program cannot avoid.
#include "cold.h"

void cold_puts(const char *s) {
  while (*s) cold_putchar(*s++);
}

void cold_put_udec(uint32_t v) {
  char buf[10];
  int  n = 0;
  if (v == 0) {
    cold_putchar('0');
    return;
  }
  while (v) {
    buf[n++] = (char)('0' + (v % 10));
    v /= 10;
  }
  while (n) cold_putchar(buf[--n]);
}

void cold_put_dec(int32_t v) {
  if (v < 0) {
    cold_putchar('-');
    cold_put_udec((uint32_t)(-(int64_t)v));
  } else {
    cold_put_udec((uint32_t)v);
  }
}

void cold_put_hex(uint32_t v) {
  static const char digits[] = "0123456789abcdef";
  for (int i = 7; i >= 0; i--) cold_putchar(digits[(v >> (i * 4)) & 0xf]);
}

void cold_report(const char *name, uint32_t cycles, uint32_t instret) {
  cold_puts(name);
  cold_puts(": cycles=");
  cold_put_udec(cycles);
  cold_puts(" instret=");
  cold_put_udec(instret);
  cold_putchar('\n');
}

// ---------------------------------------------------------------------------
// Just enough printf. It exists for the benchmarks that came from outside --
// CoreMark and Dhrystone both print their results and their self-checks
// through one -- and it is deliberately small: %d %u %x %c %s %%, a width, a
// zero pad, and the length letters consumed and ignored, because on a 32-bit
// target `long` and `int` are the same thing. Anything else prints a marker
// rather than nothing, since a conversion this does not know about means the
// caller is expecting output that is silently missing.
// ---------------------------------------------------------------------------
static int put_uns(uint32_t v, uint32_t base, int width, char pad) {
  char buf[32];
  int  n = 0, out = 0;
  do {
    uint32_t d = v % base;
    buf[n++] = (char)(d < 10 ? '0' + d : 'a' + d - 10);
    v /= base;
  } while (v && n < (int)sizeof(buf));
  for (int i = n; i < width; i++, out++) cold_putchar(pad);
  while (n--) {
    cold_putchar(buf[n]);
    out++;
  }
  return out;
}

int cold_vprintf(const char *fmt, va_list ap) {
  int out = 0;
  for (const char *p = fmt; *p; p++) {
    if (*p != '%') {
      cold_putchar(*p);
      out++;
      continue;
    }
    p++;
    char pad = ' ';
    int  width = 0;
    if (*p == '0') {
      pad = '0';
      p++;
    }
    while (*p >= '0' && *p <= '9') width = width * 10 + (*p++ - '0');
    while (*p == 'l' || *p == 'h' || *p == 'z') p++;
    switch (*p) {
      case 'd': {
        int32_t v = va_arg(ap, int32_t);
        if (v < 0) {
          cold_putchar('-');
          out++;
          out += put_uns((uint32_t)(-(int64_t)v), 10, width, pad);
        } else {
          out += put_uns((uint32_t)v, 10, width, pad);
        }
        break;
      }
      case 'i': out += put_uns((uint32_t)va_arg(ap, int32_t), 10, width, pad); break;
      case 'u': out += put_uns(va_arg(ap, uint32_t), 10, width, pad); break;
      case 'x':
      case 'p': out += put_uns(va_arg(ap, uint32_t), 16, width, pad); break;
      case 'c':
        cold_putchar(va_arg(ap, int));
        out++;
        break;
      case 's': {
        const char *s = va_arg(ap, const char *);
        while (*s) {
          cold_putchar(*s++);
          out++;
        }
        break;
      }
      case '%':
        cold_putchar('%');
        out++;
        break;
      default:
        cold_puts("<%");
        cold_putchar(*p ? *p : '?');
        cold_puts(" unsupported>");
        break;
    }
    if (!*p) break;
  }
  return out;
}

int cold_printf(const char *fmt, ...) {
  va_list ap;
  va_start(ap, fmt);
  int n = cold_vprintf(fmt, ap);
  va_end(ap);
  return n;
}

static const char *cause_name(uint32_t cause) {
  switch (cause) {
    case 0:  return "instruction address misaligned";
    case 1:  return "instruction access fault";
    case 2:  return "illegal instruction";
    case 3:  return "breakpoint";
    case 4:  return "load address misaligned";
    case 5:  return "load access fault";
    case 6:  return "store address misaligned";
    case 7:  return "store access fault";
    case 11: return "environment call";
    default: return "unknown";
  }
}

void cold_trap(uint32_t cause, uint32_t epc, uint32_t tval) {
  cold_puts("\n*** trap: ");
  cold_puts(cause_name(cause));
  cold_puts(" (mcause=0x");
  cold_put_hex(cause);
  cold_puts(" mepc=0x");
  cold_put_hex(epc);
  cold_puts(" mtval=0x");
  cold_put_hex(tval);
  cold_puts(")\n");
  cold_exit(70);
}

// ---------------------------------------------------------------------------
// string.h, the parts that get called
// ---------------------------------------------------------------------------
void *memcpy(void *dst, const void *src, size_t n) {
  unsigned char       *d = (unsigned char *)dst;
  const unsigned char *s = (const unsigned char *)src;
  // word at a time when both ends line up; benchmarks lean on this hard
  if ((((uintptr_t)d | (uintptr_t)s) & 3u) == 0) {
    while (n >= 4) {
      *(uint32_t *)d = *(const uint32_t *)s;
      d += 4;
      s += 4;
      n -= 4;
    }
  }
  while (n--) *d++ = *s++;
  return dst;
}

void *memset(void *dst, int c, size_t n) {
  unsigned char *d = (unsigned char *)dst;
  uint32_t       w = (uint32_t)(unsigned char)c;
  w |= w << 8;
  w |= w << 16;
  if (((uintptr_t)d & 3u) == 0) {
    while (n >= 4) {
      *(uint32_t *)d = w;
      d += 4;
      n -= 4;
    }
  }
  while (n--) *d++ = (unsigned char)c;
  return dst;
}

void *memmove(void *dst, const void *src, size_t n) {
  unsigned char       *d = (unsigned char *)dst;
  const unsigned char *s = (const unsigned char *)src;
  if (d == s || n == 0) return dst;
  if (d < s) return memcpy(dst, src, n);
  d += n;
  s += n;
  while (n--) *--d = *--s;
  return dst;
}

int memcmp(const void *a, const void *b, size_t n) {
  const unsigned char *x = (const unsigned char *)a;
  const unsigned char *y = (const unsigned char *)b;
  while (n--) {
    if (*x != *y) return (int)*x - (int)*y;
    x++;
    y++;
  }
  return 0;
}

size_t strlen(const char *s) {
  const char *p = s;
  while (*p) p++;
  return (size_t)(p - s);
}

int strcmp(const char *a, const char *b) {
  while (*a && *a == *b) {
    a++;
    b++;
  }
  return (int)(unsigned char)*a - (int)(unsigned char)*b;
}

char *strcpy(char *dst, const char *src) {
  char *d = dst;
  while ((*d++ = *src++)) {
  }
  return dst;
}

// ---------------------------------------------------------------------------
// A bump allocator over the heap the linker script reserved. Nothing here ever
// frees, which is exactly what these programs need.
// ---------------------------------------------------------------------------
extern char __heap_start[];
extern char __heap_end[];
static char *heap_ptr = 0;

void *cold_malloc(size_t n) {
  if (!heap_ptr) heap_ptr = __heap_start;
  n = (n + 7u) & ~(size_t)7u;
  if (heap_ptr + n > __heap_end) {
    cold_puts("out of heap\n");
    cold_exit(71);
  }
  void *p = heap_ptr;
  heap_ptr += n;
  return p;
}

void *malloc(size_t n) { return cold_malloc(n); }
void  free(void *p) { (void)p; }

// ---------------------------------------------------------------------------
// Soft multiply and divide, for core variants built without the M extension.
// The compiler emits calls to these names when -march has no `m`.
// ---------------------------------------------------------------------------
#ifndef __riscv_mul
int32_t __mulsi3(uint32_t a, uint32_t b) {
  uint32_t r = 0;
  while (b) {
    if (b & 1u) r += a;
    a <<= 1;
    b >>= 1;
  }
  return (int32_t)r;
}

// A 64-bit multiply on a 32-bit machine is a compiler-rt call on any core; with
// the M extension clang expands it inline from mul and mulhu, and without one
// it asks for this. Shift and add, like the above -- the two low words are the
// only place a carry can come from, and it is already in the accumulator.
uint64_t __muldi3(uint64_t a, uint64_t b) {
  uint64_t r = 0;
  while (b) {
    if (b & 1u) r += a;
    a <<= 1;
    b >>= 1;
  }
  return r;
}
#endif

#ifndef __riscv_div
static uint32_t udivmod(uint32_t a, uint32_t b, uint32_t *rem) {
  uint32_t q = 0, r = 0;
  if (b == 0) {  // the hardware returns all-ones / the dividend; match it
    if (rem) *rem = a;
    return 0xFFFFFFFFu;
  }
  for (int i = 31; i >= 0; i--) {
    r = (r << 1) | ((a >> i) & 1u);
    if (r >= b) {
      r -= b;
      q |= 1u << i;
    }
  }
  if (rem) *rem = r;
  return q;
}

uint32_t __udivsi3(uint32_t a, uint32_t b) { return udivmod(a, b, 0); }

uint32_t __umodsi3(uint32_t a, uint32_t b) {
  uint32_t r;
  udivmod(a, b, &r);
  return r;
}

int32_t __divsi3(int32_t a, int32_t b) {
  int      neg = 0;
  uint32_t ua, ub, q;
  if (a < 0) {
    ua  = (uint32_t)(-(int64_t)a);
    neg = !neg;
  } else {
    ua = (uint32_t)a;
  }
  if (b < 0) {
    ub  = (uint32_t)(-(int64_t)b);
    neg = !neg;
  } else {
    ub = (uint32_t)b;
  }
  q = udivmod(ua, ub, 0);
  return neg ? -(int32_t)q : (int32_t)q;
}

int32_t __modsi3(int32_t a, int32_t b) {
  int      neg = a < 0;
  uint32_t ua  = neg ? (uint32_t)(-(int64_t)a) : (uint32_t)a;
  uint32_t ub  = b < 0 ? (uint32_t)(-(int64_t)b) : (uint32_t)b;
  uint32_t r;
  udivmod(ua, ub, &r);
  return neg ? -(int32_t)r : (int32_t)r;
}
#endif
