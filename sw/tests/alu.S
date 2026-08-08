// alu.S -- every RV32I arithmetic and logic instruction, edges included.
#include "check.h"

    .text
    .globl main
main:
    // ---- add / addi, including wraparound
    TEST(1)
    li      t0, 0x7fffffff
    li      t1, 1
    add     t2, t0, t1
    CHECK_EQ(t2, 0x80000000)

    TEST(2)
    li      t0, -1
    addi    t2, t0, -1
    CHECK_EQ(t2, -2)

    TEST(3)                     // the immediate is sign-extended
    li      t0, 0
    addi    t2, t0, -2048
    CHECK_EQ(t2, -2048)

    // ---- sub
    TEST(4)
    li      t0, 0x80000000
    li      t1, 1
    sub     t2, t0, t1
    CHECK_EQ(t2, 0x7fffffff)

    // ---- lui / auipc
    TEST(5)
    lui     t0, 0xfedcb
    CHECK_EQ(t0, 0xfedcb000)

    TEST(6)                     // auipc reads the PC of the auipc itself
1:  auipc   t0, 0
    la      t1, 1b
    beq     t0, t1, 8880f
    FAIL
8880:

    // ---- logic
    TEST(7)
    li      t0, 0xff00ff00
    li      t1, 0x0f0f0f0f
    and     t2, t0, t1
    CHECK_EQ(t2, 0x0f000f00)

    TEST(8)
    or      t2, t0, t1
    CHECK_EQ(t2, 0xff0fff0f)

    TEST(9)
    xor     t2, t0, t1
    CHECK_EQ(t2, 0xf00ff00f)

    TEST(10)
    li      t0, 0x12345678
    andi    t2, t0, -1
    CHECK_EQ(t2, 0x12345678)

    TEST(11)
    xori    t2, t0, -1          // the canonical "not"
    CHECK_EQ(t2, 0xedcba987)

    // ---- shifts, including the zero and 31 cases
    TEST(12)
    li      t0, 0x80000001
    srl     t2, t0, zero
    CHECK_EQ(t2, 0x80000001)

    TEST(13)
    li      t1, 31
    srl     t2, t0, t1
    CHECK_EQ(t2, 1)

    TEST(14)
    sra     t2, t0, t1
    CHECK_EQ(t2, -1)

    TEST(15)
    srai    t2, t0, 4
    CHECK_EQ(t2, 0xf8000000)

    TEST(16)
    li      t0, 1
    sll     t2, t0, t1
    CHECK_EQ(t2, 0x80000000)

    TEST(17)                    // only the low five bits of the shift count
    li      t0, 1
    li      t1, 0xffffffe1
    sll     t2, t0, t1
    CHECK_EQ(t2, 2)

    // ---- comparisons
    TEST(18)
    li      t0, -1
    li      t1, 1
    slt     t2, t0, t1
    CHECK_EQ(t2, 1)

    TEST(19)
    sltu    t2, t0, t1
    CHECK_EQ(t2, 0)             // -1 is the largest unsigned value

    TEST(20)
    slti    t2, t0, 0
    CHECK_EQ(t2, 1)

    TEST(21)
    sltiu   t2, t0, -1
    CHECK_EQ(t2, 0)

    // ---- x0 is a black hole
    TEST(22)
    li      t0, 0x5a5a5a5a
    add     zero, t0, t0
    CHECK_EQ(zero, 0)

    li      a0, 0
    ret
