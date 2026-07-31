// mem.S -- byte, halfword and word accesses, sign extension and byte enables.
#include "check.h"

    .text
    .globl main
main:
    la      s0, .Lbuf

    // ---- word round trip
    TEST(1)
    li      t0, 0x12345678
    sw      t0, 0(s0)
    lw      t1, 0(s0)
    CHECK_EQ(t1, 0x12345678)

    // ---- the four bytes of a little-endian word
    TEST(2)
    lbu     t1, 0(s0)
    CHECK_EQ(t1, 0x78)
    TEST(3)
    lbu     t1, 1(s0)
    CHECK_EQ(t1, 0x56)
    TEST(4)
    lbu     t1, 2(s0)
    CHECK_EQ(t1, 0x34)
    TEST(5)
    lbu     t1, 3(s0)
    CHECK_EQ(t1, 0x12)

    // ---- halfwords
    TEST(6)
    lhu     t1, 0(s0)
    CHECK_EQ(t1, 0x5678)
    TEST(7)
    lhu     t1, 2(s0)
    CHECK_EQ(t1, 0x1234)

    // ---- sign extension
    TEST(8)
    li      t0, 0xff80ff80
    sw      t0, 4(s0)
    lb      t1, 4(s0)
    CHECK_EQ(t1, 0xffffff80)
    TEST(9)
    lbu     t1, 4(s0)
    CHECK_EQ(t1, 0x80)
    TEST(10)
    lh      t1, 4(s0)
    CHECK_EQ(t1, 0xffffff80)
    TEST(11)
    lh      t1, 6(s0)
    CHECK_EQ(t1, 0xffffff80)
    TEST(12)
    lhu     t1, 6(s0)
    CHECK_EQ(t1, 0xff80)

    // ---- a byte store only touches its own lane
    TEST(13)
    li      t0, 0x00000000
    sw      t0, 8(s0)
    li      t0, 0xaa
    sb      t0, 9(s0)
    lw      t1, 8(s0)
    CHECK_EQ(t1, 0x0000aa00)

    TEST(14)
    li      t0, -1
    sw      t0, 12(s0)
    li      t0, 0x00
    sb      t0, 14(s0)
    lw      t1, 12(s0)
    CHECK_EQ(t1, 0xff00ffff)

    // ---- a halfword store likewise
    TEST(15)
    li      t0, -1
    sw      t0, 16(s0)
    li      t0, 0x1234
    sh      t0, 18(s0)
    lw      t1, 16(s0)
    CHECK_EQ(t1, 0x1234ffff)

    TEST(16)
    sh      t0, 16(s0)
    lw      t1, 16(s0)
    CHECK_EQ(t1, 0x12341234)

    // ---- negative and positive offsets off the same base
    TEST(17)
    addi    t2, s0, 32
    li      t0, 0x55aa55aa
    sw      t0, -4(t2)
    lw      t1, 28(s0)
    CHECK_EQ(t1, 0x55aa55aa)

    // ---- a run of stores followed by a run of loads, to fill the store path
    TEST(18)
    li      t0, 0
    li      t2, 0
1:  slli    t1, t0, 2
    add     t1, t1, s0
    addi    t3, t0, 1
    sw      t3, 32(t1)
    addi    t0, t0, 1
    li      t4, 8
    blt     t0, t4, 1b

    li      t0, 0
1:  slli    t1, t0, 2
    add     t1, t1, s0
    lw      t3, 32(t1)
    add     t2, t2, t3
    addi    t0, t0, 1
    li      t4, 8
    blt     t0, t4, 1b
    CHECK_EQ(t2, 36)            // 1+2+...+8

    li      a0, 0
    ret

    .bss
    .align  4
.Lbuf:
    .zero   128
