#include "mmio.h"

// ---- _start symbol ----
    .section .text.init, "ax"
    .globl _start
    .type  _start, @function
_start:
    .option push
    .option norelax
    la      gp, __global_pointer$
    .option pop
    la      sp, __stack_top

    // any trap is a bug
    la      t0, _trap_entry
    csrw    mtvec, t0

    // zeroize .bss section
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
    // main ret exit code
    li      t0, COLD_MMIO_EXIT
    sw      a0, 0(t0)
3:  j       3b
    .size _start, . - _start

// ---- trap entry ----
    .align 4
    .globl _trap_entry
    .type  _trap_entry, @function
_trap_entry:
    csrr    a0, mcause
    csrr    a1, mepc
    csrr    a2, mtval
    la      sp, __stack_top
    call    cold_trap
4:  j       4b
    .size _trap_entry, . - _trap_entry

// ---- asm failure ----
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
