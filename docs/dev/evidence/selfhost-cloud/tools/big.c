#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <spawn.h>
#include <stdlib.h>
#include <unistd.h>
#include <stdio.h>
#include <string.h>
static int big(char*const*a){int n=0;while(a&&a[n])n++;if(n<=256)return 0;const char*f=getenv("BIG_LOG");if(f){FILE*o=fopen(f,"a");if(o){fprintf(o,"%d refused %d args %s\n",getpid(),n,a[0]);fclose(o);}}return 1;}
int posix_spawnp(pid_t*p,const char*f,const posix_spawn_file_actions_t*a,const posix_spawnattr_t*t,char*const v[],char*const e[]){static int(*r)();if(!r)*(void**)&r=dlsym(RTLD_NEXT,"posix_spawnp");return big(v)||big(e)?E2BIG:((int(*)(pid_t*,const char*,const posix_spawn_file_actions_t*,const posix_spawnattr_t*,char*const*,char*const*))r)(p,f,a,t,v,e);}
int execvp(const char*f,char*const v[]){static int(*r)(const char*,char*const*);if(!r)*(void**)&r=dlsym(RTLD_NEXT,"execvp");if(big(v)||big(environ)){errno=E2BIG;return -1;}return r(f,v);}
int execve(const char*f,char*const v[],char*const e[]){static int(*r)(const char*,char*const*,char*const*);if(!r)*(void**)&r=dlsym(RTLD_NEXT,"execve");if(big(v)||big(e)){errno=E2BIG;return -1;}return r(f,v,e);}
