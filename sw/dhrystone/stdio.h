// stdio.h -- what Dhrystone means when it says <stdio.h>.
//
// There is no libc here, and the compiler runs with -nostdlibinc so the host's
// headers are not on the search path either. Dhrystone includes this for
// printf and for nothing else; sw/dhrystone/dhry_portme.c provides it.
#pragma once

int printf(const char *fmt, ...);
