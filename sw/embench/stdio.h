// The three printing functions Embench's benchmarks use, and nothing else.
// Their definitions are in boardsupport.c, on top of libcold's formatter.
#pragma once
int printf(const char *fmt, ...);
int puts(const char *s);
int putchar(int c);
