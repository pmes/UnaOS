#define _GNU_SOURCE
#include <dlfcn.h>
#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <sys/auxv.h>
#include <sys/time.h>
#include <time.h>
#include <unistd.h>
#include <errno.h>
extern char **environ; extern char *program_invocation_short_name;
static long n_cg[16],n_gtod,n_time,n_cpu; static char seen[256][64]; static int ns;
static void put(const char*k,const char*v,long n){char b[300];const char*f=0;for(char**e=environ;e&&*e;e++)if(!strncmp(*e,"PRE_LOG=",8))f=*e+8;if(!f)return;int s=errno;int d=open(f,O_WRONLY|O_CREAT|O_APPEND|O_CLOEXEC,0644);if(d>=0){int l=snprintf(b,sizeof b,"%d %s %s %s %ld\n",getpid(),program_invocation_short_name,k,v,n);if(write(d,b,l)){}close(d);}errno=s;}
static char*look(const char*k){size_t l=strlen(k);for(char**e=environ;e&&*e;e++)if(!strncmp(*e,k,l)&&(*e)[l]=='=')return *e+l+1;return 0;}
static char*env(const char*k){char*r=look(k);if(strcmp(k,"PRE_LOG")&&strlen(k)<64){int i;for(i=0;i<ns&&i<256;i++)if(!strcmp(seen[i],k))break;if(i==ns&&ns<256){strcpy(seen[ns++],k);put("env",k,r!=0);}}return r;}
char*getenv(const char*k){return env(k);} char*secure_getenv(const char*k){return env(k);}
int clock_gettime(clockid_t c,struct timespec*t){static int(*f)(clockid_t,struct timespec*);if(!f)f=dlsym(RTLD_NEXT,"clock_gettime");__atomic_add_fetch(&n_cg[c&15],1,0);return f(c,t);}
int gettimeofday(struct timeval*t,void*z){static int(*f)(struct timeval*,void*);if(!f)f=dlsym(RTLD_NEXT,"gettimeofday");__atomic_add_fetch(&n_gtod,1,0);return f(t,z);}
int sched_getcpu(void){static int(*f)(void);if(!f)f=dlsym(RTLD_NEXT,"sched_getcpu");__atomic_add_fetch(&n_cpu,1,0);return f();}
unsigned long getauxval(unsigned long a){static unsigned long(*f)(unsigned long);if(!f)f=dlsym(RTLD_NEXT,"getauxval");char b[24];snprintf(b,24,"%lu",a);put("auxv",b,1);return f(a);}
static void fin(void){char b[8];for(int i=0;i<16;i++)if(n_cg[i]){snprintf(b,8,"%d",i);put("clock_gettime",b,n_cg[i]);}if(n_gtod)put("gettimeofday","-",n_gtod);if(n_cpu)put("getcpu","-",n_cpu);}
void _exit(int c){static void(*f)(int)__attribute__((noreturn));if(!f)*(void**)&f=dlsym(RTLD_NEXT,"_exit");fin();f(c);}
__attribute__((destructor))static void d(void){fin();memset(n_cg,0,sizeof n_cg);}
