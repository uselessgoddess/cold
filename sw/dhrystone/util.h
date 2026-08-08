// util.h -- shadows riscv-tests' benchmarks/common/util.h.
//
// Theirs talks to a host through HTIF and pulls in their whole benchmark
// runtime; the only thing Dhrystone actually uses from it is setStats, plus
// read_csr, which dhrystone.h expands into its timer. Putting our own copy
// first on the include path is why sw/dhrystone builds against the benchmark
// sources without touching them.
#pragma once

#include "cold.h"

// Called with 1 the instant before the timed loop and with 0 the instant
// after. That is the region of interest, and on the way out it is also where
// the results are checked -- see dhry_portme.c.
void setStats(int enable);

#define read_csr(name)                                                         \
  ({                                                                           \
    unsigned long __v;                                                         \
    __asm__ volatile("csrr %0, " #name : "=r"(__v));                           \
    __v;                                                                       \
  })
