#include "mpfr_decl.h"
#include <stdio.h>
#include <math.h>
#include <string>
struct R { mpfr_t v; R(double d=0){mpfr_init2(v,1500);mpfr_set_d(v,d,0);} R(const R&o){mpfr_init2(v,1500);SET(v,o.v);} R&operator=(const R&o){SET(v,o.v);return*this;} ~R(){mpfr_clear(v);} double d()const{return mpfr_get_d(v,0);} };
#define OP(o,f) inline R operator o(const R&a,const R&b){R r;f(r.v,a.v,b.v,0);return r;}
OP(+,mpfr_add) OP(-,mpfr_sub) OP(*,mpfr_mul) OP(/,mpfr_div)
#define FN(n) inline R n(const R&a){R r;mpfr_##n(r.v,a.v,0);return r;}
FN(exp) FN(erf) FN(erfc) FN(sqrt) FN(log)
inline R pi(){R r;mpfr_const_pi(r.v,0);return r;}
inline void dd(const R&a){double h=a.d();R l=a-R(h);printf("{%a, %a}",l.d(),h);}
inline void f256(const R&a){ // {Sign, exponent, mantissa}
  long e;R b=a;bool neg=b.v->_s<0;b.v->_s=1;char*s=mpfr_get_str(0,&e,2,256,b.v,0);
  printf("{Sign::%s, %ld, 0x",neg?"NEG":"POS",e-256);
  for(int i=0;i<256;i+=4){int v=0;for(int j=0;j<4;j++)v=v*2+(s[i+j]-'0');if(i&&i%32==0)printf("'");printf("%x",v);}printf("_u256}");mpfr_free_str(s);}
