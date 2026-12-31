/* SPDX-License-Identifier: MIT OR Apache-2.0 */
/* One C program on LLVM's C library, for the first boot. One line for each
 * thing it tries, PASS or FAIL; it goes on after a FAIL. Its exit code is the
 * number of FAIL lines. NOT RUN is neither: see place.h.
 *
 *   hello.ELF [a file it may write and remove; else a new one in the home]
 */
#include "place.h"

#include <errno.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <time.h>

static int failed, not_run;

static void check(const char *name, int right) {
  if (right) {
    printf("PASS  %s\n", name);
    return;
  }
  printf("FAIL  %s (errno %d: %s)\n", name, errno, strerror(errno));
  ++failed;
}

static void check_file(const char *name, int (*leg)(const char *),
                       const char *path) {
  if (path != NULL) {
    check(name, leg(path));
    return;
  }
  printf("NOT RUN  %s: %s\n", name, NO_PLACE);
  ++not_run;
}

static _Thread_local int counter = 41;
static int constructed;
__attribute__((constructor)) static void construct(void) { constructed = 1; }

/* The last line has no newline: only exit() writes it out. */
static void at_exit(void) { printf("PASS  exit: this line was in a buffer"); }

/* 1000 blocks of a size at once, each with its own content to the last byte. */
static int blocks(size_t size) {
  static unsigned char *block[1000];
  int right = 1;
  for (int i = 0; i < 1000; ++i) {
    block[i] = malloc(size);
    if (block[i] == NULL)
      return 0;
    memset(block[i], i, size);
  }
  for (int i = 0; i < 1000; ++i) {
    right &= block[i][0] == (unsigned char)i &&
             block[i][size - 1] == (unsigned char)i;
    free(block[i]);
  }
  return right;
}

static int one_large(void) {
  const size_t size = 8 << 20;
  char *block = malloc(size);
  if (block == NULL)
    return 0;
  int right = 1;
  for (size_t i = 0; i < size; i += 4096)
    block[i] = 1;
  strcpy(block, "kept");
  block = realloc(block, 2 * size);
  right = block != NULL && strcmp(block, "kept") == 0;
  free(block);
  return right;
}

static int zeroed(void) {
  int *numbers = calloc(5000, sizeof(int));
  int right = numbers != NULL;
  for (int i = 0; right && i < 5000; ++i)
    right = numbers[i] == 0;
  free(numbers);
  return right;
}

static int aligned(void) {
  void *block = aligned_alloc(4096, 8192);
  int right = block != NULL && (uintptr_t)block % 4096 == 0;
  free(block);
  return right;
}

static int write_file(const char *path) {
  FILE *file = fopen(path, "w");
  if (file == NULL)
    return 0;
  int right = fprintf(file, "written by C, %d\n", counter) == 17;
  return (fclose(file) == 0) & right;
}

static int size_of_file(const char *path) {
  struct stat status;
  return stat(path, &status) == 0 && S_ISREG(status.st_mode) &&
         status.st_size == 17;
}

static int read_file(const char *path) {
  char line[64] = "";
  FILE *file = fopen(path, "r");
  if (file == NULL)
    return 0;
  int right = fgets(line, sizeof(line), file) != NULL &&
              strcmp(line, "written by C, 42\n") == 0;
  return (fclose(file) == 0) & right;
}

static int remove_file(const char *path) {
  if (remove(path) != 0)
    return 0;
  errno = 0;
  return fopen(path, "r") == NULL && errno == ENOENT;
}

static int sleep_20_ms(void) {
  struct timespec before, after, nap = {0, 20000000};
  return clock_gettime(CLOCK_MONOTONIC, &before) == 0 &&
         nanosleep(&nap, NULL) == 0 &&
         clock_gettime(CLOCK_MONOTONIC, &after) == 0 &&
         (after.tv_sec - before.tv_sec) * 1000000000LL + after.tv_nsec -
                 before.tv_nsec >=
             20000000;
}

int main(int argc, char **argv) {
  const char *path = argc > 1 ? argv[1] : place("hello-c", "");
  char text[80];

  printf("hello: C on UnaOS\n");
  atexit(at_exit);
  snprintf(text, sizeof(text), "%.3f %s %#llx %5d|%-5d|", 3.14159265, "text",
           0x123456789abcULL, -42, 42);
  check("printf", strcmp(text, "3.142 text 0x123456789abc   -42|42   |") == 0);
  check("the words it was started with", argc >= 1 && argv[argc] == NULL);
  check("a constructor", constructed);
  check("a thread-local variable", ++counter == 42);
  check("malloc and free, 1000 of 24 bytes", blocks(24));
  check("malloc and free, 1000 of 5000 bytes", blocks(5000));
  check("malloc and realloc, 8 MiB to 16 MiB", one_large());
  check("calloc", zeroed());
  check("aligned_alloc", aligned());
  check_file("a file, written", write_file, path);
  check_file("a file, its size", size_of_file, path);
  check_file("a file, read back", read_file, path);
  check_file("a file, removed", remove_file, path);
  check("the clock and a sleep", sleep_20_ms());
  printf("hello: %d FAIL, %d NOT RUN\n", failed, not_run);
  return failed;
}
