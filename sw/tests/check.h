// check.h -- assertions for the assembly tests.
//
// s11 holds the number of the check being run, so a failure reports both a
// message and an exit code that says exactly which one it was.
#ifndef COLD_CHECK_H
#define COLD_CHECK_H

#define TEST(n) li s11, n

#define FAIL mv a0, s11; call cold_asm_fail

// `beq` over the failure path instead of `bne` to it: the branch has a 4 KiB
// range and these files are long.
#define CHECK_EQ(reg, val)  li s10, val; beq reg, s10, 8888f; FAIL; 8888:
#define CHECK_NE(reg, val)  li s10, val; bne reg, s10, 8888f; FAIL; 8888:
#define CHECK_TRUE(reg)     bnez reg, 8888f; FAIL; 8888:
#define CHECK_FALSE(reg)    beqz reg, 8888f; FAIL; 8888:

#endif
