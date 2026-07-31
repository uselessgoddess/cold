// Embench allocates through beebsc's own heap (malloc_beebs and friends), so
// what is left for this header is the odd exit path and the size types.
#pragma once
#include <stddef.h>
void  abort(void);
void *malloc(size_t n);
void  free(void *p);
