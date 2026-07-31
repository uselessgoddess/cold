// muldiv.S -- the M extension, including the two results the spec pins down
// that hardware likes to get wrong: divide by zero and the signed overflow.
//
// The back-to-back sequences matter as much as the values: a multi-cycle unit
// that fails to clear its done flag will hand the second instruction the first
// one's result.
#include "check.h"

    .text
    .globl main
main:
    // ---- mul
    TEST(1)
    li      t0, 6
    li      t1, 7
    mul     t2, t0, t1
    CHECK_EQ(t2, 42)

    TEST(2)                     // only the low half is kept
    li      t0, 0x40000000
    li      t1, 4
    mul     t2, t0, t1
    CHECK_EQ(t2, 0)

    TEST(3)
    li      t0, -1
    li      t1, -1
    mul     t2, t0, t1
    CHECK_EQ(t2, 1)

    // ---- the three high-half flavours
    TEST(4)
    li      t0, -1
    li      t1, -1
    mulh    t2, t0, t1
    CHECK_EQ(t2, 0)

    TEST(5)
    mulhu   t2, t0, t1
    CHECK_EQ(t2, 0xfffffffe)

    TEST(6)
    mulhsu  t2, t0, t1          // -1 * 4294967295
    CHECK_EQ(t2, 0xffffffff)

    TEST(7)
    li      t0, 0x7fffffff
    li      t1, 0x7fffffff
    mulh    t2, t0, t1
    CHECK_EQ(t2, 0x3fffffff)

    TEST(8)
    li      t0, 0x80000000
    li      t1, 0x80000000
    mulh    t2, t0, t1
    CHECK_EQ(t2, 0x40000000)

    TEST(9)
    mulhu   t2, t0, t1
    CHECK_EQ(t2, 0x40000000)

    // ---- back to back, different operands each time
    TEST(10)
    li      t0, 3
    li      t1, 5
    mul     t2, t0, t1
    li      t0, 7
    li      t1, 11
    mul     t3, t0, t1
    li      t0, 13
    li      t1, 17
    mul     t4, t0, t1
    CHECK_EQ(t2, 15)
    TEST(11)
    CHECK_EQ(t3, 77)
    TEST(12)
    CHECK_EQ(t4, 221)

    // ---- signed division rounds towards zero
    TEST(13)
    li      t0, 20
    li      t1, 6
    div     t2, t0, t1
    CHECK_EQ(t2, 3)
    TEST(14)
    rem     t2, t0, t1
    CHECK_EQ(t2, 2)

    TEST(15)
    li      t0, -20
    div     t2, t0, t1
    CHECK_EQ(t2, -3)
    TEST(16)
    rem     t2, t0, t1          // the remainder takes the dividend's sign
    CHECK_EQ(t2, -2)

    TEST(17)
    li      t0, 20
    li      t1, -6
    div     t2, t0, t1
    CHECK_EQ(t2, -3)
    TEST(18)
    rem     t2, t0, t1
    CHECK_EQ(t2, 2)

    TEST(19)
    li      t0, -20
    li      t1, -6
    div     t2, t0, t1
    CHECK_EQ(t2, 3)
    TEST(20)
    rem     t2, t0, t1
    CHECK_EQ(t2, -2)

    // ---- unsigned division
    TEST(21)
    li      t0, -1              // 4294967295
    li      t1, 2
    divu    t2, t0, t1
    CHECK_EQ(t2, 0x7fffffff)
    TEST(22)
    remu    t2, t0, t1
    CHECK_EQ(t2, 1)

    // ---- divide by zero: the spec says all ones and the dividend
    TEST(23)
    li      t0, 1234
    li      t1, 0
    div     t2, t0, t1
    CHECK_EQ(t2, -1)
    TEST(24)
    rem     t2, t0, t1
    CHECK_EQ(t2, 1234)
    TEST(25)
    divu    t2, t0, t1
    CHECK_EQ(t2, 0xffffffff)
    TEST(26)
    remu    t2, t0, t1
    CHECK_EQ(t2, 1234)

    // ---- the one signed overflow
    TEST(27)
    li      t0, 0x80000000
    li      t1, -1
    div     t2, t0, t1
    CHECK_EQ(t2, 0x80000000)
    TEST(28)
    rem     t2, t0, t1
    CHECK_EQ(t2, 0)

    // ---- back-to-back divides with different operands
    TEST(29)
    li      t0, 100
    li      t1, 7
    div     t2, t0, t1
    li      t0, 99
    li      t1, 9
    div     t3, t0, t1
    li      t0, 81
    li      t1, 4
    rem     t4, t0, t1
    CHECK_EQ(t2, 14)
    TEST(30)
    CHECK_EQ(t3, 11)
    TEST(31)
    CHECK_EQ(t4, 1)

    // ---- a divide immediately after a multiply
    TEST(32)
    li      t0, 12
    li      t1, 12
    mul     t2, t0, t1
    li      t1, 5
    div     t3, t2, t1
    CHECK_EQ(t3, 28)

    // ---- a multiply whose result is consumed straight away
    TEST(33)
    li      t0, 9
    li      t1, 9
    mul     t2, t0, t1
    addi    t2, t2, 1
    CHECK_EQ(t2, 82)

    // ---- a divide feeding a branch
    TEST(34)
    li      t0, 45
    li      t1, 9
    div     t2, t0, t1
    li      t3, 5
    beq     t2, t3, 1f
    FAIL
1:

    li      a0, 0
    ret
