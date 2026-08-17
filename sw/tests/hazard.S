#include "check.h"

    .text
    .globl main
main:
    la      s0, .Lscratch

    // ---- back to back: EX -> EX
    TEST(1)
    li      t0, 1
    addi    t1, t0, 1
    addi    t2, t1, 1
    addi    t3, t2, 1
    CHECK_EQ(t3, 4)

    // ---- distance two: MEM -> EX
    TEST(2)
    li      t0, 10
    nop
    addi    t1, t0, 5
    CHECK_EQ(t1, 15)

    // ---- distance three: WB -> EX
    TEST(3)
    li      t0, 100
    nop
    nop
    addi    t1, t0, 1
    CHECK_EQ(t1, 101)

    // ---- both operands come from different stages
    TEST(4)
    li      t0, 3
    li      t1, 4
    nop
    add     t2, t0, t1
    CHECK_EQ(t2, 7)

    // ---- the classic load-use
    TEST(5)
    li      t0, 0x1234
    sw      t0, 0(s0)
    lw      t1, 0(s0)
    addi    t2, t1, 1
    CHECK_EQ(t2, 0x1235)

    // ---- load feeding store addr and store value
    TEST(6)
    la      t0, .Lscratch
    sw      t0, 4(s0)
    lw      t1, 4(s0)
    li      t2, 0xabcd
    sw      t2, 8(t1)
    lw      t3, 8(s0)
    CHECK_EQ(t3, 0xabcd)

    // ---- load feeding branch condition
    TEST(7)
    li      t0, 7
    sw      t0, 12(s0)
    lw      t1, 12(s0)
    li      t2, 7
    bne     t1, t2, 1f
    j       2f
1:  FAIL
2:

    // ---- load feeding jump reg
    TEST(8)
    la      t0, 1f
    sw      t0, 16(s0)
    lw      t1, 16(s0)
    jr      t1
    FAIL
1:

    // ---- write to x0 must not be forwarded
    TEST(9)
    li      t0, 5
    add     zero, t0, t0
    add     t1, zero, zero
    CHECK_EQ(t1, 0)

    // ---- younger value wins
    TEST(10)
    li      t0, 1
    li      t0, 2
    addi    t1, t0, 0
    CHECK_EQ(t1, 2)

    // ---- store <-> load
    TEST(11)
    li      t0, 0xdeadbeef
    sw      t0, 20(s0)
    lw      t1, 20(s0)
    CHECK_EQ(t1, 0xdeadbeef)

    // ---- branch <- alu reg 
    TEST(12)
    li      t0, 0
    li      t1, 1
    sub     t2, t1, t1
    beq     t2, t0, 1f
    FAIL
1:

    li      a0, 0
    ret

    .bss
    .align  4
.Lscratch:
    .zero   64
