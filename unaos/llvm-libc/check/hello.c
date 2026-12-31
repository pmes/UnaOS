/* SPDX-License-Identifier: MIT OR Apache-2.0 */
/* One program with LLVM's C library: arguments, environment, stdio, the
 * allocator, a file, thread local variables, a destructor. Ends with 0 when all
 * of it is right, and otherwise with the number of the first thing that is not.
 *
 *   hello.ELF [a file it may write]
 */
#include <errno.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <time.h>
#include <unistd.h>

static _Thread_local int counter = 41;
static int constructed;

__attribute__((constructor)) static void construct(void) { constructed = 1; }

/* Shown by exit(), without a newline before the end. */
static void at_exit(void) { printf("hello: atexit ran, flushed by exit"); }

#define CHECK(number, what)                                                    \
  do {                                                                         \
    if (!(what)) {                                                             \
      printf("hello: %d FAILED: %s (errno %d: %s)\n", number, #what, errno,    \
             strerror(errno));                                                 \
      exit(number);                                                            \
    }                                                                          \
  } while (0)

int main(int argc, char **argv) {
  atexit(at_exit);
  printf("hello from C: pi %.3f, %s, %#llx, %d words, name %s\n", 3.14159265,
         "a string", 0x123456789abcULL, argc, argc > 0 ? argv[0] : "(none)");
  CHECK(1, constructed);
  CHECK(2, ++counter == 42);

  char *a = malloc(100);
  CHECK(3, a != NULL);
  strcpy(a, "kept by realloc");
  a = realloc(a, 300000); /* from a small block to one with a mapping */
  CHECK(4, a != NULL && strcmp(a, "kept by realloc") == 0);
  int *zero = calloc(1000, sizeof(int));
  CHECK(5, zero != NULL);
  for (int i = 0; i < 1000; ++i)
    CHECK(6, zero[i] == 0);
  void *aligned = aligned_alloc(4096, 8192);
  CHECK(7, aligned != NULL && (uintptr_t)aligned % 4096 == 0);
  free(aligned);
  free(zero);
  free(a);

  const char *path = argc > 1 ? argv[1] : "hello.txt";
  FILE *file = fopen(path, "w");
  CHECK(8, file != NULL);
  CHECK(9, fprintf(file, "written by C, %d\n", counter) == 17);
  CHECK(10, fclose(file) == 0);
  struct stat status;
  CHECK(11, stat(path, &status) == 0 && S_ISREG(status.st_mode) &&
                status.st_size == 17);
  file = fopen(path, "r");
  CHECK(12, file != NULL);
  char line[64];
  CHECK(13, fgets(line, sizeof(line), file) != NULL &&
                strcmp(line, "written by C, 42\n") == 0);
  CHECK(14, fclose(file) == 0);
  CHECK(15, remove(path) == 0);
  errno = 0;
  CHECK(16, fopen(path, "r") == NULL && errno == ENOENT);

  struct timespec before, after, nap = {0, 20000000};
  CHECK(17, clock_gettime(CLOCK_MONOTONIC, &before) == 0);
  CHECK(18, nanosleep(&nap, NULL) == 0);
  CHECK(19, clock_gettime(CLOCK_MONOTONIC, &after) == 0);
  CHECK(20, (after.tv_sec - before.tv_sec) * 1000000000LL + after.tv_nsec -
                    before.tv_nsec >=
                20000000);
  const char *home = getenv("HOME");
  printf("hello: HOME is %s, time is %lld\n", home ? home : "not set",
         (long long)time(NULL));
  return 0;
}
