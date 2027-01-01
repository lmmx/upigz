#define _GNU_SOURCE
#include <sched.h>
#include <string.h>
int sched_getaffinity(pid_t p,size_t n,cpu_set_t*s){memset(s,0,n);for(int i=0;i<20;i++)CPU_SET_S(i,n,s);return 0;}
