#include "mpfr_decl.h"
#include <cfenv>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <cmath>
#include <random>
#include <cstdlib>
#include FNH
namespace M = LIBC_NAMESPACE::math;
static const int FE[4]={FE_TONEAREST,FE_TOWARDZERO,FE_UPWARD,FE_DOWNWARD};
__attribute__((noinline)) static double fut(double x){asm volatile("":"+x"(x)::"memory");double r=FUT(x);asm volatile("":"+x"(r)::"memory");return r;}
static mpfr_t X,Y;
static double ref(double x,int m){
  mpfr_set_d(X,x,0); int t=MF(Y,X,m); t=mpfr_subnormalize(Y,t,m); return mpfr_get_d(Y,m);}
static uint64_t bits(double d){uint64_t u;memcpy(&u,&d,8);return u;}
static double dbl(uint64_t u){double d;memcpy(&d,&u,8);return d;}
static long bad,n; static double worst;
static void one(double x){
  for(int m=0;m<4;m++){ double r=ref(x,m); fesetround(FE[m]); double g=fut(x); fesetround(FE_TONEAREST);
    n++; if(bits(r)!=bits(g)&&!(r!=r&&g!=g)){ if(bad++<12)printf("BAD mode %d x=%a got %a want %a\n",m,x,g,r);
      double u=fabs((double)((int64_t)bits(r)-(int64_t)bits(g))); if(u>worst)worst=u;}}}
int main(int c,char**v){ long N=atol(v[1]); double lo=atof(v[2]),hi=atof(v[3]);
  mpfr_init2(X,53);mpfr_init2(Y,53);mpfr_set_emin(-1073);mpfr_set_emax(1024);
  std::mt19937_64 g(c>4?atol(v[4]):1);
  double sp[]={0.0,INFINITY,NAN,0x1p-1074,0x3p-1074,0x1p-1022,0x1.fffffffffffffp-1023,0x1.8p-1022,0x1p-900,0x1p-700,0x1p-701,0x1p-28,0x1.0000000000001p-28,0x1.fffffffffffffp-29,0x1p-27,0x1p-3,0x1.fffffffffffffp-4,0x1.8p-4,0x1.7ffffffffffffp-4,1,2,6,0x1.8000000000001p2,40,39.9999999999,22,19.06,0x1.633ce8fb9f87dp+9,0x1.633ce8fb9f87ep+9,0x1.633ce8fb9f87cp+9,0x1.fffffffffffffp1023,710,709.8,5.9215871957945065,5.93,171.6243769563027,171.6,0.5,1.5,3,100,170,1e-300,1e300,1e17,1e100};
  for(double d:sp){one(d);one(-d);}
  for(long i=0;i<N/2;i++){
    uint64_t a=bits(lo),b=bits(hi); double x=dbl(a+g()%(b-a+1)); if(g()&1)x=-x; one(x);}
  std::uniform_real_distribution<double> U(lo,hi);
  for(long i=0;i<N/2;i++){double x=U(g); if(g()&1)x=-x; one(x);}
  printf("%s: %ld results, %ld wrong, worst %g ulp\n",NAME,n,bad,worst);
}
