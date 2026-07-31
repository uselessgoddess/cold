// dhry_portme.c -- the platform Dhrystone asks for: printing, and a pair of
// brackets around the timed loop.
//
// The benchmark itself is riscv-tests' copy, used unedited. See the README
// next to this file for what the numbers it prints mean here.
#include "cold.h"
#include "dhrystone.h"
#include "util.h"

// Dhrystone's own report, which is worth having in the log: it is where the
// iteration count and the cycles per run appear.
int printf(const char *fmt, ...) {
  va_list ap;
  va_start(ap, fmt);
  int n = cold_vprintf(fmt, ap);
  va_end(ap);
  return n;
}

// The commentary -- the version banner and the long list of "should be"
// values -- goes through debug_printf, which riscv-tests defines as empty at
// the bottom of dhrystone.c. It stays empty: those lines are a human reading
// the results, and check_results below does that job without the reading.

// The globals the benchmark leaves its results in. Dhrystone prints them and
// says what they should be; nothing in it compares the two, which is the flaw
// CoreMark was written to fix. Here they are compared.
extern int         Int_Glob;
extern Boolean     Bool_Glob;
extern char        Ch_1_Glob, Ch_2_Glob;
extern int         Arr_1_Glob[50];
extern int         Arr_2_Glob[50][50];
extern Rec_Pointer Ptr_Glob;

static void check_results(void) {
  COLD_CHECK_EQ(Int_Glob, 5);
  COLD_CHECK_EQ(Bool_Glob, 1);
  COLD_CHECK_EQ(Ch_1_Glob, 'A');
  COLD_CHECK_EQ(Ch_2_Glob, 'B');
  COLD_CHECK_EQ(Arr_1_Glob[8], 7);
  // Dhrystone says this one should be Number_Of_Runs + 10, and Number_Of_Runs
  // is a local of main that grows tenfold if a run came out too short to
  // measure. Ours never does -- the clock is a cycle counter -- but the
  // benchmark is allowed to, so this asks for the bound rather than the value.
  COLD_CHECK(Arr_2_Glob[8][7] >= NUMBER_OF_RUNS + 10);
  COLD_CHECK_EQ(Ptr_Glob->Discr, Ident_1);
  COLD_CHECK_EQ(Ptr_Glob->variant.var_1.Enum_Comp, Ident_3);
  COLD_CHECK_EQ(Ptr_Glob->variant.var_1.Int_Comp, 17);
  COLD_CHECK(strcmp(Ptr_Glob->variant.var_1.Str_Comp, "DHRYSTONE PROGRAM, SOME STRING") == 0);
}

void setStats(int enable) {
  if (enable) {
    cold_roi_begin();
    return;
  }
  cold_roi_end();
  // Outside the region of interest, so checking costs the measurement nothing.
  check_results();
}
