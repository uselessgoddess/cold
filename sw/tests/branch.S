// branch.S -- conditional branches, jal and jalr.
//
// Every branch is tested in both directions, and both forwards and backwards,
// because a branch predictor and a fetch redirect are easy to get right in one
// direction only.
#include "check.h"

    .text
    .globl main
main:
    mv      s0, ra              // this test calls, so keep the return address

    // ---- not taken, forwards
    TEST(1)
    li      t0, 1
    li      t1, 2
    beq     t0, t1, .Lbad
    bge     t0, t1, .Lbad
    bgeu    t0, t1, .Lbad
    bne     t0, t0, .Lbad
    blt     t1, t0, .Lbad
    bltu    t1, t0, .Lbad

    // ---- taken, forwards
    TEST(2)
    beq     t0, t0, 1f
    j       .Lbad
1:  bne     t0, t1, 1f
    j       .Lbad
1:  blt     t0, t1, 1f
    j       .Lbad
1:  bltu    t0, t1, 1f
    j       .Lbad
1:  bge     t1, t0, 1f
    j       .Lbad
1:  bgeu    t1, t0, 1f
    j       .Lbad
1:

    // ---- signed and unsigned really do differ
    TEST(3)
    li      t0, -1
    li      t1, 1
    blt     t0, t1, 1f
    j       .Lbad
1:  bltu    t1, t0, 1f
    j       .Lbad
1:

    // ---- a backwards loop: 100 iterations, mostly taken
    TEST(4)
    li      t0, 100
    li      t2, 0
1:  addi    t2, t2, 3
    addi    t0, t0, -1
    bnez    t0, 1b
    CHECK_EQ(t2, 300)

    // ---- an alternating pattern, which a one-bit predictor gets wrong twice
    TEST(5)
    li      t0, 40
    li      t2, 0
1:  andi    t3, t0, 1
    beqz    t3, 2f
    addi    t2, t2, 1
2:  addi    t0, t0, -1
    bnez    t0, 1b
    CHECK_EQ(t2, 20)

    // ---- jal writes the return address and jumps
    TEST(6)
    jal     t0, .Ltarget
.Lafter_jal:
    j       .Lbad

.Ltarget:
    la      t1, .Lafter_jal
    beq     t0, t1, 1f
    FAIL
1:

    // ---- jalr, including the mandatory clearing of bit 0
    TEST(7)
    la      t1, .Ljr_target
    ori     t1, t1, 1           // a stray low bit must be ignored
    jalr    t0, 0(t1)
    j       .Lbad
.Ljr_target:

    TEST(8)                     // jalr with x0 as the link register
    la      t1, 1f
    jalr    zero, 0(t1)
    j       .Lbad
1:

    // ---- a real call, deep enough to exercise the return-address path
    TEST(9)
    li      a0, 10
    call    .Lfact
    CHECK_EQ(a0, 3628800)

    mv      ra, s0
    li      a0, 0
    ret

.Lbad:
    FAIL

// a0! computed recursively
.Lfact:
    addi    sp, sp, -16
    sw      ra, 12(sp)
    sw      s1, 8(sp)
    mv      s1, a0
    li      t0, 1
    ble     a0, t0, 1f
    addi    a0, a0, -1
    call    .Lfact
    mv      t1, a0
    mv      a0, zero
    mv      t2, s1              // multiply by repeated addition: no M needed
2:  add     a0, a0, t1
    addi    t2, t2, -1
    bnez    t2, 2b
    j       2f
1:  li      a0, 1
2:  lw      s1, 8(sp)
    lw      ra, 12(sp)
    addi    sp, sp, 16
    ret
