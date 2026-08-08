// core_portme.h -- CoreMark's platform layer, filled in for a cold core.
//
// EEMBC ships a barebones port that is mostly #error markers where the timer,
// the console and the memory block go; this is those holes filled with cold's
// cycle counter and its MMIO console. The benchmark sources themselves stay
// exactly as EEMBC published them -- sw/fetch-coremark.sh puts them in
// third_party/coremark and nothing here edits them. That is CoreMark's own run
// rule and it is also the only way the number means anything.
//
// The run is the 2K performance profile: seeds 0, 0, 0x66 over 2000 bytes,
// which is the one profile whose CRCs are published, so this doubles as a
// correctness check. See sw/coremark/core_portme.c for what happens when a CRC
// comes out wrong.
#ifndef CORE_PORTME_H
#define CORE_PORTME_H

#include "cold.h"

// There is no libc, no clock, no stdio and no floating point unit. Every one
// of these is CoreMark asking what the platform has, and the answer is cold's
// MMIO device and nothing else.
#define HAS_FLOAT  0
#define HAS_TIME_H 0
#define USE_CLOCK  0
#define HAS_STDIO  0
#define HAS_PRINTF 0

// The memory block comes from portable_malloc, which here is one bump of a
// pointer before the timed region -- so this costs the benchmark nothing and
// still is not MEM_STATIC. It cannot be: CoreMark's static block is declared
// `ee_u8 static_memblk[TOTAL_DATA_SIZE]`, an array of bytes with an alignment
// of one, and core_list_init then casts it to `list_head *` and stores words
// through it. On a host that is a slow unaligned access; on a core that traps
// on them, as RISC-V permits and frost does, it is a fault before the first
// kernel starts. Nothing in this port may fix that in core_main.c, and picking
// an allocator that returns aligned memory is the fix EEMBC left us. See
// cold_malloc in sw/common/libcold.c: eight-byte aligned, out of a 1 MiB heap.
#define MEM_METHOD   MEM_MALLOC
#define MEM_LOCATION "HEAP (a bump pointer, allocated once before the run)"
#define SEED_METHOD  SEED_VOLATILE

// One context: cold is a single core, and MULTITHREAD > 1 would need a way to
// start one. A giga-multithreaded core would define these differently, which
// is the point of them being here.
#define MULTITHREAD 1
#define USE_PTHREAD 0
#define USE_FORK    0
#define USE_SOCKET  0

// crt0 calls main(0, 0) and uses its return value as the exit code.
#define MAIN_HAS_NOARGC   0
#define MAIN_HAS_NORETURN 0

// Fixed, and not the self-calibrating 0. CoreMark's calibration loop runs the
// benchmark until a second of wall clock has passed, and a second of simulated
// wall clock is minutes of real one. One iteration is a couple of million
// cycles, which is a long benchmark by this harness's standards and still runs
// in about a second of simulation.
#ifndef ITERATIONS
#define ITERATIONS 1
#endif

// Printed by CoreMark, used by nobody. The real flags are in sw.rs's cflags(),
// which the harness prints with `cold build -v`.
#define COMPILER_VERSION __VERSION__
#define COMPILER_FLAGS   "the cold harness defaults; see cold build -v"

// The 2K performance run: this is what seeds 0/0/0x66 and 2000 bytes are, and
// saying so here stops CoreMark from guessing from TOTAL_DATA_SIZE.
#define PERFORMANCE_RUN 1

typedef signed short   ee_s16;
typedef unsigned short ee_u16;
typedef signed int     ee_s32;
typedef double         ee_f32;
typedef unsigned char  ee_u8;
typedef unsigned int   ee_u32;
typedef ee_u32         ee_ptr_int;
typedef size_t         ee_size_t;

#ifndef NULL
#define NULL ((void *)0)
#endif

// Round up to the next 32-bit boundary; the matrix kernel needs its blocks
// aligned. Straight from EEMBC's port, because the benchmark depends on it.
#define align_mem(x) (void *)(4 + (((ee_ptr_int)(x) - 1) & ~3))

#define CORETIMETYPE ee_u32
typedef ee_u32 CORE_TICKS;

extern ee_u32 default_num_contexts;

typedef struct CORE_PORTABLE_S {
  ee_u8 portable_id;
} core_portable;

void portable_init(core_portable *p, int *argc, char *argv[]);
void portable_fini(core_portable *p);

int ee_printf(const char *fmt, ...);

#endif /* CORE_PORTME_H */
