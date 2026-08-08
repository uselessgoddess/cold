// trap.S -- precise exceptions.
//
// The handler records mcause, mepc and mtval, steps mepc over the offending
// instruction and returns, so every case below both traps and resumes. What
// this really tests is that the trap is *precise*: mepc has to point at the
// instruction that faulted, no earlier and no later.
#include "check.h"

    .text
    .globl main
main:
    mv      s0, ra
    la      t0, .Lhandler
    csrw    mtvec, t0
    la      s4, .Lbuf

    // ---- illegal instruction
    TEST(1)
    li      s1, 0
.Lillegal:
    .word   0xffffffff
    CHECK_EQ(s1, 2)
    TEST(2)                     // mepc pointed at the faulting instruction
    la      t0, .Lillegal
    addi    t0, t0, 4           // the handler stepped over it
    beq     s2, t0, 8881f
    FAIL
8881:
    TEST(3)
    CHECK_EQ(s3, 0xffffffff)    // mtval carries the instruction bits

    // ---- ebreak
    TEST(4)
    ebreak
    CHECK_EQ(s1, 3)

    // ---- ecall from machine mode
    TEST(5)
    ecall
    CHECK_EQ(s1, 11)

    // ---- misaligned load
    TEST(6)
    addi    t1, s4, 1
    lw      t2, 0(t1)
    CHECK_EQ(s1, 4)
    TEST(7)
    sub     t3, s3, s4
    CHECK_EQ(t3, 1)             // mtval is the address that faulted

    TEST(8)
    addi    t1, s4, 1
    lh      t2, 0(t1)
    CHECK_EQ(s1, 4)

    TEST(9)
    addi    t1, s4, 2
    lw      t2, 0(t1)
    CHECK_EQ(s1, 4)

    // ---- misaligned store
    TEST(10)
    addi    t1, s4, 1
    sw      t2, 0(t1)
    CHECK_EQ(s1, 6)

    TEST(11)
    addi    t1, s4, 3
    sh      t2, 0(t1)
    CHECK_EQ(s1, 6)

    // ---- aligned accesses of every size must not trap
    TEST(12)
    li      s1, 0
    lw      t2, 0(s4)
    lh      t2, 2(s4)
    lb      t2, 3(s4)
    sw      t2, 0(s4)
    sh      t2, 2(s4)
    sb      t2, 3(s4)
    CHECK_EQ(s1, 0)

    // ---- misaligned jump target
    TEST(13)
    la      t0, .Lelsewhere
    addi    t0, t0, 2
    jalr    zero, 0(t0)
    CHECK_EQ(s1, 0)             // cause 0 is "instruction address misaligned"
    TEST(14)
    CHECK_TRUE(s5)              // ...and the handler really did run

    li      a0, 0
    mv      ra, s0
    ret

.Lelsewhere:
    FAIL

// ---------------------------------------------------------------------------
// s1 = mcause, s2 = mepc, s3 = mtval, s5 = number of traps taken
// ---------------------------------------------------------------------------
    .align  4
.Lhandler:
    csrr    s1, mcause
    csrr    s2, mepc
    csrr    s3, mtval
    addi    s5, s5, 1
    addi    s2, s2, 4           // every instruction here is four bytes wide
    csrw    mepc, s2
    mret

    .bss
    .align  4
.Lbuf:
    .zero   32
