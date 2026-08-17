#include "cold.h"
#include "support.h"

void initialise_board(void) {}

void start_trigger(void) { cold_roi_begin(); }
void stop_trigger(void) { cold_roi_end(); }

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
