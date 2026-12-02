#include "fdlibm.h"
#include <fenv.h>
#include <inttypes.h>
#include <stdio.h>
int main(void) {
  if (fegetround() != FE_TONEAREST || bits(dbl(UINT64_C(0x0010000000000000))*0.5)!=UINT64_C(0x0008000000000000)) return 1;
  uint64_t x,y;
  while (scanf("%" SCNx64 " %" SCNx64, &x, &y)==2)
    printf("%016" PRIx64 " %016" PRIx64 " %016" PRIx64 "\n",x,y,bits(reference_pow(dbl(x),dbl(y))));
}
