// Functions, not the table-and-macro implementation a real libc uses: the
// benchmarks that call these call them a handful of times outside anything
// timed, and a lookup table would be another 256 bytes of somebody's cache.
#pragma once
int tolower(int c);
int toupper(int c);
int isdigit(int c);
int isspace(int c);
int isalpha(int c);
int isalnum(int c);
int isxdigit(int c);
