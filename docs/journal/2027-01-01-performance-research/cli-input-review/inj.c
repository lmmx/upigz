#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <stdlib.h>
#include <string.h>
#include <stdarg.h>
#include <unistd.h>
#include <stdatomic.h>
/* INJ=short|eintr|eio|eof|half ; DUPSTDIN: open("/dev/stdin") is dup(0), as on macOS and the BSDs */
static atomic_int n;
ssize_t pread64(int fd,void*b,size_t c,off64_t o){static ssize_t(*r)(int,void*,size_t,off64_t);if(!r)r=dlsym(RTLD_NEXT,"pread64");
 char*m=getenv("INJ");int k=atomic_fetch_add(&n,1);
 if(m){if(!strcmp(m,"short")&&c>1)c=1+(k*7919)%c; if(!strcmp(m,"eintr")&&k%3==0){errno=EINTR;return -1;}
 if(!strcmp(m,"eio")&&k==5){errno=EIO;return -1;} if(!strcmp(m,"eof")&&k==5)return 0;}
 return r(fd,b,c,o);}
int open64(const char*p,int f,...){static int(*r)(const char*,int,...);if(!r)r=dlsym(RTLD_NEXT,"open64");va_list a;va_start(a,f);int m=va_arg(a,int);va_end(a);
 if(getenv("DUPSTDIN")&&!strcmp(p,"/dev/stdin"))return dup(0);return r(p,f,m);}
