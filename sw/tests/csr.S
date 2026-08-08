// csr.S -- the Zicsr instructions and the machine CSRs the harness relies on.
//
// The counters matter more than they look: `cold bench` compares what the core
// reports about itself against what the simulator counted, and a core whose
// cycle or instret CSR lies will be caught here first.
#include "check.h"

    .text
    .globl main
main:
    mv      s0, ra
    la      t0, .Lhandler
    csrw    mtvec, t0

    // ---- csrrw returns the old value and installs the new one
    TEST(1)
    li      t0, 0x11112222
    csrw    mscratch, t0
    li      t1, 0x33334444
    csrrw   t2, mscratch, t1
    CHECK_EQ(t2, 0x11112222)
    TEST(2)
    csrr    t2, mscratch
    CHECK_EQ(t2, 0x33334444)

    // ---- csrrs sets bits, csrrc clears them
    TEST(3)
    li      t0, 0x0000ffff
    csrw    mscratch, t0
    li      t1, 0x0f0f0000
    csrrs   t2, mscratch, t1
    CHECK_EQ(t2, 0x0000ffff)
    TEST(4)
    csrr    t2, mscratch
    CHECK_EQ(t2, 0x0f0fffff)
    TEST(5)
    li      t1, 0x000000ff
    csrrc   t2, mscratch, t1
    CHECK_EQ(t2, 0x0f0fffff)
    TEST(6)
    csrr    t2, mscratch
    CHECK_EQ(t2, 0x0f0fff00)

    // ---- the immediate forms use a five-bit zero-extended immediate
    TEST(7)
    csrwi   mscratch, 31
    csrr    t2, mscratch
    CHECK_EQ(t2, 31)
    TEST(8)
    csrrsi  t2, mscratch, 1
    csrr    t2, mscratch
    CHECK_EQ(t2, 31)
    TEST(9)
    csrci   mscratch, 16
    csrr    t2, mscratch
    CHECK_EQ(t2, 15)

    // ---- reading with rd = x0 still writes
    TEST(10)
    li      t0, 0x5a5a5a5a
    csrrw   zero, mscratch, t0
    csrr    t2, mscratch
    CHECK_EQ(t2, 0x5a5a5a5a)

    // ---- misa says RV32IM
    TEST(11)
    csrr    t0, misa
    srli    t1, t0, 30
    CHECK_EQ(t1, 1)             // MXL = 1, i.e. 32 bit
    TEST(12)
    andi    t1, t0, 0x100       // bit 8: the I extension
    CHECK_TRUE(t1)

    // ---- the cycle counter runs, and it runs at least as fast as instret
    TEST(13)
    csrr    t0, cycle
    csrr    t1, cycle
    sltu    t2, t0, t1
    CHECK_TRUE(t2)

    TEST(14)
    csrr    s1, cycle
    csrr    s2, instret
    li      t0, 50
1:  addi    t0, t0, -1
    bnez    t0, 1b
    csrr    s3, cycle
    csrr    s4, instret
    sub     s3, s3, s1
    sub     s4, s4, s2
    sltu    t2, s4, s3          // instret < cycles: a stall happened somewhere
    CHECK_TRUE(t2)

    TEST(15)                    // the loop retired at least its own instructions
    li      t0, 100
    sltu    t2, t0, s4
    CHECK_TRUE(t2)

    // ---- writing a read-only counter is an illegal instruction
    TEST(16)
    li      s5, 0
    li      t0, 1
    csrrw   zero, cycle, t0
    CHECK_EQ(s5, 2)

    // ---- ...but reading one, even with csrrs, is fine
    TEST(17)
    li      s5, 0
    csrrs   t0, cycle, zero
    CHECK_EQ(s5, 0)

    // ---- mepc and mcause are writable
    TEST(18)
    li      t0, 0x80001234
    csrw    mepc, t0
    csrr    t1, mepc
    CHECK_EQ(t1, 0x80001234)
    TEST(19)
    li      t0, 7
    csrw    mcause, t0
    csrr    t1, mcause
    CHECK_EQ(t1, 7)

    li      a0, 0
    mv      ra, s0
    ret

// s5 = mcause of the last trap
    .align  4
.Lhandler:
    csrr    s5, mcause
    csrr    s6, mepc
    addi    s6, s6, 4
    csrw    mepc, s6
    mret
