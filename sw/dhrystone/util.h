#pragma once

#include "cold.h"

void setStats(int enable);

#define read_csr(name)                                                         \
  ({                                                                           \
    unsigned long __v;                                                         \
    __asm__ volatile("csrr %0, " #name : "=r"(__v));                           \
    __v;                                                                       \
  })
