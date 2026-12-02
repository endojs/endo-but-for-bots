#include <stdint.h>
#include <math.h>
#include <string.h>
static uint64_t bits(double x) { uint64_t b; memcpy(&b, &x, 8); return b; }
static double value(uint64_t b) { double x; memcpy(&x, &b, 8); return x; }
static int32_t signed_word(uint32_t u) { int32_t i; memcpy(&i,&u,4); return i; }
static int32_t __HI(double x) { return signed_word(bits(x) >> 32); }
static uint32_t __LO(double x) { return bits(x); }
static double set_HI(double x, uint32_t u) { return value(((uint64_t)u << 32) | __LO(x)); }
static double set_LO(double x, uint32_t u) { return value((bits(x) & UINT64_C(0xffffffff00000000)) | u); }
double reference_scalbn(double x, int n);
