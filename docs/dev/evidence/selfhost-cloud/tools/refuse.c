// refuse SPEC... -- cmd : SPEC = nr:errno | nr:arg:val:errno | table:<file of allowed numbers> (all others ENOSYS)
#include <errno.h>
#include <linux/filter.h>
#include <linux/seccomp.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/prctl.h>
#include <unistd.h>
#define ADD(...) f[n++]=(struct sock_filter)__VA_ARGS__
int main(int c,char**v){static struct sock_filter f[2000];int n=0,i=1;
 for(;i<c&&strcmp(v[i],"--");i++){unsigned a,b,x,e;
  if(!strncmp(v[i],"table:",6)){FILE*t=fopen(v[i]+6,"r");unsigned k;while(fscanf(t,"%u",&k)==1){ADD(BPF_STMT(BPF_LD|BPF_W|BPF_ABS,0));ADD(BPF_JUMP(BPF_JMP|BPF_JEQ|BPF_K,k,0,1));ADD(BPF_STMT(BPF_RET|BPF_K,SECCOMP_RET_ALLOW));}ADD(BPF_STMT(BPF_RET|BPF_K,SECCOMP_RET_ERRNO|ENOSYS));}
  else if(sscanf(v[i],"%u:%u:%u:%u",&a,&b,&x,&e)==4){ADD(BPF_STMT(BPF_LD|BPF_W|BPF_ABS,0));ADD(BPF_JUMP(BPF_JMP|BPF_JEQ|BPF_K,a,0,3));ADD(BPF_STMT(BPF_LD|BPF_W|BPF_ABS,16+8*b));ADD(BPF_JUMP(BPF_JMP|BPF_JEQ|BPF_K,x,0,1));ADD(BPF_STMT(BPF_RET|BPF_K,SECCOMP_RET_ERRNO|e));}
  else if(sscanf(v[i],"%u:%u",&a,&e)==2){ADD(BPF_STMT(BPF_LD|BPF_W|BPF_ABS,0));ADD(BPF_JUMP(BPF_JMP|BPF_JEQ|BPF_K,a,0,1));ADD(BPF_STMT(BPF_RET|BPF_K,SECCOMP_RET_ERRNO|e));}}
 ADD(BPF_STMT(BPF_RET|BPF_K,SECCOMP_RET_ALLOW));
 struct sock_fprog p={n,f};prctl(PR_SET_NO_NEW_PRIVS,1,0,0,0);if(prctl(PR_SET_SECCOMP,SECCOMP_MODE_FILTER,&p)){perror("seccomp");return 99;}
 execvp(v[i+1],v+i+1);perror("exec");return 98;}
