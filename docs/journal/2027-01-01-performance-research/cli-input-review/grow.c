#define _GNU_SOURCE
#include <dlfcn.h>
#include <fcntl.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <stdatomic.h>
static atomic_int n;
ssize_t pread64(int fd,void*b,size_t c,off64_t o){static ssize_t(*r)(int,void*,size_t,off64_t);if(!r)r=dlsym(RTLD_NEXT,"pread64");
 if(atomic_fetch_add(&n,1)==2){const char*f=getenv("F");if(!strcmp(getenv("ACT"),"cut"))truncate(f,3000000);else{char t[65536];ssize_t k;int i=open(getenv("ADD"),O_RDONLY),w=open(f,O_WRONLY|O_APPEND);while((k=read(i,t,65536))>0)write(w,t,k);close(i);close(w);}}
 return r(fd,b,c,o);}
