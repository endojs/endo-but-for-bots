#include <math.h>
#include <stdint.h>
#include <string.h>
static inline uint64_t bits(double x) { uint64_t u; memcpy(&u,&x,8); return u; }
static inline double dbl(uint64_t u) { double x; memcpy(&x,&u,8); return x; }
#define HI(x) ((int32_t)(bits(x)>>32))
#define LO(x) ((uint32_t)bits(x))
#define SET_HI(x,h) ((x) = dbl(((uint64_t)(uint32_t)(h)<<32) | LO(x)))
#define SET_LO(x,l) ((x) = dbl((bits(x)&UINT64_C(0xffffffff00000000)) | (uint32_t)(l)))
double reference_scale(double,int);
double reference_pow(double,double);
