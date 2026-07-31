// mmio.h -- the simulator's device map, shared by C and assembly.
//
// Keep this in step with sim/memory.h.
#ifndef COLD_MMIO_H
#define COLD_MMIO_H

#define COLD_MMIO_BASE 0x10000000
#define COLD_MMIO_PUTC (COLD_MMIO_BASE + 0x00)  // W: write a byte to the console
#define COLD_MMIO_EXIT (COLD_MMIO_BASE + 0x04)  // W: stop, value = exit code
#define COLD_MMIO_ROI  (COLD_MMIO_BASE + 0x08)  // W: 1 = begin, 0 = end
#define COLD_MMIO_CYC  (COLD_MMIO_BASE + 0x0C)  // R: simulated cycle count

#endif
