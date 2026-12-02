#include "words.h"
#include <inttypes.h>
#include <mpfr.h>
#include <stdio.h>

int main(void) {
  if (mpfr_set_emin(-1073) || mpfr_set_emax(1024)) return 1;
  mpfr_t x, y, z;
  mpfr_inits2(53, x, y, z, (mpfr_ptr)0);
  uint64_t xb, yb, fd;
  size_t eligible = 0, deviations = 0;
  uint64_t max_steps = 0;
  while (scanf("%" SCNx64 " %" SCNx64 " %" SCNx64, &xb, &yb, &fd) == 3) {
    double xd = value(xb), yd = value(yb);
    if (!isfinite(xd) || xd <= 0.0 || !isfinite(yd) || yd == 0.0) continue;
    if (mpfr_set_d(x, xd, MPFR_RNDN) || mpfr_set_d(y, yd, MPFR_RNDN)) return 2;
    int ternary = mpfr_pow(z, x, y, MPFR_RNDN);
    mpfr_subnormalize(z, ternary, MPFR_RNDN);
    uint64_t rounded = bits(mpfr_get_d(z, MPFR_RNDN));
    ++eligible;
    if (fd != rounded) {
      printf("%016" PRIx64 " %016" PRIx64 " %016" PRIx64 " %016" PRIx64 "\n", xb, yb, fd, rounded);
      uint64_t steps = fd > rounded ? fd - rounded : rounded - fd;
      if (steps > max_steps) max_steps = steps;
      ++deviations;
    }
  }
  fprintf(stderr, "MPFR %s: %zu eligible rows, %zu deviations, maximum encoding distance %" PRIu64 "\n",
          mpfr_get_version(), eligible, deviations, max_steps);
  mpfr_clears(x, y, z, (mpfr_ptr)0);
}
