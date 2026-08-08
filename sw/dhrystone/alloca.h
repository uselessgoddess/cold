// alloca.h -- Dhrystone puts its two records on the stack through this.
//
// The real header belongs to a libc; the function does not. It is a compiler
// builtin that adjusts the stack pointer, which works exactly as well with no
// operating system underneath.
#pragma once

#define alloca(n) __builtin_alloca(n)
