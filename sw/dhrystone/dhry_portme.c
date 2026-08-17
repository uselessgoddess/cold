#include "cold.h"
#include "dhrystone.h"
#include "util.h"

int printf(const char *fmt, ...) {
  va_list ap;
  va_start(ap, fmt);
  int n = cold_vprintf(fmt, ap);
  va_end(ap);
  return n;
}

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
  check_results();
}
