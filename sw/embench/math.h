// Declared so that the benchmarks which include <math.h> compile. Calling one
// is a different matter: double arithmetic on a core with no FPU becomes calls
// into compiler-rt, which this repository does not link. See the README next
// to this file for which benchmarks that rules out and why that is honest.
#pragma once
double sqrt(double x);
double fabs(double x);
double cos(double x);
float  fabsf(float x);
