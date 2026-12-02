#include "words.h"
#include <fenv.h>
#include <float.h>
#include <inttypes.h>
#include <stdio.h>
_Static_assert(FLT_EVAL_METHOD == 0 && DBL_MANT_DIG == 53 && DBL_MAX_EXP == 1024, "binary64");
double reference_pow(double, double);
int main(void) {
  if (fegetround() != FE_TONEAREST || bits(value(0x0010000000000000) * 0.5) != 0x0008000000000000) return 1;
  uint64_t x, y;
  while (scanf("%" SCNx64 " %" SCNx64, &x, &y) == 2)
    printf("%016" PRIx64 "\n", bits(reference_pow(value(x), value(y))));
}
