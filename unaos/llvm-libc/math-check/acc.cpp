// the error of each pass against MPFR with 400 bits
#include "mpfr_decl.h"
#include <cstdio>
#include <cmath>
#include <random>
#include <cstring>
#include "src/__support/math/sinh.h"
#include "src/__support/math/cosh.h"
#include "src/__support/math/tanh.h"
#include "src/__support/math/erf.h"
using namespace LIBC_NAMESPACE; using namespace math::hyperbolic_internal; namespace E=math::erf_internal;
static mpfr_t X,Y,Z;
static double lg(){return 0;}
static double rel(bool abs_=false){ mpfr_sub(Z,Z,Y,0); if(!abs_)mpfr_div(Z,Z,Y,0); if(mpfr_get_d(Z,0)==0)return -999; return log2(fabs(mpfr_get_d(Z,0)));}
static double dd(DoubleDouble r,int sc,bool a=false){mpfr_set_d(Z,r.hi,0);mpfr_add_d(Z,Z,r.lo,0);mpfr_mul_2si(Z,Z,sc,0);return rel(a);}
static double df(const DFloat256&d){ mpfr_t W;mpfr_init2(W,400);mpfr_set_d(Z,0,0);for(int i=0;i<4;i++){for(int h=0;h<2;h++){mpfr_set_ui_2exp(W,(d.mantissa.val[i]>>(32*h))&0xffffffffu,d.exponent+64*i+32*h,0);mpfr_add(Z,Z,W,0);}}mpfr_clear(W);return rel();}
#define MX(v,e) do{double q=e;if(q>v)v=q;}while(0)
int main(){mpfr_init2(X,53);mpfr_init2(Y,400);mpfr_init2(Z,400);std::mt19937_64 g(5);
 double es=-999,ec=-999,et=-999,b1=-999,b2=-999,b3=-999,s1=-999,c1=-999,t1=-999,w1=-999,w2=-999,w3=-999,ee1=-999,ee2=-999,ee3=-999;
 std::uniform_real_distribution<double> U(0,1);
 for(int i=0;i<400000;i++){ double x=i&1?0.125+U(g)*(i&2?710:4):ldexp(0.5+U(g)/2,-3-(int)(g()%25)); if(x>710)continue; bool sl=i%8<2; mpfr_set_d(X,x,0);
  DFloat256 p,n; if(sl)exp_pm_f256(x,p,n);
  if(x<0.125){DoubleDouble y=fputil::exact_mult(x,x); auto s=sinh_small(x,y);auto c=cosh_small(y); mpfr_sinh(Y,X,0);MX(s1,dd(s,0)); if(sl){mpfr_sinh(Y,X,0);MX(w1,df(fputil::quick_sub(p,n)));}
   mpfr_cosh(Y,X,0);MX(c1,dd(c,0));  mpfr_tanh(Y,X,0);MX(t1,dd(fputil::div(s,c),0));}
  else {auto e=exp_pm_dd(x);auto s=fputil::add(e.pos,DoubleDouble{-e.neg.lo,-e.neg.hi});auto c=fputil::add(e.pos,e.neg);
   auto sc=[&](DoubleDouble r){return dd(r,0,true);};
   mpfr_sinh(Y,X,0);mpfr_mul_2si(Y,Y,1-e.hi,0);MX(b1,sc(s)); mpfr_cosh(Y,X,0);mpfr_mul_2si(Y,Y,1-e.hi,0);MX(b2,sc(c)); if(x<40){mpfr_tanh(Y,X,0);MX(b3,sc(fputil::div(s,c)));}
   if(sl){mpfr_sinh(Y,X,0);MX(w1,df(fputil::quick_sub(p,n)));mpfr_cosh(Y,X,0);MX(w2,df(fputil::quick_add(p,n)));mpfr_tanh(Y,X,0);MX(w3,df(fputil::quick_mul(fputil::quick_sub(p,n),fputil::approx_reciprocal(fputil::quick_add(p,n)))));}}
  if(sl){double z=x>6?fmod(x,6):x;if(z>0){mpfr_set_d(X,z,0);mpfr_erf(Y,X,0);MX(ee1,df(E::erf_f256(z)));}}
 }
 printf("log2 of the largest error\nfirst pass below 1/8, relative: sinh %.1f cosh %.1f tanh %.1f\nabove, of the scaled value: sinh %.1f cosh %.1f tanh %.1f\n256 bits, relative: sinh %.1f cosh %.1f tanh %.1f erf %.1f\n",s1,c1,t1,b1,b2,b3,w1,w2,w3,ee1);
}
