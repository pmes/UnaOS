// The part of MPFR 6.2's ABI that is used here. Its header is not on this machine.
#pragma once
#include <stddef.h>
extern "C" {
typedef struct { long _p; int _s; long _e; unsigned long *_d; } mpfr_s; typedef mpfr_s mpfr_t[1];
enum { RNDN = 0, RNDZ, RNDU, RNDD, RNDA };
void mpfr_init2(mpfr_s *, long); void mpfr_clear(mpfr_s *); void mpfr_set_prec(mpfr_s *, long);
int mpfr_set_d(mpfr_s *, double, int); double mpfr_get_d(const mpfr_s *, int); int mpfr_set(mpfr_s*, const mpfr_s*, int) ; int mpfr_set4(mpfr_s *, const mpfr_s *, int, int);
int mpfr_set_emin(long); int mpfr_set_emax(long); int mpfr_subnormalize(mpfr_s *, int, int);
int mpfr_add(mpfr_s*,const mpfr_s*,const mpfr_s*,int); int mpfr_sub(mpfr_s*,const mpfr_s*,const mpfr_s*,int); int mpfr_mul(mpfr_s*,const mpfr_s*,const mpfr_s*,int); int mpfr_div(mpfr_s*,const mpfr_s*,const mpfr_s*,int);
int mpfr_add_d(mpfr_s*,const mpfr_s*,double,int); int mpfr_sub_d(mpfr_s*,const mpfr_s*,double,int); int mpfr_mul_d(mpfr_s*,const mpfr_s*,double,int); int mpfr_div_ui(mpfr_s*,const mpfr_s*,unsigned long,int); int mpfr_mul_2si(mpfr_s*,const mpfr_s*,long,int); int mpfr_ui_div(mpfr_s*,unsigned long,const mpfr_s*,int);
int mpfr_sinh(mpfr_s*,const mpfr_s*,int); int mpfr_cosh(mpfr_s*,const mpfr_s*,int); int mpfr_tanh(mpfr_s*,const mpfr_s*,int); int mpfr_erf(mpfr_s*,const mpfr_s*,int); int mpfr_erfc(mpfr_s*,const mpfr_s*,int);
int mpfr_asinh(mpfr_s*,const mpfr_s*,int); int mpfr_acosh(mpfr_s*,const mpfr_s*,int); int mpfr_atanh(mpfr_s*,const mpfr_s*,int); int mpfr_lgamma(mpfr_s*,int*,const mpfr_s*,int); int mpfr_gamma(mpfr_s*,const mpfr_s*,int); int mpfr_exp(mpfr_s*,const mpfr_s*,int); int mpfr_log(mpfr_s*,const mpfr_s*,int); int mpfr_sqrt(mpfr_s*,const mpfr_s*,int);
int mpfr_const_pi(mpfr_s*,int); int mpfr_const_log2(mpfr_s*,int); int mpfr_set_ui_2exp(mpfr_s*,unsigned long,long,int); int mpfr_set_si_2exp(mpfr_s*,long,long,int); int mpfr_abs_(void);
int mpfr_printf(const char *, ...); int mpfr_cmp3(const mpfr_s*,const mpfr_s*,int); int mpfr_nan_p(const mpfr_s*); long mpfr_get_exp(const mpfr_s*); int mpfr_neg(mpfr_s*,const mpfr_s*,int); int mpfr_sgn_(void); int mpfr_strtofr(mpfr_s*,const char*,char**,int,int); void mpfr_free_cache(void); char*mpfr_get_str(char*,long*,int,size_t,const mpfr_s*,int); void mpfr_free_str(char*);
}
#define SET(a, b) mpfr_set4(a, b, RNDN, (b)->_s)
