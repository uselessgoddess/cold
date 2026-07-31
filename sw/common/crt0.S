// crt0.S -- reset vector for programs running on a cold core.
//
// The core starts fetching at BOOT_ADDR, which the linker script and the
// simulator both put at 0x80000000, so .text.init has to come first.
#include "mmio.h"

    .section .text.init, "ax"
    .globl _start
    .type  _start, @function
_start:
    .option push
    .option norelax
    la      gp, __global_pointer$
    .option pop
    la      sp, __stack_top

    // any trap in these programs is a bug: report it and stop
    la      t0, _trap_entry
    csrw    mtvec, t0

    // .bss is not in the ELF image, and while simulated memory starts cleared
    // a program may well be run twice in one simulator some day
    la      t0, __bss_start
    la      t1, __bss_end
1:  bgeu    t0, t1, 2f
    sw      zero, 0(t0)
    addi    t0, t0, 4
    j       1b
2:

    li      a0, 0                   // argc
    li      a1, 0                   // argv
    call    main
    // main's return value is the exit code
    li      t0, COLD_MMIO_EXIT
    sw      a0, 0(t0)
    // the store above stops the simulation; if it somehow does not, wedge
3:  j       3b
    .size _start, . - _start

// ---------------------------------------------------------------------------
// Trap entry. Nothing here returns, so there is no context to save.
// ---------------------------------------------------------------------------
    .align 4
    .globl _trap_entry
    .type  _trap_entry, @function
_trap_entry:
    csrr    a0, mcause
    csrr    a1, mepc
    csrr    a2, mtval
    la      sp, __stack_top         // the trap may have come from a bad sp
    call    cold_trap
4:  j       4b
    .size _trap_entry, . - _trap_entry

// ---------------------------------------------------------------------------
// Failure path for the assembly tests: a0 holds the number of the check.
// ---------------------------------------------------------------------------
    .globl cold_asm_fail
    .type  cold_asm_fail, @function
cold_asm_fail:
    mv      s0, a0
    la      a0, .Lfailmsg
    call    cold_puts
    mv      a0, s0
    call    cold_put_udec
    li      t0, COLD_MMIO_PUTC
    li      t1, '\n'
    sw      t1, 0(t0)
    li      t0, COLD_MMIO_EXIT
    sw      s0, 0(t0)
5:  j       5b
    .size cold_asm_fail, . - cold_asm_fail

    .section .rodata
.Lfailmsg:
    .asciz "check failed: #"
