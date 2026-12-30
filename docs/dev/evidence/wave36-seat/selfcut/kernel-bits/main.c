#include <stdio.h>
#include <stdint.h>
extern uint64_t run(uint32_t,uint32_t,uint64_t,uint64_t,uint64_t*,uint64_t*);
static const char*N[]={"sqrt","sin","cos","tan","exp","exp2","log","log2","log10","atan","acos","floor","ceil","trunc","round","fabs","sincos.0","sincos.1","pow","atan2","hypot","sqrtf","sinf","cosf","expf","exp2f","log2f","cbrtf","floorf","ceilf","roundf","fabsf","powf"};
int main(int c,char**v){ uint64_t n=2000000,tot=0; for(int i=0;i<33;i++){ uint64_t b=0; printf("%-9s",N[i]); for(int k=0;k<4;k++){ uint64_t d,f[4]; uint64_t r=run(i,k,1000+k,n,&d,f); b+=r; tot+=n; printf(" %016lx",d); if(r) printf("[%lu bad: a=%lx b=%lx libm=%lx mine=%lx]",r,f[0],f[1],f[2],f[3]); } printf(" unequal=%lu\n",b); fflush(stdout);} printf("compared %lu\n",tot); }
