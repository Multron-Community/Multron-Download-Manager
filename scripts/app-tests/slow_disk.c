#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdlib.h>
#include <unistd.h>

static void hold(void) {
  const char *seconds = getenv("SLOW_DISK");
  double wait = seconds ? atof(seconds) : 0;
  if (wait > 0) usleep((useconds_t)(wait * 1e6));
}

int fdatasync(int file) {
  static int (*real)(int);
  if (!real) real = dlsym(RTLD_NEXT, "fdatasync");
  hold();
  return real(file);
}

int fsync(int file) {
  static int (*real)(int);
  if (!real) real = dlsym(RTLD_NEXT, "fsync");
  hold();
  return real(file);
}
