/* SPDX-License-Identifier: MIT OR Apache-2.0 */
/* The C half of the trial: called on threads which Rust's std started, and once
 * starting a thread of its own. */
#include <errno.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static _Thread_local int calls = 1000;
static pthread_mutex_t mutex = PTHREAD_MUTEX_INITIALIZER;
static int total;
static pthread_key_t key;
static pthread_once_t once = PTHREAD_ONCE_INIT;

/* Runs when a thread ends, whoever started it. */
static void thread_ends(void *value) {
  printf("C: the thread of %s ends\n", (char *)value);
  free(value);
}
static void make_key(void) { pthread_key_create(&key, thread_ends); }

/* 0, or the number of what went wrong. */
int c_work(int id) {
  /* This thread's own variable, as the file has it. */
  if (calls != 1000)
    return 1;
  calls += id;

  if (pthread_once(&once, make_key) != 0)
    return 2;
  char *name = malloc(32);
  if (name == NULL)
    return 3;
  snprintf(name, 32, "call %d", id);
  if (pthread_setspecific(key, name) != 0)
    return 4;

  /* Each thread has an errno. */
  errno = 0;
  if (fopen("/no/such/file", "r") != NULL || errno != ENOENT)
    return 5;

  for (int i = 0; i < 10000; ++i) {
    char *block = malloc((size_t)(i % 3000) + 1);
    if (block == NULL)
      return 6;
    block[0] = (char)id;
    pthread_mutex_lock(&mutex);
    ++total;
    pthread_mutex_unlock(&mutex);
    if (block[0] != (char)id)
      return 7;
    free(block);
  }

  if (calls != 1000 + id || errno != ENOENT)
    return 8;
  printf("C: %s, errno %s, calls %d, thread %#lx\n", name, strerror(errno),
         calls, (unsigned long)pthread_self().__attrib);
  return 0;
}

static void *own_thread(void *arg) { return (void *)(long)c_work(*(int *)arg); }

/* The same on a thread which the C library starts. */
int c_own_thread(int id) {
  pthread_t thread;
  void *result;
  if (pthread_create(&thread, NULL, own_thread, &id) != 0)
    return 101;
  if (pthread_join(thread, &result) != 0)
    return 102;
  return (int)(long)result;
}

int c_total(void) { return total; }
